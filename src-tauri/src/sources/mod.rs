mod claude;
mod codex;

use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::Serialize;

use crate::{
    archive::LastRun,
    export::{self, Document, Exported, Format, Options},
    labels::{self, AllLabels, LabelChange, LabelStore, Labels},
    file_story::{self, Conversations, EditedFile, FileStory, FoundVersion, History, SessionEdits},
    handover,
    launch::{self, ToolCommand},
    redact,
    search::{SearchIndex, SearchResults},
    session::{Session, SessionList, SourceInfo},
    session_cache::SessionCache,
    transcript::{Item, ToolCalls, ToolDetails},
    usage::{Request, SessionUsage, UsageIndex, UsageRow},
    versions::SavedCopy,
};

/// A tool whose sessions can be listed. To support another tool, implement
/// this in a new module and add it to `Registry::default`.
pub trait SessionSource: Send + Sync {
    fn info(&self) -> SourceInfo;

    /// Reads all sessions, in any order. A tool that isn't installed has no
    /// sessions; that is not a problem worth a warning.
    fn load(&self, warnings: &mut Vec<String>) -> Vec<Session>;

    /// The conversation, oldest first. `id` is from a session returned by `load`.
    fn transcript(&self, id: &str) -> io::Result<Vec<Item>>;

    /// The full input and output of every tool call in the session.
    fn tool_calls(&self, id: &str) -> io::Result<ToolCalls>;

    /// The conversation of a subagent the session started. `agent` is from an item.
    fn agent_transcript(&self, _id: &str, _agent: &str) -> io::Result<Vec<Item>> {
        Err(io::ErrorKind::NotFound.into())
    }

    fn agent_tool_calls(&self, _id: &str, _agent: &str) -> io::Result<ToolCalls> {
        Err(io::ErrorKind::NotFound.into())
    }

    /// Copies the tool kept of files that the session changed.
    fn saved_copies(&self, _id: &str) -> io::Result<Vec<SavedCopy>> {
        Ok(Vec::new())
    }

    /// The tokens of every request made in the session.
    fn requests(&self, id: &str) -> io::Result<Vec<Request>>;

    /// The latest summary the tool wrote when it compacted the session.
    fn summary(&self, _id: &str) -> io::Result<Option<String>> {
        Ok(None)
    }

    fn resume_command(&self, id: &str) -> ToolCommand;

    /// Starts a new session that may read `folder` besides its own.
    fn start_command(&self, prompt: &str, folder: &Path) -> ToolCommand;

    /// Adds the server that `app` runs to the tool, or removes it.
    fn connect_command(&self, app: &str, connect: bool) -> ToolCommand;

    fn is_connected(&self) -> bool;

    /// Copies new and changed sessions to the archive. Only needed for tools
    /// that delete old sessions.
    fn update_archive(&self, _problems: &mut Vec<String>) {}

    /// Puts an archived session back where the tool can resume it.
    fn restore(&self, _id: &str) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub items: Vec<Item>,
    /// Whether the session's folder is still there, so it can be opened or resumed in.
    pub folder_exists: bool,
}

/// A tool that can look up earlier sessions through AgentDig.
#[derive(Serialize)]
pub struct AgentTool {
    #[serde(flatten)]
    info: SourceInfo,
    connected: bool,
}

/// What AgentDig is called in the tools it is connected to.
const SERVER_NAME: &str = "agentdig";

pub struct Registry {
    sources: Vec<Box<dyn SessionSource>>,
    archiving: Mutex<()>,
    index: SearchIndex,
    labels: LabelStore,
    usage: UsageIndex,
    edits: SessionCache<SessionEdits>,
    /// Whether likely passwords and keys are left out of everything it returns.
    hides_secrets: bool,
}

impl Default for Registry {
    fn default() -> Self {
        Self {
            sources: vec![
                Box::new(claude::ClaudeSource::default()),
                Box::new(codex::CodexSource::default()),
            ],
            archiving: Mutex::default(),
            index: SearchIndex::default(),
            labels: LabelStore::default(),
            usage: UsageIndex::default(),
            edits: SessionCache::default(),
            hides_secrets: false,
        }
    }
}

impl Registry {
    pub fn for_agents() -> Self {
        Self { hides_secrets: true, ..Self::default() }
    }

    pub fn list(&self) -> SessionList {
        let mut warnings = Vec::new();
        let mut sessions = Vec::new();
        for source in &self.sources {
            sessions.extend(newest_per_id(source.load(&mut warnings)));
        }
        if self.hides_secrets {
            sessions.iter_mut().for_each(|s| s.title = redact::redact(&s.title));
        }
        sessions.sort_by(|a, b| b.last_activity.cmp(&a.last_activity).then(a.id.cmp(&b.id)));
        SessionList {
            sources: self.sources.iter().map(|s| s.info()).collect(),
            sessions,
            warnings,
        }
    }

    /// Finds sessions whose title, path, labels or conversation contain every term.
    pub fn search(&self, query: &str) -> SearchResults {
        // The UI reports labels that can't be read.
        let labels = self.labels.read().unwrap_or_default();
        self.search_in(query, &self.list().sessions, &labels)
    }

    pub fn search_in(&self, query: &str, sessions: &[Session], labels: &AllLabels) -> SearchResults {
        self.index.search(query, sessions, labels, |s| self.read(s))
    }

    /// The files each of these sessions changed, in the same order.
    pub fn changed_files_in(&self, sessions: &[Session]) -> Vec<Vec<String>> {
        self.index.changed_files(sessions, |s| self.read(s))
    }

    /// The files each session changed, by `labels::key`. Sessions that changed
    /// none are left out.
    pub fn changed_files(&self) -> BTreeMap<String, Vec<String>> {
        let sessions = self.list().sessions;
        let files = self.changed_files_in(&sessions);
        let by_session = sessions.iter().zip(files).filter(|(_, files)| !files.is_empty());
        by_session.map(|(s, files)| (labels::key(s.source, &s.id), files)).collect()
    }

    /// Every file that was edited in a session, latest first.
    pub fn edited_files(&self) -> Vec<EditedFile> {
        self.with_history(|history| file_story::edited_files(&history.edits))
    }

    /// Where a file that was edited in a session came from.
    pub fn file_story(&self, path: &str) -> Result<FileStory, String> {
        self.with_history(|history| file_story::story(path, history))
            .ok_or_else(|| "No recorded session edited this file.".into())
    }

    /// An earlier version of a file. `id` is from its story.
    pub fn file_version(&self, path: &str, id: &str) -> Result<FoundVersion, String> {
        self.with_history(|history| file_story::version(path, id, history))
            .ok_or_else(|| "This version can no longer be recovered.".into())
    }

    fn with_history<T>(&self, use_history: impl FnOnce(&History) -> T) -> T {
        let mut sessions = self.list().sessions;
        sessions.retain(|s| s.has_transcript);
        let edits = self.edits.update(&sessions, |session| {
            let conversations = Reader { source: self.source_of(session)?, id: &session.id };
            let edits = file_story::edits_in(session, &conversations).ok()?;
            // Copies are a bonus.
            let copies = conversations.source.saved_copies(&session.id).unwrap_or_default();
            Some(SessionEdits { edits, copies })
        });
        use_history(&History::new(edits.iter().rev().map(|e| e.as_ref())))
    }

    pub fn usage(&self) -> Vec<UsageRow> {
        self.usage.rows(&self.list().sessions, |session| {
            let items = self.read(session)?;
            // Without a transcript, only the prompts are known.
            let requests = match session.has_transcript {
                true => self.source_of(session)?.requests(&session.id).ok()?,
                false => Vec::new(),
            };
            Some(SessionUsage::new(&items, requests))
        })
    }

    fn read(&self, session: &Session) -> Option<Vec<Item>> {
        let mut items = self.source_of(session)?.transcript(&session.id).ok()?;
        if self.hides_secrets {
            redact::items(&mut items);
        }
        Some(items)
    }

    fn source_of(&self, session: &Session) -> Option<&dyn SessionSource> {
        self.sources.iter().find(|s| s.info().id == session.source).map(Box::as_ref)
    }

    pub fn labels(&self) -> Result<AllLabels, String> {
        let mut labels = self.labels.read()?;
        if self.hides_secrets {
            for labels in labels.values_mut() {
                labels.note = redact::redact(&labels.note);
                labels.title = labels.title.as_deref().map(redact::redact);
                labels.tags.iter_mut().for_each(|t| *t = redact::redact(t));
            }
        }
        Ok(labels)
    }

    pub fn update_labels(
        &self,
        source: &str,
        id: &str,
        change: LabelChange,
    ) -> Result<Labels, String> {
        self.labels.update(labels::key(source, id), change)
    }

    /// Brings the archive up to date and returns any problems.
    pub fn update_archive(&self) -> Vec<String> {
        let _one_at_a_time = self.archiving.lock().unwrap_or_else(|e| e.into_inner());
        let mut problems = Vec::new();
        for source in &self.sources {
            source.update_archive(&mut problems);
        }
        if let Err(e) = LastRun::save(&problems) {
            problems.push(format!("Could not write to the archive: {e}"));
        }
        problems
    }

    pub fn conversation(&self, source: &str, id: &str) -> Result<Conversation, String> {
        let (source, session) = self.find(source, id)?;
        let mut items = source.transcript(id).map_err(|e| format!("Could not read it: {e}"))?;
        if self.hides_secrets {
            redact::items(&mut items);
        }
        Ok(Conversation {
            items,
            folder_exists: folder(&session).is_ok(),
        })
    }

    pub fn agent(&self, source: &str, id: &str, agent: &str) -> Result<Vec<Item>, String> {
        let (source, _) = self.find(source, id)?;
        source.agent_transcript(id, agent).map_err(|e| format!("Could not read it: {e}"))
    }

    /// `agent` is the subagent that made the call, if it was one.
    pub fn tool_details(
        &self,
        source: &str,
        id: &str,
        agent: Option<&str>,
        call_id: &str,
    ) -> Result<ToolDetails, String> {
        let (source, _) = self.find(source, id)?;
        let calls = match agent {
            Some(agent) => source.agent_tool_calls(id, agent),
            None => source.tool_calls(id),
        };
        let mut details = calls
            .map_err(|e| format!("Could not read it: {e}"))?
            .remove(call_id)
            .ok_or("This tool call is no longer in the session.")?;
        if self.hides_secrets {
            let mut items =
                source.transcript(id).map_err(|e| format!("Could not read it: {e}"))?;
            redact::tool_details(&mut details, &mut items);
        }
        Ok(details.clipped())
    }

    /// A file name to suggest for the exported session.
    pub fn export_name(&self, source: &str, id: &str, format: Format) -> Result<String, String> {
        let (_, mut session) = self.find(source, id)?;
        let mut labels = self.labels.read()?.remove(&labels::key(source, id)).unwrap_or_default();
        // File names are seen by more people than files.
        session.title = redact::redact(&session.title);
        labels.title = labels.title.as_deref().map(redact::redact);
        Ok(export::file_name(&session, &labels, format))
    }

    /// The session as the contents of a file, and in how many places a likely
    /// password or key was left out.
    pub fn export(
        &self,
        source: &str,
        id: &str,
        options: Options,
    ) -> Result<(String, usize), String> {
        let (source, session) = self.find(source, id)?;
        document_to_export(source, session, &self.labels.read()?, options)
            .map(|(document, hidden)| (document.render(options.format), hidden))
            .map_err(|e| format!("Could not read it: {e}"))
    }

    /// Exports every session to a new folder inside `parent`. `progress` gets
    /// the number of finished sessions and the total.
    pub fn export_all(
        &self,
        parent: &Path,
        options: Options,
        progress: impl Fn(usize, usize) + Sync,
    ) -> Result<Exported, String> {
        let labels = self.labels.read()?;
        let list = self.list();
        let total = list.sessions.len();
        let read = |session: Session| {
            let source = self.source_of(&session).ok_or(io::ErrorKind::NotFound)?;
            document_to_export(source, session, &labels, options)
        };
        let done = |count| progress(count, total);
        let mut exported =
            export::export_all(parent, options.format, list.sessions, read, done)
                .map_err(|e| format!("Could not export: {e}"))?;
        exported.problems.extend(list.warnings);
        Ok(exported)
    }

    /// Continues the session in a new terminal window.
    pub fn resume(&self, source: &str, id: &str) -> Result<(), String> {
        let (source, session) = self.find(source, id)?;
        if !session.has_transcript {
            return Err("Only the prompts of this session remain.".into());
        }
        // Must not look like an option to the tool it is passed to.
        if id.starts_with('-') || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err("This session has an unexpected ID.".into());
        }
        let folder = folder(&session)?;
        if session.archived {
            source.restore(id).map_err(|e| format!("Could not restore the session: {e}"))?;
        }
        launch::open_terminal(folder, &source.resume_command(id))
    }

    pub fn prepare_handover(&self, source: &str, id: &str) -> Result<String, String> {
        let (source, session) = self.find(source, id)?;
        let failed = |e: io::Error| format!("Could not read it: {e}");
        let mut summary =
            if session.has_transcript { source.summary(id).map_err(failed)? } else { None };
        let mut document =
            document(source, session, &self.labels.read()?, false).map_err(failed)?;
        redact::document(&mut document, summary.as_mut());
        Ok(handover::note(&document, summary.as_deref()))
    }

    /// Starts a new session of the tool `target`, to continue this one.
    pub fn hand_over(
        &self,
        source: &str,
        id: &str,
        target: &str,
        note: &str,
        next: &str,
    ) -> Result<(), String> {
        let (source, session) = self.find(source, id)?;
        let target = self
            .sources
            .iter()
            .find(|s| s.info().id == target)
            .ok_or_else(|| format!("Unknown source “{target}”."))?;
        let project = folder(&session)?.to_path_buf();
        let failed = |e: io::Error| format!("Could not save the handover: {e}");
        let mut document =
            document(source, session, &self.labels.read()?, false).map_err(failed)?;
        redact::document(&mut document, None);
        let saved = handover::save(&document, note, next).map_err(failed)?;
        let command = target.start_command(&saved.prompt, &saved.folder);
        launch::open_terminal(&project, &command).inspect_err(|_| {
            // Nothing will read it. If this fails too, it only takes up space.
            let _ = fs::remove_dir_all(&saved.folder);
        })
    }

    pub fn agent_tools(&self) -> Vec<AgentTool> {
        let tools = self.sources.iter();
        tools.map(|s| AgentTool { info: s.info(), connected: s.is_connected() }).collect()
    }

    /// Runs the tool's own command, so AgentDig never writes to its settings.
    pub fn connect_agent(&self, source: &str, connect: bool) -> Result<(), String> {
        let source = self
            .sources
            .iter()
            .find(|s| s.info().id == source)
            .ok_or_else(|| format!("Unknown source “{source}”."))?;
        let app = std::env::current_exe().map_err(|e| format!("Could not find AgentDig: {e}"))?;
        let home = std::env::home_dir().ok_or("Could not find your user folder.")?;
        launch::open_terminal(&home, &source.connect_command(&app.to_string_lossy(), connect))
    }

    pub fn open_folder(&self, source: &str, id: &str) -> Result<(), String> {
        let (_, session) = self.find(source, id)?;
        tauri_plugin_opener::open_path(folder(&session)?, None::<&str>)
            .map_err(|e| format!("Could not open the folder: {e}"))
    }

    /// Looks the session up again, so the UI can only act on real sessions.
    fn find(&self, source: &str, id: &str) -> Result<(&dyn SessionSource, Session), String> {
        let source = self
            .sources
            .iter()
            .find(|s| s.info().id == source)
            .ok_or_else(|| format!("Unknown source “{source}”."))?;
        newest_per_id(source.load(&mut Vec::new()))
            .into_iter()
            .find(|s| s.id == id)
            .map(|session| (source.as_ref(), session))
            .ok_or_else(|| "This session no longer exists.".into())
    }
}

/// Reads the conversations of one session.
struct Reader<'a> {
    source: &'a dyn SessionSource,
    id: &'a str,
}

impl Conversations for Reader<'_> {
    fn read(&self, agent: Option<&str>) -> io::Result<(Vec<Item>, ToolCalls)> {
        let Self { source, id } = self;
        match agent {
            None => Ok((source.transcript(id)?, source.tool_calls(id)?)),
            Some(agent) => {
                Ok((source.agent_transcript(id, agent)?, source.agent_tool_calls(id, agent)?))
            }
        }
    }
}

fn document_to_export(
    source: &dyn SessionSource,
    session: Session,
    labels: &AllLabels,
    options: Options,
) -> io::Result<(Document, usize)> {
    let mut document = document(source, session, labels, options.tool_details)?;
    let hidden =
        if options.hide_secrets { redact::document(&mut document, None) } else { 0 };
    Ok((document, hidden))
}

fn document(
    source: &dyn SessionSource,
    session: Session,
    labels: &AllLabels,
    tool_details: bool,
) -> io::Result<Document> {
    Ok(Document {
        source_label: source.info().label,
        labels: labels.get(&labels::key(session.source, &session.id)).cloned().unwrap_or_default(),
        items: source.transcript(&session.id)?,
        tools: if tool_details && session.has_transcript {
            source.tool_calls(&session.id)?
        } else {
            ToolCalls::new()
        },
        session,
    })
}

fn folder(session: &Session) -> Result<&Path, String> {
    session
        .path
        .as_deref()
        .map(Path::new)
        .filter(|p| p.is_absolute() && p.is_dir())
        .ok_or_else(|| "The session's folder no longer exists.".into())
}

/// The most recently changed of `files`, when a session has more than one.
fn newest_file(files: impl Iterator<Item = PathBuf>) -> io::Result<PathBuf> {
    files
        .max_by_key(|f| f.metadata().and_then(|m| m.modified()).ok())
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// The same session can briefly exist in two files, e.g. while Codex
/// compresses it.
fn newest_per_id(sessions: Vec<Session>) -> Vec<Session> {
    let mut by_id: HashMap<String, Session> = HashMap::new();
    for session in sessions {
        match by_id.get(&session.id) {
            Some(seen) if seen.last_activity >= session.last_activity => {}
            _ => {
                by_id.insert(session.id.clone(), session);
            }
        }
    }
    by_id.into_values().collect()
}

/// Entries of `dir`; empty if it doesn't exist.
fn read_dir(dir: &Path, warnings: &mut Vec<String>) -> Vec<PathBuf> {
    match fs::read_dir(dir) {
        Ok(entries) => entries.flatten().map(|e| e.path()).collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            warnings.push(format!("Could not read {}: {e}", dir.display()));
            Vec::new()
        }
    }
}

/// Contents of `file`; empty if it doesn't exist.
fn read_file(file: &Path, warnings: &mut Vec<String>) -> Vec<u8> {
    match fs::read(file) {
        Ok(data) => data,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            warnings.push(format!("Could not read {}: {e}", file.display()));
            Vec::new()
        }
    }
}
