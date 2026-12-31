//! Claude Code: `projects/<project>/<session id>.jsonl` holds transcripts.
//! A folder `<session id>` next to it holds subagents and long tool results.
//!
//! Claude Code deletes old transcripts, so they are copied to AgentDig's archive.
//! For those deleted before that, `history.jsonl` still has every prompt typed.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::Deserialize;
use serde_json::{Value, value::RawValue};

use super::{SERVER_NAME, SessionSource, newest_file, read_dir, read_file};
use crate::{
    MCP_ARG,
    diff::{self, Action, FileDiff, Raw, Replacement},
    archive::{Archive, files_below},
    file_cache::FileCache,
    launch::ToolCommand,
    session::{Session, SourceInfo},
    transcript::{
        COMPACTED, INTERRUPTED, Item, ToolCalls, ToolDetails, block_texts, input_fields, json_lines,
        summarize_input,
    },
    usage::{Request, Tokens},
    util::{
        Content, UNTITLED, absolute_path, clean_path, clean_title, data_dir, parse_time, read_data,
    },
    versions::SavedCopy,
};

const INFO: SourceInfo = SourceInfo { id: "claude", label: "Claude Code" };

pub struct ClaudeSource {
    /// `<Claude's folder>/projects`
    projects: PathBuf,
    /// Copies of files from before Claude Code changed them.
    file_history: PathBuf,
    history: PathBuf,
    /// Claude Code's own state and settings, including the servers it uses.
    settings: PathBuf,
    archive: Archive,
    cache: FileCache<Option<Session>>,
}

impl Default for ClaudeSource {
    fn default() -> Self {
        let root = data_dir("CLAUDE_CONFIG_DIR", ".claude");
        // Next to the default folder, but inside another one.
        let settings = data_dir("CLAUDE_CONFIG_DIR", "").join(".claude.json");
        Self { settings, ..Self::new(&root, Archive::new(INFO.id)) }
    }
}

impl ClaudeSource {
    fn new(root: &Path, archive: Archive) -> Self {
        Self {
            projects: root.join("projects"),
            file_history: root.join("file-history"),
            history: root.join("history.jsonl"),
            settings: root.join(".claude.json"),
            archive,
            cache: FileCache::default(),
        }
    }

    /// Transcripts Claude Code still has, then archived ones it has deleted.
    fn files(&self, warnings: &mut Vec<String>) -> Vec<PathBuf> {
        let mut files = transcripts_in(&self.projects, ".jsonl", warnings);
        let present: HashSet<String> = files.iter().map(|f| file_id(f)).collect();
        let archived = transcripts_in(&self.archive.root, ".jsonl.zst", warnings);
        files.extend(archived.into_iter().filter(|f| !present.contains(&file_id(f))));
        files
    }

    fn archived_file(&self, id: &str) -> io::Result<PathBuf> {
        let files = transcripts_in(&self.archive.root, ".jsonl.zst", &mut Vec::new());
        newest_file(files.into_iter().filter(|f| file_id(f) == id))
    }

    fn history(&self, warnings: &mut Vec<String>) -> Vec<u8> {
        read_file(&self.history, warnings)
    }

    fn file(&self, id: &str) -> io::Result<PathBuf> {
        let files = self.files(&mut Vec::new()).into_iter();
        newest_file(files.filter(|f| file_id(f) == id))
    }

    fn read(&self, id: &str) -> io::Result<Vec<u8>> {
        read_data(&self.file(id)?)
    }

    /// The conversations of a session's subagents, by agent ID. Subagents of
    /// subagents are included.
    fn agent_files(&self, id: &str) -> io::Result<HashMap<String, PathBuf>> {
        let folder = self.file(id)?.with_file_name(id).join("subagents");
        if !folder.is_dir() {
            return Ok(HashMap::new());
        }
        let agent = |file: PathBuf| {
            let name = file.file_name()?.to_str()?;
            let name = name.strip_suffix(".zst").unwrap_or(name);
            let agent = name.strip_prefix("agent-")?.strip_suffix(".jsonl")?;
            // Unlike the older versions kept in the archive.
            (!agent.contains('.')).then(|| (agent.to_string(), file.clone()))
        };
        Ok(files_below(&folder)?.into_iter().filter_map(agent).collect())
    }

    fn read_agent(&self, id: &str, agent: &str) -> io::Result<Vec<u8>> {
        let file = self.agent_files(id)?.remove(agent);
        read_data(&file.ok_or(io::ErrorKind::NotFound)?)
    }

    fn keep_readable_agents(&self, id: &str, items: &mut [Item]) {
        let files = self.agent_files(id).unwrap_or_default();
        for item in items {
            if let Item::Tool { agent, .. } = item {
                agent.take_if(|a| !files.contains_key(a.as_str()));
            }
        }
    }
}

impl SessionSource for ClaudeSource {
    fn info(&self) -> SourceInfo {
        INFO
    }

    fn load(&self, warnings: &mut Vec<String>) -> Vec<Session> {
        let files = self.files(warnings);
        let on_disk: HashSet<String> = files.iter().map(|f| file_id(f)).collect();
        let transcripts = self.cache.load(files, warnings, read_transcript);
        let history = parse_history(&self.history(warnings));

        transcripts
            .into_iter()
            .flatten()
            .chain(history.into_iter().filter(|s| !on_disk.contains(&s.id)))
            .collect()
    }

    fn transcript(&self, id: &str) -> io::Result<Vec<Item>> {
        match self.read(id) {
            Ok(data) => {
                let mut items = parse_items(&data);
                self.keep_readable_agents(id, &mut items);
                Ok(items)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                Ok(history_items(&self.history(&mut Vec::new()), id))
            }
            Err(e) => Err(e),
        }
    }

    fn tool_calls(&self, id: &str) -> io::Result<ToolCalls> {
        Ok(parse_tool_calls(&self.read(id)?))
    }

    fn agent_transcript(&self, id: &str, agent: &str) -> io::Result<Vec<Item>> {
        let mut items = parse_agent_items(&self.read_agent(id, agent)?);
        self.keep_readable_agents(id, &mut items);
        Ok(items)
    }

    fn agent_tool_calls(&self, id: &str, agent: &str) -> io::Result<ToolCalls> {
        Ok(parse_tool_calls(&self.read_agent(id, agent)?))
    }

    /// Includes subagents, which are stored in files of their own.
    fn requests(&self, id: &str) -> io::Result<Vec<Request>> {
        let transcript = self.file(id)?;
        let mut requests = parse_requests(&read_data(&transcript)?);
        let extras = transcript.with_file_name(id);
        if extras.is_dir() {
            for file in files_below(&extras)? {
                if file.file_name().is_some_and(|n| n.to_string_lossy().contains(".jsonl")) {
                    requests.extend(parse_requests(&read_data(&file)?));
                }
            }
        }
        Ok(requests)
    }

    fn resume_command(&self, id: &str) -> ToolCommand {
        ToolCommand { program: "claude", args: vec!["--resume".into(), id.into()] }
    }

    fn summary(&self, id: &str) -> io::Result<Option<String>> {
        Ok(latest_summary(&self.read(id)?))
    }

    fn start_command(&self, prompt: &str, folder: &Path) -> ToolCommand {
        // Everything after --add-dir is taken for a folder.
        let args = vec![prompt.into(), "--add-dir".into(), folder.to_string_lossy().into()];
        ToolCommand { program: "claude", args }
    }

    fn connect_command(&self, app: &str, connect: bool) -> ToolCommand {
        let args: &[&str] = if connect {
            &["mcp", "add", "--scope", "user", SERVER_NAME, "--", app, MCP_ARG]
        } else {
            &["mcp", "remove", "--scope", "user", SERVER_NAME]
        };
        ToolCommand { program: "claude", args: args.iter().map(ToString::to_string).collect() }
    }

    fn is_connected(&self) -> bool {
        let settings = fs::read(&self.settings).unwrap_or_default();
        serde_json::from_slice::<Value>(&settings)
            .is_ok_and(|s| s["mcpServers"][SERVER_NAME].is_object())
    }

    fn update_archive(&self, problems: &mut Vec<String>) {
        let mut files = Vec::new();
        for transcript in transcripts_in(&self.projects, ".jsonl", problems) {
            let extras = transcript.with_extension("");
            if extras.is_dir() {
                match files_below(&extras) {
                    Ok(found) => files.extend(found),
                    Err(e) => problems.push(format!("Could not read {}: {e}", extras.display())),
                }
            }
            files.push(transcript);
        }
        for file in files {
            let Ok(relative) = file.strip_prefix(&self.projects) else { continue };
            match self.archive.store(&file, relative) {
                Ok(()) => {}
                // Deleted since it was listed.
                Err(e) if e.kind() == io::ErrorKind::NotFound && !file.exists() => {}
                Err(e) => problems.push(format!("Could not archive {}: {e}", file.display())),
            }
        }
    }

    fn saved_copies(&self, id: &str) -> io::Result<Vec<SavedCopy>> {
        let folder = self.file_history.join(id);
        if !folder.is_dir() {
            return Ok(Vec::new());
        }
        Ok(parse_saved_copies(&self.read(id)?, &folder))
    }

    fn restore(&self, id: &str) -> io::Result<()> {
        let transcript = self.archived_file(id)?;
        let extras = transcript.with_file_name(id);
        let mut files = if extras.is_dir() { files_below(&extras)? } else { Vec::new() };
        // Last, so the session only reappears once it is complete.
        files.push(transcript);
        for file in files {
            let relative = file.strip_prefix(&self.archive.root).map_err(io::Error::other)?;
            let original = self.projects.join(relative.with_extension(""));
            write_new(&original, &read_data(&file)?)?;
        }
        Ok(())
    }
}

/// Files named `<session id><suffix>` directly inside each project folder.
fn transcripts_in(projects: &Path, suffix: &str, warnings: &mut Vec<String>) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for project in read_dir(projects, warnings) {
        if project.is_dir() {
            files.extend(read_dir(&project, warnings));
        }
    }
    files.retain(|f| {
        let name = f.file_name().unwrap_or_default().to_string_lossy();
        // An ID has no dots, unlike the older versions kept in the archive.
        name.strip_suffix(suffix).is_some_and(|id| !id.is_empty() && !id.contains('.'))
    });
    files
}

/// Writes a file unless it already exists, and leaves nothing behind if it fails.
/// It gets the current time, so Claude Code doesn't clean it up right away.
fn write_new(file: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut handle = match fs::File::create_new(file) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Ok(()),
        result => result?,
    };
    let written = handle.write_all(data).and_then(|()| handle.sync_all());
    if written.is_err() {
        drop(handle);
        let _ = fs::remove_file(file);
    }
    written
}

fn is_archived(file: &Path) -> bool {
    file.extension().is_some_and(|e| e == "zst")
}

fn file_id(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    name.split('.').next().unwrap_or_default().into()
}

fn read_transcript(file: &Path) -> io::Result<Option<Session>> {
    let session = parse_transcript(file_id(file), &read_data(file)?);
    Ok(session.map(|s| Session { archived: is_archived(file), ..s }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry<'a> {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Option<String>,
    cwd: Option<String>,
    git_branch: Option<String>,
    custom_title: Option<String>,
    ai_title: Option<String>,
    #[serde(default)]
    is_meta: bool,
    #[serde(default)]
    is_compact_summary: bool,
    #[serde(borrow)]
    message: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Message {
    content: Content,
}

/// `None` if nothing was ever said in the session.
fn parse_transcript(id: String, data: &[u8]) -> Option<Session> {
    let mut path = None;
    let mut branches: Vec<String> = Vec::new();
    let mut started = None;
    let mut last_activity = None;
    let mut custom_title = None;
    let mut ai_title = None;
    let mut prompt = None;
    let mut has_reply = false;

    for line in data.split(|b| *b == b'\n') {
        // Skips blank lines and a last line that is still being written.
        let Ok(entry) = serde_json::from_slice::<Entry>(line) else { continue };
        custom_title = entry.custom_title.or(custom_title);
        ai_title = entry.ai_title.or(ai_title);
        path = path.or(entry.cwd);

        let is_user = entry.kind == "user";
        if !is_user && entry.kind != "assistant" {
            continue;
        }
        has_reply |= !is_user;
        let time = entry.timestamp.as_deref().and_then(parse_time);
        started = started.or(time);
        // `HEAD` means that no branch was checked out.
        if let Some(branch) = entry.git_branch
            && !branch.is_empty()
            && branch != "HEAD"
            && branches.last() != Some(&branch)
        {
            branches.retain(|b| *b != branch);
            branches.push(branch);
        }
        last_activity = time.or(last_activity);
        if is_user && prompt.is_none() && !entry.is_meta && !entry.is_compact_summary {
            prompt = entry
                .message
                .and_then(|m| serde_json::from_str::<Message>(m.get()).ok())
                .and_then(|m| m.content.into_texts().iter().find_map(|t| prompt_title(t)));
        }
    }

    let title = [custom_title, ai_title]
        .into_iter()
        .flatten()
        .find_map(|t| clean_title(&t))
        .or(prompt);
    if title.is_none() && !has_reply {
        return None;
    }
    branches.reverse();
    Some(Session {
        id,
        source: INFO.id,
        title: title.unwrap_or_else(|| UNTITLED.into()),
        started: started?,
        last_activity: last_activity?,
        path: path.map(|p| clean_path(&p)),
        branches,
        has_transcript: true,
        archived: false,
    })
}

/// Whether the tool inserted this text by itself.
fn is_injected(text: &str) -> bool {
    const INJECTED: [&str; 6] = [
        "<command-",
        "<local-command-",
        "<system-reminder>",
        "<ide_",
        "<task-notification>",
        INTERRUPTION,
    ];
    let text = text.trim_start();
    INJECTED.iter().any(|prefix| text.starts_with(prefix))
}

const INTERRUPTION: &str = "[Request interrupted";

fn prompt_title(text: &str) -> Option<String> {
    if is_injected(text) { None } else { clean_title(&unwrap_pastes(text)) }
}

/// Removes the `<pasted_content>` tags around pasted text, but not the text.
fn unwrap_pastes(text: &str) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(start) =
        ["<pasted_content", "</pasted_content"].iter().filter_map(|tag| rest.find(tag)).min()
        && let Some(length) = rest[start..].find('>')
    {
        result += &rest[..start];
        rest = &rest[start + length + 1..];
    }
    result + rest
}

fn parse_items(data: &[u8]) -> Vec<Item> {
    let mut entries: Vec<Value> = json_lines(data).collect();
    entries.retain(|e| e["isSidechain"] != true);
    items_of(&entries, &rewound_entries(&entries))
}

/// The conversation in a subagent's own file. Those can't be rewound.
fn parse_agent_items(data: &[u8]) -> Vec<Item> {
    items_of(&json_lines(data).collect::<Vec<_>>(), &HashSet::new())
}

fn items_of(entries: &[Value], rewound: &HashSet<&str>) -> Vec<Item> {
    let succeeded = succeeded_calls(entries);
    let agents = started_agents(entries);

    let mut items = Vec::new();
    for entry in entries {
        if entry["uuid"].as_str().is_some_and(|id| rewound.contains(id)) {
            continue;
        }
        let content = &entry["message"]["content"];
        let time = entry["timestamp"].as_str().and_then(parse_time);
        match entry["type"].as_str() {
            Some("user") if entry["isCompactSummary"] == true => {
                items.push(Item::notice(COMPACTED));
            }
            Some("user") if entry["isMeta"] != true => {
                let texts = block_texts(content);
                if texts.iter().any(|t| t.starts_with(INTERRUPTION)) {
                    items.push(Item::notice(INTERRUPTED));
                }
                let text = texts.iter().filter_map(|t| shown_prompt(t)).collect::<Vec<_>>();
                if !text.is_empty() {
                    items.push(Item::User { text: text.join("\n\n"), time });
                }
            }
            Some("assistant") => {
                for block in content.as_array().into_iter().flatten() {
                    match block["type"].as_str() {
                        Some("text") => {
                            let text = block["text"].as_str().unwrap_or_default().trim();
                            if !text.is_empty() {
                                items.push(Item::Assistant { text: text.into(), time });
                            }
                        }
                        Some("tool_use") => items.push(Item::Tool {
                            id: block["id"].as_str().map(Into::into),
                            name: block["name"].as_str().unwrap_or("Tool").into(),
                            summary: summarize_input(&block["input"]),
                            files: edited_file(block, entry, &succeeded).into_iter().collect(),
                            agent: block["id"]
                                .as_str()
                                .and_then(|id| agents.get(id))
                                .map(|agent| agent.to_string()),
                        }),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    items
}

/// IDs of tool calls that finished without an error.
fn succeeded_calls(entries: &[Value]) -> HashSet<&str> {
    entries
        .iter()
        .flat_map(|e| e["message"]["content"].as_array().into_iter().flatten())
        .filter(|block| block["type"] == "tool_result" && block["is_error"] != true)
        .filter_map(|block| block["tool_use_id"].as_str())
        .collect()
}

/// The subagents started by tool calls, by call ID.
fn started_agents(entries: &[Value]) -> HashMap<&str, &str> {
    entries
        .iter()
        .filter_map(|entry| {
            let agent = entry["toolUseResult"]["agentId"].as_str()?;
            let content = entry["message"]["content"].as_array()?;
            Some((content.iter().find_map(|block| block["tool_use_id"].as_str())?, agent))
        })
        .collect()
}

/// The file a tool call changed, if it did.
fn edited_file(call: &Value, entry: &Value, succeeded: &HashSet<&str>) -> Option<String> {
    let path = match call["name"].as_str()? {
        "Edit" | "MultiEdit" | "Write" => call["input"]["file_path"].as_str()?,
        "NotebookEdit" => call["input"]["notebook_path"].as_str()?,
        _ => return None,
    };
    let folder = clean_path(entry["cwd"].as_str().unwrap_or_default());
    succeeded.contains(call["id"].as_str()?).then(|| absolute_path(&folder, path))
}

/// A prompt as the user would recognize it; `None` if they didn't write it.
fn shown_prompt(text: &str) -> Option<String> {
    let tag = |name: &str| {
        let (_, rest) = text.split_once(&format!("<{name}>"))?;
        Some(rest.split_once(&format!("</{name}>"))?.0.trim())
    };
    if text.trim_start().starts_with("<command-") {
        let command = format!("{} {}", tag("command-name")?, tag("command-args").unwrap_or(""));
        return Some(command.trim_end().into());
    }
    if is_injected(text) {
        return None;
    }
    let text = unwrap_pastes(text).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// IDs of entries the user discarded by rewinding to an earlier point.
///
/// Entries form a tree, and the last message is on the current branch. Being off
/// that branch isn't enough: results of parallel tool calls are too. A discarded
/// branch is one that starts with a prompt.
fn rewound_entries(entries: &[Value]) -> HashSet<&str> {
    let is_message = |e: &Value| e["type"] == "user" || e["type"] == "assistant";
    let is_prompt = |e: &Value| {
        let content = &e["message"]["content"];
        e["type"] == "user"
            && e["isMeta"] != true
            && (content.is_string() || content[0]["type"] == "text")
    };
    let by_id: HashMap<&str, &Value> =
        entries.iter().filter_map(|e| Some((e["uuid"].as_str()?, e))).collect();
    // Compaction starts a new tree that points back at the old one.
    let parent = |e: &'_ Value| -> Option<String> {
        e["parentUuid"].as_str().or(e["logicalParentUuid"].as_str()).map(Into::into)
    };

    let mut current = HashSet::new();
    let mut next = entries
        .iter()
        .rfind(|e| is_message(e))
        .and_then(|e| e["uuid"].as_str())
        .map(String::from);
    while let Some(id) = next {
        // If the branch is broken, what came before it can't be judged.
        let Some((id, entry)) = by_id.get_key_value(id.as_str()) else { return HashSet::new() };
        if !current.insert(*id) {
            return HashSet::new();
        }
        next = parent(entry);
    }

    let mut rewound = HashSet::new();
    for start in entries.iter().filter(|e| is_message(e)) {
        let mut seen = HashSet::new();
        let mut entry = start;
        while let Some(id) = entry["uuid"].as_str()
            && !current.contains(id)
            && seen.insert(id)
        {
            if is_prompt(entry) {
                rewound.extend(start["uuid"].as_str());
                break;
            }
            match parent(entry).and_then(|p| by_id.get(p.as_str()).copied()) {
                Some(p) => entry = p,
                None => break,
            }
        }
    }
    rewound
}

fn parse_tool_calls(data: &[u8]) -> ToolCalls {
    let mut calls = ToolCalls::new();
    for entry in json_lines(data) {
        // Other entries may repeat a call after its result.
        if entry["type"] != "assistant" && entry["type"] != "user" {
            continue;
        }
        for block in entry["message"]["content"].as_array().into_iter().flatten() {
            if block["type"] == "tool_use"
                && let Some(id) = block["id"].as_str()
            {
                let input = input_fields(&block["input"]);
                let diffs = proposed_diff(block, &entry).into_iter().collect();
                let time = entry["timestamp"].as_str().and_then(parse_time);
                calls.insert(id.into(), ToolDetails { time, input, diffs, ..Default::default() });
            } else if block["type"] == "tool_result"
                && let Some(id) = block["tool_use_id"].as_str()
            {
                let output = block_texts(&block["content"]).join("\n");
                let call = calls.entry(id.into()).or_default();
                call.output = Some(output);
                call.applied = Some(block["is_error"] != true);
                if let Some(diff) = call.diffs.first_mut() {
                    use_recorded_diff(diff, &entry["toolUseResult"]);
                }
            }
        }
    }
    calls
}

/// What an edit asks for. Its result may tell more precisely what changed.
fn proposed_diff(call: &Value, entry: &Value) -> Option<FileDiff> {
    let input = &call["input"];
    let replaced = |edit: &Value| {
        Some(diff::replacement(edit["old_string"].as_str()?, edit["new_string"].as_str()?))
    };
    let (action, hunks) = match call["name"].as_str()? {
        "Edit" => (Action::Updated, vec![replaced(input)?]),
        "MultiEdit" => {
            (Action::Updated, input["edits"].as_array()?.iter().filter_map(replaced).collect())
        }
        "Write" => (Action::Written, diff::whole_file(input["content"].as_str()?)),
        _ => return None,
    };
    let folder = clean_path(entry["cwd"].as_str().unwrap_or_default());
    let path = absolute_path(&folder, input["file_path"].as_str()?);
    let replacement = |edit: &Value| {
        Some(Replacement {
            old: unix_lines(edit["old_string"].as_str()?),
            new: unix_lines(edit["new_string"].as_str()?),
            all: edit["replace_all"] == true,
        })
    };
    let raw = Raw {
        after: input["content"].as_str().map(unix_lines),
        replacements: match input["edits"].as_array() {
            Some(edits) => edits.iter().filter_map(replacement).collect(),
            None => replacement(input).into_iter().collect(),
        },
        ..Raw::default()
    };
    Some(FileDiff { hunks, raw, ..FileDiff::new(&path, action) })
}

/// Uses the diff Claude Code recorded when it made the edit, if there is one.
fn use_recorded_diff(diff: &mut FileDiff, result: &Value) {
    diff.raw.before = result["originalFile"].as_str().map(unix_lines);
    if result["userModified"] == true {
        // Not what was asked for, so it can't be repeated or undone.
        diff.raw.after = None;
        diff.raw.replacements.clear();
    }
    if result["type"] == "create" {
        // The proposed contents are the diff.
        diff.action = Action::Added;
    } else if let Some(hunks) = diff::recorded_hunks(&result["structuredPatch"]) {
        diff.action = Action::Updated;
        diff.hunks = hunks;
    }
}

/// The copies Claude Code kept of files before it changed them.
fn parse_saved_copies(data: &[u8], folder: &Path) -> Vec<SavedCopy> {
    let mut copies: HashMap<String, SavedCopy> = HashMap::new();
    let mut cwd = String::new();
    for entry in json_lines(data) {
        if let Some(path) = entry["cwd"].as_str() {
            cwd = clean_path(path);
        }
        for (path, copy) in entry["snapshot"]["trackedFileBackups"].as_object().into_iter().flatten() {
            // Without a name, there was no file yet.
            let Some(name) = copy["backupFileName"].as_str() else { continue };
            let Some(time) = copy["backupTime"].as_str().and_then(parse_time) else { continue };
            // It must not lead out of the folder.
            if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '@') {
                continue;
            }
            let path = match (copy["realParentDir"].as_str(), path.rsplit(['/', '\\']).next()) {
                (Some(parent), Some(file)) => absolute_path(&clean_path(parent), file),
                _ => absolute_path(&cwd, path),
            };
            let saved = SavedCopy { path, time, file: folder.join(name) };
            copies.entry(name.into()).or_insert(saved);
        }
    }
    copies.into_values().collect()
}

fn unix_lines(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// The summary itself, without what Claude Code adds around it.
fn latest_summary(data: &[u8]) -> Option<String> {
    let entry = json_lines(data)
        .filter(|e| e["isCompactSummary"] == true && e["isSidechain"] != true)
        .last()?;
    let mut text = block_texts(&entry["message"]["content"]).join("\n");
    const NOTE: (&str, &str) = ("<system-reminder>", "</system-reminder>");
    while let Some(start) = text.find(NOTE.0)
        && let Some(length) = text[start..].find(NOTE.1)
    {
        text.replace_range(start..start + length + NOTE.1.len(), "");
    }
    let summary = text.split_once("\nSummary:").map_or(text.as_str(), |(_, rest)| rest);
    let summary = summary.split("\nIf you need specific details from before compaction").next()?;
    let summary = summary.trim();
    (!summary.is_empty()).then(|| summary.into())
}

fn parse_requests(data: &[u8]) -> Vec<Request> {
    let mut requests = Vec::new();
    for entry in json_lines(data) {
        let message = &entry["message"];
        let usage = &message["usage"];
        // Messages Claude Code writes itself have the model `<synthetic>`.
        let (Some(model), Some(time)) = (
            message["model"].as_str().filter(|m| !m.starts_with('<')),
            entry["timestamp"].as_str().and_then(parse_time),
        ) else {
            continue;
        };
        if entry["type"] != "assistant" || !usage.is_object() {
            continue;
        }
        let count = |name: &str| usage[name].as_u64().unwrap_or(0);
        requests.push(Request {
            // Each part of a reply is an entry that repeats the usage of the whole.
            id: message["id"].as_str().map(Into::into),
            time,
            model: model.into(),
            tokens: Tokens {
                input: count("input_tokens"),
                cache_read: count("cache_read_input_tokens"),
                cache_write: count("cache_creation_input_tokens"),
                output: count("output_tokens"),
            },
        });
    }
    requests
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HistoryEntry {
    display: String,
    timestamp: i64,
    project: Option<String>,
    session_id: Option<String>,
    #[serde(default)]
    pasted_contents: BTreeMap<u32, Paste>,
}

#[derive(Deserialize)]
struct Paste {
    /// Missing when the text was too long to keep in the history file.
    content: Option<String>,
}

impl HistoryEntry {
    /// The prompt as a title. If it is nothing but `[Pasted text #1]` markers,
    /// that is the pasted text, or `None` if the text wasn't kept.
    fn title(&self) -> Option<String> {
        let mut rest = self.display.trim();
        while rest.starts_with("[Pasted text #")
            && let Some((_, after)) = rest.split_once(']')
        {
            rest = after.trim_start();
        }
        if !rest.is_empty() {
            return clean_title(&self.display);
        }
        self.pasted_contents
            .values()
            .find_map(|p| clean_title(p.content.as_deref()?))
    }

    /// The prompt with `[Pasted text #1]` markers replaced by the text, where kept.
    fn full_text(&self) -> String {
        let mut result = String::new();
        let mut rest = self.display.as_str();
        while let Some((before, marker)) = rest.split_once("[Pasted text #")
            && let Some((label, after)) = marker.split_once(']')
        {
            let number: String = label.chars().take_while(char::is_ascii_digit).collect();
            let paste = number.parse().ok().and_then(|n: u32| self.pasted_contents.get(&n));
            result += before;
            match paste.and_then(|p| p.content.as_deref()) {
                Some(content) => result += content,
                None => result += &format!("[Pasted text #{label}]"),
            }
            rest = after;
        }
        result + rest
    }
}

fn parse_history(data: &[u8]) -> Vec<Session> {
    struct Partial {
        title: Option<String>,
        /// Used if no prompt gives a readable title.
        fallback: Option<String>,
        started: i64,
        last_activity: i64,
        path: Option<String>,
    }

    let mut sessions: HashMap<String, Partial> = HashMap::new();
    for line in data.split(|b| *b == b'\n') {
        let Ok(entry) = serde_json::from_slice::<HistoryEntry>(line) else { continue };
        let Some(id) = entry.session_id.clone() else { continue };
        let session = sessions.entry(id).or_insert(Partial {
            title: None,
            fallback: None,
            started: entry.timestamp,
            last_activity: entry.timestamp,
            path: entry.project.clone(),
        });
        session.started = session.started.min(entry.timestamp);
        session.last_activity = session.last_activity.max(entry.timestamp);
        if session.title.is_none() && !is_slash_command(&entry.display) {
            session.title = entry.title();
            session.fallback = session.fallback.take().or_else(|| clean_title(&entry.display));
        }
    }

    // Sessions with only slash commands such as /login had no conversation.
    sessions
        .into_iter()
        .filter_map(|(id, s)| {
            Some(Session {
                id,
                source: INFO.id,
                title: s.title.or(s.fallback)?,
                started: s.started,
                last_activity: s.last_activity,
                path: s.path.map(|p| clean_path(&p)),
                branches: Vec::new(),
                has_transcript: false,
                archived: false,
            })
        })
        .collect()
}

/// The prompts of a session whose transcript is gone.
fn history_items(data: &[u8], id: &str) -> Vec<Item> {
    data.split(|b| *b == b'\n')
        .filter_map(|line| serde_json::from_slice::<HistoryEntry>(line).ok())
        .filter(|entry| entry.session_id.as_deref() == Some(id))
        .map(|entry| Item::User { text: entry.full_text(), time: Some(entry.timestamp) })
        .collect()
}

/// `/login` or `/model opus`, but not a prompt starting with a path like `/etc/hosts`.
fn is_slash_command(prompt: &str) -> bool {
    prompt
        .trim_start()
        .strip_prefix('/')
        .and_then(|rest| rest.split_whitespace().next())
        .is_some_and(|name| !name.contains('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use crate::transcript::changed_files;
    use crate::archive::tests::TempDir;

    fn parse(lines: &[&str]) -> Option<Session> {
        parse_transcript("id".into(), lines.join("\n").as_bytes())
    }

    const USER: &str = r#"{"type":"user","timestamp":"2026-01-01T00:00:00Z","cwd":"E:\\a","message":{"role":"user","content":"Fix\nthe bug"}}"#;
    const REPLY: &str = r#"{"type":"assistant","timestamp":"2026-01-01T00:00:05Z","cwd":"E:\\a\\sub","message":{"role":"assistant","content":[{"type":"text","text":"ok"}]}}"#;

    #[test]
    fn shows_what_edits_changed() {
        let use_ = |id: &str, name: &str, input: Value| {
            json!({"type": "assistant", "cwd": r"E:\a", "message": {"content":
                [{"type": "tool_use", "id": id, "name": name, "input": input}]}})
        };
        let result = |id: &str, error: bool, result: Value| {
            json!({"type": "user", "toolUseResult": result, "message": {"content":
                [{"type": "tool_result", "tool_use_id": id, "is_error": error, "content": ""}]}})
        };
        let edit = json!({"file_path": "x.c", "old_string": "a\nb", "new_string": "a\nc"});
        let write = json!({"file_path": r"E:\a\n.c", "content": "one\ntwo\n"});
        let patch = json!([{"oldStart": 7, "newStart": 7, "lines": ["-b", "+c"]}]);
        let lines = [
            use_("1", "Edit", edit.clone()),
            result("1", false, json!({"structuredPatch": patch})),
            use_("2", "Edit", edit),
            result("2", true, json!("Error: not found")),
            use_("3", "Write", write.clone()),
            result("3", false, json!({"type": "create", "structuredPatch": []})),
            use_("4", "Write", write),
            use_("5", "Bash", json!({"command": "ls"})),
            json!({"type": "api-request-blob", "message": use_("1", "Edit", json!({}))["message"]}),
        ];
        let calls = parse_tool_calls(lines.map(|l| l.to_string()).join("\n").as_bytes());
        let diff = |id: &str| &calls[id].diffs[0];
        assert_eq!(diff("1").path, r"E:\a\x.c");
        assert_eq!((diff("1").hunks[0].old_start, calls["1"].applied), (Some(7), Some(true)));
        assert_eq!(diff("1").hunks[0].lines, ["-b", "+c"]);
        assert_eq!(diff("2").hunks[0].lines, [" a", "-b", "+c"]);
        assert_eq!(calls["2"].applied, Some(false));
        assert_eq!((diff("3").action, diff("4").action), (Action::Added, Action::Written));
        assert_eq!(diff("3").hunks[0].lines, ["+one", "+two"]);
        assert_eq!(calls["4"].applied, None);
        assert!(calls["5"].diffs.is_empty());
    }

    #[test]
    fn uses_first_prompt_start_path_and_last_message_time() {
        let later_bookkeeping = r#"{"type":"system","timestamp":"2026-02-01T00:00:00Z"}"#;
        let s = parse(&[USER, REPLY, later_bookkeeping, r#"{"type":"assi"#]).unwrap();
        assert_eq!(s.title, "Fix the bug");
        assert_eq!(s.path.as_deref(), Some(r"E:\a"));
        assert_eq!(Some(s.started), parse_time("2026-01-01T00:00:00Z"));
        assert_eq!(Some(s.last_activity), parse_time("2026-01-01T00:00:05Z"));
    }

    #[test]
    fn prefers_custom_then_latest_ai_title() {
        let ai = r#"{"type":"ai-title","aiTitle":"First"}"#;
        let ai2 = r#"{"type":"ai-title","aiTitle":"Second"}"#;
        let custom = r#"{"type":"custom-title","customTitle":"Mine"}"#;
        assert_eq!(parse(&[USER, ai, ai2]).unwrap().title, "Second");
        assert_eq!(parse(&[USER, custom, ai]).unwrap().title, "Mine");
    }

    #[test]
    fn skips_sessions_with_only_commands() {
        let login = r#"{"type":"user","timestamp":"2026-01-01T00:00:00Z","message":{"content":"<command-name>/login</command-name>"}}"#;
        assert!(parse(&[login]).is_none());
        assert_eq!(parse(&[login, REPLY]).unwrap().title, UNTITLED);
    }

    #[test]
    fn groups_history_by_session() {
        let data = r#"{"display":"/model opus","timestamp":1,"project":"E:\\a","sessionId":"x"}
{"display":"/etc/hosts is wrong","timestamp":2,"project":"E:\\a","sessionId":"x"}
{"display":"thanks","timestamp":3,"project":"E:\\a","sessionId":"x"}
{"display":"/login","timestamp":4,"project":"E:\\a","sessionId":"y"}"#;
        let sessions = parse_history(data.as_bytes());
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].title, "/etc/hosts is wrong");
        assert_eq!((sessions[0].started, sessions[0].last_activity), (1, 3));
        assert!(!sessions[0].has_transcript);
    }

    #[test]
    fn titles_history_from_pasted_text() {
        let title = |data: &str| parse_history(data.as_bytes()).remove(0).title;
        let kept = r#"{"display":"[Pasted text #1 +3 lines]","pastedContents":{"1":{"id":1,"type":"text","content":"int main"}},"timestamp":1,"sessionId":"x"}"#;
        let lost = r#"{"display":"[Pasted text #1]","pastedContents":{"1":{"id":1,"type":"text","contentHash":"ab"}},"timestamp":1,"sessionId":"x"}"#;
        let next = r#"{"display":"why?","pastedContents":{},"timestamp":2,"sessionId":"x"}"#;
        assert_eq!(title(kept), "int main");
        assert_eq!(title(&format!("{lost}\n{next}")), "why?");
        assert_eq!(title(lost), "[Pasted text #1]");
        let items = history_items(kept.as_bytes(), "x");
        assert_eq!(items, [Item::User { text: "int main".into(), time: Some(1) }]);
    }

    #[test]
    fn archives_deleted_sessions_and_restores_them() {
        let dir = TempDir::new("claude");
        let source = ClaudeSource::new(&dir.0, Archive { root: dir.0.join("archive") });
        let transcript = dir.0.join("projects/p/x.jsonl");
        let result = dir.0.join("projects/p/x/tool-results/r.txt");
        fs::create_dir_all(result.parent().unwrap()).unwrap();
        fs::write(&transcript, [USER, REPLY].join("\n")).unwrap();
        fs::write(&result, "long").unwrap();

        let mut problems = Vec::new();
        source.update_archive(&mut problems);
        let load = || source.load(&mut Vec::new());
        assert_eq!(load().len(), 1);
        assert!(!load()[0].archived);

        fs::remove_dir_all(dir.0.join("projects")).unwrap();
        source.update_archive(&mut problems);
        assert_eq!(load().len(), 1);
        assert!(load()[0].archived);
        assert_eq!(load()[0].title, "Fix the bug");
        assert_eq!(source.transcript("x").unwrap().len(), 2);

        source.restore("x").unwrap();
        assert!(!load()[0].archived);
        assert_eq!(fs::read_to_string(&transcript).unwrap(), [USER, REPLY].join("\n"));
        assert_eq!(fs::read_to_string(&result).unwrap(), "long");

        // Restoring again must not replace a session that has continued.
        fs::write(&transcript, "newer").unwrap();
        source.restore("x").unwrap();
        assert_eq!(fs::read_to_string(&transcript).unwrap(), "newer");
        assert!(problems.is_empty(), "{problems:?}");
    }

    #[test]
    fn opens_subagents_also_from_the_archive() {
        let dir = TempDir::new("agents");
        let source = ClaudeSource::new(&dir.0, Archive { root: dir.0.join("archive") });
        let agents = dir.0.join("projects/p/x/subagents");
        fs::create_dir_all(&agents).unwrap();
        let start = |call: &str, agent: &str| {
            let used = json!({"type": "assistant", "timestamp": "2026-01-01T00:00:06Z", "message": {"content":
                [{"type": "tool_use", "id": call, "name": "Agent", "input": {"description": agent}}]}});
            let result = json!({"type": "user", "toolUseResult": {"agentId": agent}, "message": {"content":
                [{"type": "tool_result", "tool_use_id": call, "content": "ok"}]}});
            format!("{used}\n{result}")
        };
        let side = |text: &str| text.replacen('{', r#"{"isSidechain":true,"#, 1);
        let transcript = [USER.to_string(), start("1", "one"), start("2", "gone")].join("\n");
        fs::write(dir.0.join("projects/p/x.jsonl"), transcript).unwrap();
        let first = [side(USER), start("3", "nested"), side(REPLY)].join("\n");
        fs::write(agents.join("agent-one.jsonl"), first).unwrap();
        fs::write(agents.join("agent-nested.jsonl"), side(REPLY)).unwrap();

        let started = |items: Vec<Item>| -> Vec<Option<String>> {
            let agent = |item| if let Item::Tool { agent, .. } = item { Some(agent) } else { None };
            items.into_iter().filter_map(agent).collect()
        };
        let check = || {
            let readable = [Some("one".to_string()), None];
            assert_eq!(started(source.transcript("x").unwrap()), readable);
            let items = source.agent_transcript("x", "one").unwrap();
            assert_eq!(items.len(), 3);
            assert_eq!(started(items), [Some("nested".to_string())]);
            assert_eq!(source.agent_tool_calls("x", "one").unwrap()["3"].output.as_deref(), Some("ok"));
            assert_eq!(source.agent_transcript("x", "nested").unwrap().len(), 1);
            assert!(source.agent_transcript("x", "../../x").is_err());
        };
        check();
        source.update_archive(&mut Vec::new());
        fs::remove_dir_all(dir.0.join("projects")).unwrap();
        check();
    }

    #[test]
    fn finds_the_latest_summary() {
        let entry = |text: &str| {
            json!({"type": "user", "isCompactSummary": true, "message": {"content": text}}).to_string()
        };
        let full = "Continued from before.\n<system-reminder>\nx\n</system-reminder>\nSummary:\n1. Goal\n\n\
            If you need specific details from before compaction, read y";
        let data = [entry("old"), entry(full), USER.into()].join("\n");
        assert_eq!(latest_summary(data.as_bytes()).as_deref(), Some("1. Goal"));
        assert_eq!(latest_summary(entry("plain").as_bytes()).as_deref(), Some("plain"));
        assert_eq!(latest_summary(USER.as_bytes()), None);
    }

    #[test]
    fn shows_prompts_as_written() {
        let command = "<command-name>/model</command-name>\n<command-args>opus</command-args>";
        assert_eq!(shown_prompt(command).unwrap(), "/model opus");
        assert_eq!(shown_prompt("<system-reminder>x</system-reminder>"), None);
        let paste = "See:\n<pasted_content id=\"1\">\na <b>\n</pasted_content id=\"1\">";
        assert_eq!(shown_prompt(paste).unwrap(), "See:\n\na <b>");
    }

    /// One transcript line; `content` is JSON.
    fn line(kind: &str, id: &str, parent: &str, content: &str) -> String {
        let parent = if parent.is_empty() { "null".into() } else { format!("\"{parent}\"") };
        format!(
            r#"{{"type":"{kind}","uuid":"{id}","parentUuid":{parent},"message":{{"content":{content}}}}}"#
        )
    }

    #[test]
    fn knows_which_files_were_changed() {
        let edit = |id: &str, name: &str, file: &str| {
            let block = format!(
                r#"[{{"type":"tool_use","id":"{id}","name":"{name}","input":{{"file_path":"{file}"}}}}]"#
            );
            line("assistant", id, "", &block)
        };
        let result = |id: &str, error: bool| {
            let block =
                format!(r#"[{{"type":"tool_result","tool_use_id":"{id}","is_error":{error}}}]"#);
            line("user", &format!("r{id}"), "", &block)
        };
        let data = [
            edit("a", "Edit", "E:/x/a.c"),
            result("a", false),
            edit("b", "Write", "E:/x/failed.c"),
            result("b", true),
            edit("c", "Read", "E:/x/read.c"),
            result("c", false),
            edit("d", "Write", "E:/x/unfinished.c"),
        ]
        .join("\n");
        assert_eq!(changed_files(&parse_items(data.as_bytes())), [r"E:\x\a.c"]);
    }

    #[test]
    fn reads_tokens_of_each_request() {
        let entry = |model: &str| {
            format!(
                r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:00Z","message":{{"id":"m","model":"{model}","usage":{{"input_tokens":2,"cache_read_input_tokens":30,"cache_creation_input_tokens":4,"output_tokens":5}}}}}}"#
            )
        };
        let data = [entry("claude"), entry("<synthetic>"), REPLY.into()].join("\n");
        let requests = parse_requests(data.as_bytes());
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].id.as_deref(), Some("m"));
        let tokens = Tokens { input: 2, cache_read: 30, cache_write: 4, output: 5 };
        assert_eq!(requests[0].tokens, tokens);
    }

    #[test]
    fn lists_branches_latest_first() {
        let on = |branch: &str| USER.replacen('{', &format!(r#"{{"gitBranch":"{branch}","#), 1);
        let lines = ["main", "dev", "main", "HEAD", ""].map(on);
        let s = parse(&lines.each_ref().map(String::as_str)).unwrap();
        assert_eq!(s.branches, ["main", "dev"]);
    }

    #[test]
    fn hides_rewound_prompts_but_keeps_parallel_tool_results() {
        let tool = |id: &str| format!(r#"[{{"type":"tool_use","id":"{id}","name":"Read","input":{{"file_path":"{id}.c"}}}}]"#);
        let result = r#"[{"type":"tool_result","tool_use_id":"t1","content":"done"}]"#;
        let data = [
            line("user", "old", "", r#""Old prompt""#),
            line("assistant", "old2", "old", r#"[{"type":"text","text":"Old reply"}]"#),
            line("user", "a", "", r#""New prompt""#),
            line("assistant", "b", "a", &tool("t1")),
            line("assistant", "c", "b", &tool("t2")),
            line("user", "off", "b", result),
            line("assistant", "off2", "off", &tool("t3")),
            line("assistant", "d", "c", r#"[{"type":"text","text":"Done"}]"#),
        ]
        .join("\n");

        let read = |id: &str| Item::Tool {
            id: Some(id.into()),
            name: "Read".into(),
            summary: format!("{id}.c"),
            files: Vec::new(),
            agent: None,
        };
        assert_eq!(
            parse_items(data.as_bytes()),
            [
                Item::User { text: "New prompt".into(), time: None },
                read("t1"),
                read("t2"),
                read("t3"),
                Item::Assistant { text: "Done".into(), time: None },
            ]
        );
        let details = &parse_tool_calls(data.as_bytes())["t1"];
        assert_eq!(details.input[0].value, "t1.c");
        assert_eq!(details.output.as_deref(), Some("done"));
        assert!(!parse_tool_calls(data.as_bytes()).contains_key("none"));
    }
}
