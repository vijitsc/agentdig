//! Every recorded edit to a file across all sessions, and which of them each of
//! its lines came from.

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::Path,
};

use serde::Serialize;

use crate::{
    blame::Blame,
    diff::{Action, FileDiff},
    session::Session,
    transcript::{Item, ToolCalls},
    util::path_key,
    versions::{self, Copy, SavedCopy, Version},
};

/// Larger files are hardly ever written by hand or by an agent.
const MAX_FILE_BYTES: u64 = 2_000_000;
const MAX_FILE_LINES: usize = 20_000;
/// More of an earlier version is only saved, not shown.
const MAX_SHOWN_CHARS: usize = 2_000_000;
const MAX_SHOWN_LINES: usize = 5_000;
const MAX_EXCERPT_CHARS: usize = 600;
/// Shorter requests, such as "go ahead", need the one before to make sense.
const CLEAR_REQUEST_CHARS: usize = 40;

/// How many levels of subagents started by subagents are followed.
const MAX_AGENT_DEPTH: usize = 5;

/// One edit of one file.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Edit {
    pub source: &'static str,
    pub session: String,
    pub time: i64,
    /// The subagents that lead to the one that made the edit; empty if it was
    /// made in the main conversation.
    pub agents: Vec<AgentStep>,
    /// Index of the edit in that conversation.
    pub item: usize,
    pub call_id: String,
    /// Tells the edits of one call apart.
    pub part: usize,
    /// The user's latest request before the edit.
    pub request: Option<String>,
    /// The one it builds on, if it is too short to be clear by itself.
    pub earlier_request: Option<String>,
    /// What the agent said last before the edit, since the request.
    pub reason: Option<String>,
    #[serde(skip)]
    pub diff: FileDiff,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentStep {
    pub id: String,
    /// What it was asked to do, in a few words.
    pub name: String,
}

/// A file changed in at least one session.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditedFile {
    pub path: String,
    pub edits: usize,
    pub sessions: usize,
    pub last_edited: i64,
    pub exists: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileStory {
    pub path: String,
    /// Latest first.
    pub edits: Vec<StoryEdit>,
    /// The file as it is now; empty if there is a problem.
    pub parts: Vec<Part>,
    /// Earlier versions that can be recovered, latest first.
    pub versions: Vec<Version>,
    /// Why the file itself can't be shown.
    pub problem: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoryEdit {
    #[serde(flatten)]
    pub edit: Edit,
    /// What the file was called then, if not the same.
    pub other_path: Option<String>,
    pub action: Action,
    pub added: usize,
    pub removed: usize,
}

/// Successive lines that came from the same edit.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    /// Index in `FileStory::edits`; `None` if no recorded edit wrote these lines.
    pub edit: Option<usize>,
    pub likely: bool,
    pub first_line: usize,
    pub lines: Vec<String>,
}

/// What one session did to files.
#[derive(Default)]
pub struct SessionEdits {
    pub edits: Vec<Edit>,
    pub copies: Vec<SavedCopy>,
}

/// What all sessions did to files.
pub struct History<'a> {
    /// Oldest first.
    pub edits: Vec<&'a Edit>,
    pub copies: Vec<&'a SavedCopy>,
}

impl<'a> History<'a> {
    /// `sessions` start with the oldest.
    pub fn new(sessions: impl Iterator<Item = &'a SessionEdits> + Clone) -> Self {
        Self {
            edits: in_order(sessions.clone().map(|s| s.edits.as_slice())),
            copies: sessions.flat_map(|s| &s.copies).collect(),
        }
    }
}

/// An earlier version of a file, with its contents.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundVersion {
    pub text: String,
    /// What changed between then and now; `None` if the file is gone.
    pub changes: Option<FileDiff>,
    /// Whether not all of it is shown.
    pub is_cut: bool,
    /// What to save.
    #[serde(skip)]
    pub data: Vec<u8>,
    #[serde(skip)]
    pub time: i64,
    /// The file's current path.
    #[serde(skip)]
    pub path: String,
}

impl FoundVersion {
    /// A name that says what the copy is, such as `main (2026-01-31 14.05).c`.
    pub fn file_name(&self) -> String {
        let name = self.path.rsplit(['/', '\\']).next().unwrap_or("file");
        let time = chrono::DateTime::from_timestamp_millis(self.time)
            .map(|t| t.with_timezone(&chrono::Local).format(" (%Y-%m-%d %H.%M)").to_string())
            .unwrap_or_default();
        match name.rsplit_once('.') {
            Some((stem, extension)) if !stem.is_empty() => format!("{stem}{time}.{extension}"),
            _ => format!("{name}{time}"),
        }
    }

    pub fn is_local(&self) -> bool {
        is_local(&self.path)
    }
}

/// Reads one conversation: the main one, or that of a subagent.
pub trait Conversations {
    fn read(&self, agent: Option<&str>) -> io::Result<(Vec<Item>, ToolCalls)>;
}

/// The edits made in a session and by its subagents, oldest first.
pub fn edits_in(session: &Session, conversations: &impl Conversations) -> io::Result<Vec<Edit>> {
    let mut collector = Collector { session, conversations, edits: Vec::new() };
    collector.collect(&[], &mut Said { time: session.started, ..Said::default() })?;
    Ok(collector.edits)
}

/// The latest things said, as far as an edit needs them.
#[derive(Clone, Default)]
struct Said {
    time: i64,
    request: Option<String>,
    clear_request: Option<String>,
    reason: Option<String>,
}

struct Collector<'a, C> {
    session: &'a Session,
    conversations: &'a C,
    edits: Vec<Edit>,
}

impl<C: Conversations> Collector<'_, C> {
    fn collect(&mut self, agents: &[AgentStep], said: &mut Said) -> io::Result<()> {
        let (items, mut calls) = self.conversations.read(agents.last().map(|a| a.id.as_str()))?;
        for (index, item) in items.into_iter().enumerate() {
            match item {
                // A subagent's prompts come from the agent, not from the user.
                Item::User { text, .. } if agents.is_empty() => {
                    if let Some(request) = said.request.take()
                        && request.chars().count() >= CLEAR_REQUEST_CHARS
                    {
                        said.clear_request = Some(request);
                    }
                    said.request = Some(excerpt(&text));
                    said.reason = None;
                }
                Item::Assistant { text, .. } => said.reason = Some(excerpt(&text)),
                Item::Tool { id, name, summary, files, agent } => {
                    let details = id.as_ref().and_then(|id| calls.remove(id)).unwrap_or_default();
                    said.time = details.time.unwrap_or(said.time);
                    if !files.is_empty() {
                        self.add(agents, index, &id.unwrap_or_default(), files, details.diffs, said);
                    }
                    if let Some(id) = agent
                        && agents.len() < MAX_AGENT_DEPTH
                        && agents.iter().all(|a| a.id != id)
                    {
                        let name = if summary.is_empty() { name } else { summary };
                        let path = [agents, &[AgentStep { id, name }]].concat();
                        // Without its file, only its own edits are missing.
                        let _ = self.collect(&path, &mut said.clone());
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn add(
        &mut self,
        agents: &[AgentStep],
        item: usize,
        call_id: &str,
        files: Vec<String>,
        mut diffs: Vec<FileDiff>,
        said: &Said,
    ) {
        // Some edits, such as those of notebooks, have no diff.
        for file in files {
            let is_known = diffs
                .iter()
                .any(|d| [Some(&d.path), d.moved_to.as_ref()].contains(&Some(&file)));
            if !is_known {
                diffs.push(FileDiff::new(&file, Action::Updated));
            }
        }
        let unclear = |r: &String| r.chars().count() < CLEAR_REQUEST_CHARS;
        join_rewrites(&mut diffs);
        self.edits.extend(diffs.into_iter().enumerate().map(|(part, diff)| Edit {
            source: self.session.source,
            session: self.session.id.clone(),
            time: said.time,
            agents: agents.to_vec(),
            item,
            call_id: call_id.into(),
            part,
            request: said.request.clone(),
            earlier_request: said.request.as_ref().filter(|r| unclear(r)).and(said.clear_request.clone()),
            reason: said.reason.clone(),
            diff,
        }));
    }
}

/// Codex rewrites a file by deleting it and adding it again in one call.
fn join_rewrites(diffs: &mut Vec<FileDiff>) {
    let mut i = 0;
    while i < diffs.len() {
        let key = path_key(&diffs[i].path);
        let is_deleted = diffs[i].action == Action::Deleted;
        let mut later = diffs[i + 1..].iter_mut();
        match later.find(|d| d.action == Action::Added && path_key(&d.path) == key) {
            Some(added) if is_deleted => {
                added.action = Action::Written;
                diffs.remove(i);
            }
            _ => i += 1,
        }
    }
}

fn excerpt(text: &str) -> String {
    match text.char_indices().nth(MAX_EXCERPT_CHARS) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.into(),
    }
}

/// Puts the edits of all sessions in order, oldest first. `sessions` start with
/// the oldest.
fn in_order<'a>(sessions: impl Iterator<Item = &'a [Edit]>) -> Vec<&'a Edit> {
    // A forked session starts with a copy of the original's calls.
    let mut seen = HashSet::new();
    let mut edits: Vec<_> = sessions
        .flatten()
        .filter(|e| seen.insert((e.source, &e.call_id, e.time, e.part)))
        .collect();
    edits.sort_by_key(|e| e.time);
    edits
}

/// All files that were edited, latest first. `edits` are in order.
pub fn edited_files(edits: &[&Edit]) -> Vec<EditedFile> {
    struct Seen<'a> {
        path: &'a str,
        edits: usize,
        sessions: HashSet<(&'a str, &'a str)>,
        last_edited: i64,
    }
    let mut files: HashMap<String, Seen> = HashMap::new();
    for edit in edits {
        for path in [Some(&edit.diff.path), edit.diff.moved_to.as_ref()].into_iter().flatten() {
            let file = files.entry(path_key(path)).or_insert_with(|| Seen {
                path,
                edits: 0,
                sessions: HashSet::new(),
                last_edited: 0,
            });
            file.path = path;
            file.edits += 1;
            file.sessions.insert((edit.source, &edit.session));
            file.last_edited = edit.time;
        }
    }
    let mut files: Vec<_> = files
        .into_values()
        .map(|f| EditedFile {
            path: f.path.into(),
            edits: f.edits,
            sessions: f.sessions.len(),
            last_edited: f.last_edited,
            exists: is_local(f.path) && Path::new(f.path).is_file(),
        })
        .collect();
    files.sort_by(|a, b| b.last_edited.cmp(&a.last_edited).then_with(|| a.path.cmp(&b.path)));
    files
}

struct Found<'a> {
    path: String,
    /// Latest first.
    edits: Vec<&'a Edit>,
    current: Result<Current, String>,
    versions: Vec<Version>,
}

/// `None` if no session edited the file.
pub fn story(path: &str, history: &History) -> Option<FileStory> {
    let Found { path, edits, current, versions } = find(path, history)?;
    let (parts, problem) = match current {
        Ok(current) => (parts(&current.text, &edits), None),
        Err(problem) => (Vec::new(), Some(problem)),
    };
    let edits = edits.into_iter().map(|edit| story_edit(edit, &path)).collect();
    Some(FileStory { path, edits, parts, versions, problem })
}

pub fn version(path: &str, id: &str, history: &History) -> Option<FoundVersion> {
    let Found { path, current, versions, .. } = find(path, history)?;
    let version = versions.into_iter().find(|v| v.id == id)?;
    let data = match &version.file {
        Some(copy) => fs::read(copy).ok()?,
        None => current.as_ref().map_or(version.text.clone().into(), |now| now.style(&version.text)),
    };
    let (mut chars, mut lines) = (MAX_SHOWN_CHARS, MAX_SHOWN_LINES);
    let mut changes = current.ok().map(|now| versions::compare(&path, &version.text, &now.text));
    let diff_cut = changes.as_mut().is_some_and(|c| c.clip(&mut chars, &mut lines));
    let text: String = version.text.split_inclusive('\n').take(MAX_SHOWN_LINES).collect();
    let is_cut = diff_cut || text.len() < version.text.len();
    Some(FoundVersion { text, changes, is_cut, data, time: version.time, path })
}

fn find<'a>(path: &str, history: &History<'a>) -> Option<Found<'a>> {
    // Where the file was, and until when.
    let mut names = vec![(path_key(path), i64::MAX)];
    let mut name = path_key(path);
    // Earlier names, found on the way back, stop applying before the move.
    let mut related = Vec::new();
    for edit in history.edits.iter().rev() {
        let moved_here = edit.diff.moved_to.as_deref().is_some_and(|to| path_key(to) == name);
        if moved_here || path_key(&edit.diff.path) == name {
            related.push(*edit);
        }
        if moved_here {
            name = path_key(&edit.diff.path);
            names.push((name.clone(), edit.time));
        }
    }
    let path = related.first().map(|e| match &e.diff.moved_to {
        Some(to) if path_key(to) == path_key(path) => to.clone(),
        _ => e.diff.path.clone(),
    })?;

    let current = Current::read(&path);
    let belongs = |copy: &SavedCopy| {
        let key = path_key(&copy.path);
        let from = |i: usize| names.get(i + 1).map_or(i64::MIN, |(_, until)| *until);
        let mut names = names.iter().enumerate();
        names.any(|(i, (name, until))| *name == key && (from(i)..*until).contains(&copy.time))
    };
    let copies = history.copies.iter().filter(|copy| belongs(copy));
    let read = |copy: &&&SavedCopy| {
        let text = decode(&fs::read(&copy.file).ok()?).ok()?;
        Some(Copy { saved: (**copy).clone(), text })
    };
    let now = current.as_ref().ok().map(|c| c.text.as_str());
    let versions = versions::versions(now, &related, copies.filter_map(|c| read(&c)).collect());
    Some(Found { path, edits: related, current, versions })
}

fn story_edit(edit: &Edit, path: &str) -> StoryEdit {
    let count = |mark: char| {
        edit.diff.hunks.iter().flat_map(|h| &h.lines).filter(|l| l.starts_with(mark)).count()
    };
    StoryEdit {
        other_path: Some(&edit.diff.path).filter(|p| path_key(p) != path_key(path)).cloned(),
        action: edit.diff.action,
        added: count('+'),
        removed: count('-'),
        edit: edit.clone(),
    }
}

/// `edits` start with the latest.
fn parts(text: &str, edits: &[&Edit]) -> Vec<Part> {
    let mut blame = Blame::new(text.lines());
    let mut name = None;
    for (i, edit) in edits.iter().enumerate() {
        let diff = &edit.diff;
        let key = path_key(&diff.path);
        let to = diff.moved_to.as_deref().map(path_key);
        if to.is_some() && name.as_ref().is_some_and(|n| to.as_ref() != Some(n)) {
            // It was moved away, so what is there now is another file.
            blame.stop();
        }
        blame.undo(i, diff);
        name = Some(key);
    }

    let mut parts: Vec<Part> = Vec::new();
    for (i, (line, origin)) in text.lines().zip(blame.origins()).enumerate() {
        let (edit, likely) = (origin.map(|o| o.edit), origin.is_some_and(|o| o.likely));
        match parts.last_mut() {
            Some(part) if (part.edit, part.likely) == (edit, likely) => part.lines.push(line.into()),
            _ => parts.push(Part { edit, likely, first_line: i + 1, lines: vec![line.into()] }),
        }
    }
    parts
}

/// The file as it is now.
struct Current {
    /// With `\n` as line breaks.
    text: String,
    has_bom: bool,
    is_windows: bool,
}

impl Current {
    fn read(path: &str) -> Result<Self, String> {
        let data = read_current(path)?;
        let text = decode(&data)?;
        if text.lines().count() > MAX_FILE_LINES {
            return Err(TOO_LARGE.into());
        }
        Ok(Self {
            text,
            has_bom: data.starts_with(BOM.as_bytes()),
            is_windows: data.windows(2).any(|w| w == b"\r\n"),
        })
    }

    /// Writes a text the way this file is written.
    fn style(&self, text: &str) -> Vec<u8> {
        let text = if self.is_windows { text.replace('\n', "\r\n") } else { text.into() };
        let bom = if self.has_bom { BOM } else { "" };
        format!("{bom}{text}").into()
    }
}

const BOM: &str = "\u{feff}";
const TOO_LARGE: &str = "The file is too large to show.";

fn decode(data: &[u8]) -> Result<String, String> {
    if data.contains(&0) {
        return Err("This isn't a text file.".into());
    }
    let text = String::from_utf8_lossy(data);
    Ok(text.strip_prefix(BOM).unwrap_or(&text).replace("\r\n", "\n"))
}

fn read_current(path: &str) -> Result<Vec<u8>, String> {
    if !is_local(path) {
        return Err("Files on other computers aren't opened.".into());
    }
    let meta = match fs::metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err("This file no longer exists here.".into());
        }
        other => other.map_err(|e| format!("Could not read the file: {e}"))?,
    };
    if !meta.is_file() {
        return Err("This is no longer a file.".into());
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(TOO_LARGE.into());
    }
    fs::read(path).map_err(|e| format!("Could not read the file: {e}"))
}

/// Whether looking at a path stays on this computer. Paths come from
/// conversations, and opening `\\server\share` contacts that server.
fn is_local(path: &str) -> bool {
    let path = path.replace('/', "\\").to_lowercase();
    !path.starts_with(r"\\")
        || path.starts_with(r"\\wsl.localhost\")
        || path.starts_with(r"\\wsl$\")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{replacement, whole_file};

    fn edit(path: &str, action: Action, text: &str, time: i64) -> Edit {
        let hunks = match action {
            Action::Updated => vec![replacement("something else", text)],
            _ => whole_file(text),
        };
        Edit {
            source: "claude",
            session: format!("s{time}"),
            time,
            agents: Vec::new(),
            item: 0,
            call_id: format!("c{time}"),
            part: 0,
            request: None,
            earlier_request: None,
            reason: None,
            diff: FileDiff { hunks, ..FileDiff::new(path, action) },
        }
    }

    fn session() -> Session {
        Session {
            id: "s".into(),
            source: "claude",
            title: String::new(),
            started: 1,
            last_activity: 1,
            path: None,
            branches: Vec::new(),
            has_transcript: true,
            archived: false,
        }
    }

    struct Fake;

    impl Conversations for Fake {
        fn read(&self, agent: Option<&str>) -> io::Result<(Vec<Item>, ToolCalls)> {
            let user = |text: &str| Item::User { text: text.into(), time: None };
            let said = |text: &str| Item::Assistant { text: text.into(), time: None };
            let tool = |id: &str, file: &str, agent: Option<&str>| Item::Tool {
                id: Some(id.into()),
                name: "Edit".into(),
                summary: id.into(),
                files: if file.is_empty() { Vec::new() } else { vec![file.into()] },
                agent: agent.map(Into::into),
            };
            let items = match agent {
                None => vec![
                    user("Please make the cache expire at midnight."),
                    said("Plan"),
                    user("go ahead"),
                    tool("a", "x.c", None),
                    said("Now a helper"),
                    tool("start", "", Some("helper")),
                    tool("b", "x.c", None),
                ],
                // It must not be followed for ever.
                Some("helper") => {
                    vec![user("Task"), tool("c", "y.c", None), tool("again", "", Some("helper"))]
                }
                Some(_) => return Err(io::ErrorKind::NotFound.into()),
            };
            Ok((items, ToolCalls::new()))
        }
    }

    #[test]
    fn knows_why_each_edit_was_made() {
        let edits = edits_in(&session(), &Fake).unwrap();
        let calls: Vec<_> = edits.iter().map(|e| e.call_id.as_str()).collect();
        assert_eq!(calls, ["a", "c", "b"]);
        assert_eq!(edits[0].request.as_deref(), Some("go ahead"));
        assert!(edits[0].earlier_request.as_ref().unwrap().contains("midnight"));
        assert_eq!(edits[0].reason, None);
        assert_eq!(edits[1].agents[0].name, "start");
        assert_eq!(edits[1].request.as_deref(), Some("go ahead"));
        assert_eq!(edits[2].reason.as_deref(), Some("Now a helper"));
        assert_eq!(edits[2].item, 6);
    }

    #[test]
    fn deleting_and_adding_again_is_a_rewrite() {
        let diff = |path: &str, action| FileDiff::new(path, action);
        let mut diffs = vec![
            diff("/a", Action::Deleted),
            diff("/b", Action::Deleted),
            diff("/a", Action::Added),
        ];
        join_rewrites(&mut diffs);
        assert_eq!(diffs, [diff("/b", Action::Deleted), diff("/a", Action::Written)]);
    }

    #[test]
    fn follows_a_file_across_sessions_and_names() {
        let folder = std::env::temp_dir().join(format!("agentdig-story-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("new.c");
        fs::write(&file, "\u{feff}int first;\r\nint second;\r\nby hand\r\n").unwrap();
        let new = absolute(&file);
        let old = absolute(&folder.join("old.c"));

        let mut moved = edit(&old, Action::Updated, "int second;", 2);
        moved.diff.moved_to = Some(new.clone());
        let kept = folder.join("copy@v1");
        fs::write(&kept, "from the copy\r\n").unwrap();
        let copy = |path: &str, time| SavedCopy { path: path.into(), time, file: kept.clone() };
        let sessions = [
            SessionEdits {
                edits: vec![edit(&old, Action::Added, "int first;", 1), moved.clone()],
                // The second is of another file, which had the name before.
                copies: vec![copy(&old, 1), copy(&new, 1)],
            },
            // A fork repeats the edit.
            SessionEdits {
                edits: vec![moved, edit(&folder.join("other.c").to_string_lossy(), Action::Added, "x", 3)],
                copies: vec![],
            },
        ];
        let history = History::new(sessions.iter());
        assert_eq!(history.edits.len(), 3);

        let story = story(&new.to_uppercase(), &history).unwrap();
        assert_eq!(story.versions.len(), 1);
        let found = version(&new, &story.versions[0].id, &history).unwrap();
        assert_eq!((found.text.as_str(), found.data.as_slice()), ("from the copy\n", &b"from the copy\r\n"[..]));
        assert!(found.file_name().starts_with("new (") && found.file_name().ends_with(").c"));
        assert_eq!(found.changes.unwrap().hunks[0].lines[0], "-from the copy");
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(story.path, new);
        assert_eq!(story.problem, None);
        assert_eq!(story.edits.len(), 2);
        assert_eq!(story.edits[0].other_path.as_deref(), Some(old.as_str()));
        let parts: Vec<_> =
            story.parts.iter().map(|p| (p.edit, p.first_line, p.lines.join("|"))).collect();
        assert_eq!(
            parts,
            [
                (Some(1), 1, "int first;".into()),
                (Some(0), 2, "int second;".into()),
                (None, 3, "by hand".into())
            ]
        );
        let files = edited_files(&history.edits);
        assert_eq!((files.len(), files[0].edits, files[0].exists), (3, 1, false));
    }

    fn absolute(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn only_opens_edited_files_on_this_computer() {
        let there = edit(r"\\server\share\a.c", Action::Added, "x", 1);
        let story_of = |path: &str| story(path, &History { edits: vec![&there], copies: vec![] });
        assert!(story_of(r"C:\Windows\win.ini").is_none());
        assert!(story_of("//server/share/a.c").unwrap().problem.unwrap().contains("computers"));
        assert!(!is_local(r"\\?\C:\a") && is_local(r"C:\a") && is_local(r"\\wsl$\Ubuntu\a"));
    }
}
