//! Codex: `sessions/<yyyy>/<mm>/<dd>/rollout-*.jsonl` holds transcripts, which
//! Codex later compresses to `.jsonl.zst`. Titles live in `session_index.jsonl`.

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

use serde::Deserialize;
use serde_json::{Value, value::RawValue};

use super::{SERVER_NAME, SessionSource, newest_file, read_dir, read_file};
use crate::{
    MCP_ARG,
    diff::{self, FileDiff},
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
};

const INFO: SourceInfo = SourceInfo { id: "codex", label: "Codex" };

pub struct CodexSource {
    root: PathBuf,
    cache: FileCache<Option<Rollout>>,
}

impl Default for CodexSource {
    fn default() -> Self {
        Self { root: data_dir("CODEX_HOME", ".codex"), cache: FileCache::default() }
    }
}

impl CodexSource {
    fn files(&self, warnings: &mut Vec<String>) -> Vec<PathBuf> {
        let mut files = Vec::new();
        for dir in ["sessions", "archived_sessions"] {
            find_rollouts(&self.root.join(dir), &mut files, warnings);
        }
        files
    }

    /// File names end with the session ID.
    fn read(&self, id: &str) -> io::Result<Vec<u8>> {
        let files = self.files(&mut Vec::new()).into_iter();
        read_data(&newest_file(files.filter(|f| {
            let name = f.file_name().unwrap_or_default().to_string_lossy();
            name.trim_end_matches(".zst").trim_end_matches(".jsonl").ends_with(id)
        }))?)
    }
}

impl SessionSource for CodexSource {
    fn info(&self) -> SourceInfo {
        INFO
    }

    fn load(&self, warnings: &mut Vec<String>) -> Vec<Session> {
        let rollouts = self.cache.load(self.files(warnings), warnings, read_rollout);
        let mut titles =
            parse_titles(&read_file(&self.root.join("session_index.jsonl"), warnings));

        rollouts
            .into_iter()
            .flatten()
            .filter_map(|r| {
                let title = titles.remove(&r.id);
                r.into_session(title)
            })
            .collect()
    }

    fn transcript(&self, id: &str) -> io::Result<Vec<Item>> {
        Ok(parse_items(&self.read(id)?))
    }

    fn tool_calls(&self, id: &str) -> io::Result<ToolCalls> {
        Ok(parse_tool_calls(&self.read(id)?))
    }

    fn requests(&self, id: &str) -> io::Result<Vec<Request>> {
        Ok(parse_requests(&self.read(id)?))
    }

    fn resume_command(&self, id: &str) -> ToolCommand {
        ToolCommand { program: "codex", args: vec!["resume".into(), id.into()] }
    }

    /// Codex may read any folder.
    fn start_command(&self, prompt: &str, _folder: &Path) -> ToolCommand {
        ToolCommand { program: "codex", args: vec![prompt.into()] }
    }

    fn connect_command(&self, app: &str, connect: bool) -> ToolCommand {
        let mut args: Vec<String> = vec!["mcp".into()];
        if connect {
            args.extend(["add".into(), SERVER_NAME.into()]);
            // Codex doesn't pass its own variables on.
            for name in ["AGENTDIG_HOME", "CLAUDE_CONFIG_DIR", "CODEX_HOME"] {
                if let Ok(value) = std::env::var(name) {
                    args.extend(["--env".into(), format!("{name}={value}")]);
                }
            }
            args.extend(["--".into(), app.into(), MCP_ARG.into()]);
        } else {
            args.extend(["remove".into(), SERVER_NAME.into()]);
        }
        ToolCommand { program: "codex", args }
    }

    fn is_connected(&self) -> bool {
        let settings = fs::read_to_string(self.root.join("config.toml")).unwrap_or_default();
        let table = format!("[mcp_servers.{SERVER_NAME}]");
        settings.lines().any(|line| line.trim() == table)
    }
}

fn find_rollouts(dir: &Path, files: &mut Vec<PathBuf>, warnings: &mut Vec<String>) {
    for entry in read_dir(dir, warnings) {
        if entry.is_dir() {
            find_rollouts(&entry, files, warnings);
        } else if let Some(name) = entry.file_name().and_then(|n| n.to_str())
            && name.starts_with("rollout-")
            && (name.ends_with(".jsonl") || name.ends_with(".jsonl.zst"))
        {
            files.push(entry);
        }
    }
}

fn read_rollout(file: &Path) -> io::Result<Option<Rollout>> {
    Ok(parse_rollout(&read_data(file)?))
}

/// What a rollout file says about its session; the title is stored elsewhere.
#[derive(Clone)]
struct Rollout {
    id: String,
    path: Option<String>,
    branch: Option<String>,
    started: i64,
    last_activity: i64,
    prompt: Option<String>,
    has_reply: bool,
}

impl Rollout {
    /// `None` if nothing was ever said in the session.
    fn into_session(self, title: Option<String>) -> Option<Session> {
        let title = title.or(self.prompt);
        if title.is_none() && !self.has_reply {
            return None;
        }
        Some(Session {
            id: self.id,
            source: INFO.id,
            title: title.unwrap_or_else(|| UNTITLED.into()),
            started: self.started,
            last_activity: self.last_activity,
            path: self.path,
            branches: self.branch.into_iter().collect(),
            has_transcript: true,
            archived: false,
        })
    }
}

#[derive(Deserialize)]
struct Entry<'a> {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Option<String>,
    #[serde(borrow)]
    payload: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Meta {
    id: String,
    cwd: Option<String>,
    source: Option<Value>,
    git: Option<Git>,
}

#[derive(Deserialize)]
struct Git {
    branch: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    role: Option<String>,
    content: Option<Content>,
}

/// `None` for subagent rollouts and files without session metadata.
fn parse_rollout(data: &[u8]) -> Option<Rollout> {
    let mut rollout: Option<Rollout> = None;
    for line in data.split(|b| *b == b'\n') {
        // Skips blank lines and a last line that is still being written.
        let Ok(entry) = serde_json::from_slice::<Entry>(line) else { continue };
        let Some(payload) = entry.payload else { continue };
        let time = entry.timestamp.as_deref().and_then(parse_time);

        match (&mut rollout, entry.kind.as_str()) {
            // Forked sessions repeat their parent's metadata later; the first is theirs.
            (None, "session_meta") => {
                let meta: Meta = serde_json::from_str(payload.get()).ok()?;
                if meta.source.is_some_and(|s| s.get("subagent").is_some()) {
                    return None;
                }
                rollout = Some(Rollout {
                    id: meta.id,
                    path: meta.cwd.map(|p| clean_path(&p)),
                    branch: meta.git.and_then(|g| g.branch),
                    started: time?,
                    last_activity: time?,
                    prompt: None,
                    has_reply: false,
                });
            }
            (Some(r), "response_item") => {
                r.last_activity = time.unwrap_or(r.last_activity);
                if r.has_reply && r.prompt.is_some() {
                    continue;
                }
                let Ok(item) = serde_json::from_str::<Message>(payload.get()) else { continue };
                match item.role.as_deref() {
                    Some("assistant") => r.has_reply = true,
                    Some("user") if r.prompt.is_none() => {
                        r.prompt = item.content.and_then(|c| {
                            c.into_texts().iter().find_map(|t| prompt_title(t))
                        });
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    rollout
}

/// Whether the tool inserted this text by itself.
fn is_injected(text: &str) -> bool {
    const INJECTED: [&str; 6] = [
        "<environment_context",
        "<user_instructions",
        "<recommended_plugins",
        INTERRUPTION,
        VOICE,
        "# AGENTS.md instructions",
    ];
    let text = text.trim_start();
    INJECTED.iter().any(|prefix| text.starts_with(prefix))
}

const INTERRUPTION: &str = "<turn_aborted";
/// Wraps what was said in a voice chat.
const VOICE: &str = "<realtime_delegation";

fn prompt_title(text: &str) -> Option<String> {
    if is_injected(text) { None } else { clean_title(text) }
}

fn parse_items(data: &[u8]) -> Vec<Item> {
    let entries: Vec<Value> = json_lines(data).collect();
    let patched = successful_patches(&entries);
    let mut folder = String::new();

    let mut items = Vec::new();
    for entry in &entries {
        let payload = &entry["payload"];
        if (entry["type"] == "turn_context" || folder.is_empty())
            && let Some(cwd) = payload["cwd"].as_str()
        {
            folder = clean_path(cwd);
        }
        let time = entry["timestamp"].as_str().and_then(parse_time);
        if entry["type"] == "compacted" {
            items.push(Item::notice(COMPACTED));
        }
        if entry["type"] != "response_item" {
            continue;
        }
        match (payload["type"].as_str(), payload["role"].as_str()) {
            (Some("message"), Some("user")) => {
                let texts = block_texts(&payload["content"]);
                if texts.iter().any(|t| t.starts_with(INTERRUPTION)) {
                    items.push(Item::notice(INTERRUPTED));
                }
                let text = texts.iter().filter_map(|t| shown_prompt(t)).collect::<Vec<_>>();
                if !text.is_empty() {
                    items.push(Item::User { text: text.join("\n\n"), time });
                }
            }
            (Some("message"), Some("assistant")) => {
                let text = block_texts(&payload["content"]).join("\n\n");
                if !text.trim().is_empty() {
                    items.push(Item::Assistant { text: text.trim().into(), time });
                }
            }
            (Some("function_call" | "custom_tool_call"), _) => items.push(Item::Tool {
                id: payload["call_id"].as_str().map(Into::into),
                name: payload["name"].as_str().unwrap_or("tool").into(),
                summary: summarize_call(payload),
                files: match payload["call_id"].as_str() {
                    Some(id) if patched.contains(id) => patched_files(payload, &folder),
                    _ => Vec::new(),
                },
                agent: None,
            }),
            (Some("web_search_call"), _) => items.push(Item::Tool {
                id: None,
                name: "web_search".into(),
                summary: summarize_input(&payload["action"]),
                files: Vec::new(),
                agent: None,
            }),
            _ => {}
        }
    }
    items
}

/// IDs of calls whose output says that a patch was applied.
fn successful_patches(entries: &[Value]) -> HashSet<&str> {
    entries
        .iter()
        .map(|e| &e["payload"])
        .filter(|p| {
            matches!(p["type"].as_str(), Some("function_call_output" | "custom_tool_call_output"))
        })
        .filter(|p| patch_applied(&call_output(p)) == Some(true))
        .filter_map(|p| p["call_id"].as_str())
        .collect()
}

/// Whether a call's output says that its patch was applied, if it was one.
/// Scripts only say that they completed; they fail if their patch does, but
/// also for other reasons.
fn patch_applied(output: &str) -> Option<bool> {
    if output.contains("Success. Updated the following files")
        || output.starts_with("Script completed")
    {
        Some(true)
    } else if output.starts_with("Script ") || output.contains("aborted by user") {
        None
    } else {
        Some(false)
    }
}

/// Files named in the patches that a call applied.
fn patched_files(call: &Value, folder: &str) -> Vec<String> {
    patches(call, folder).into_iter().flat_map(|f| [Some(f.path), f.moved_to]).flatten().collect()
}

/// The patches in a call, with full paths.
fn patches(call: &Value, folder: &str) -> Vec<FileDiff> {
    let input = call_input(call);
    let folder = match input["workdir"].as_str() {
        Some(workdir) => absolute_path(folder, workdir),
        None => folder.into(),
    };
    let text = match &input {
        Value::String(text) => text.clone(),
        // A shell command: a string or a list of arguments.
        other => as_text(&other["command"]),
    };
    let mut files: Vec<_> =
        diff::patches_in(&text).iter().flat_map(|patch| diff::parse_patch(patch)).collect();
    for file in &mut files {
        file.path = absolute_path(&folder, &file.path);
        file.moved_to = file.moved_to.take().map(|path| absolute_path(&folder, &path));
    }
    files
}

fn as_text(command: &Value) -> String {
    match command {
        Value::String(text) => text.clone(),
        Value::Array(parts) => {
            parts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n")
        }
        _ => String::new(),
    }
}

/// A prompt as the user would recognize it; `None` if they didn't write it.
fn shown_prompt(text: &str) -> Option<String> {
    let text = text.trim();
    let text = if text.starts_with(VOICE) {
        text.split_once("<input>")?.1.split_once("</input>")?.0.trim()
    } else if is_injected(text) {
        return None;
    } else {
        text
    };
    (!text.is_empty()).then(|| text.into())
}

/// Function calls hold JSON in a string; custom tools take plain text.
fn call_input(payload: &Value) -> Value {
    match payload["arguments"].as_str() {
        Some(json) => serde_json::from_str(json).unwrap_or_else(|_| json.into()),
        None => payload["input"].clone(),
    }
}

fn summarize_call(payload: &Value) -> String {
    let input = call_input(payload);
    if payload["name"] == "apply_patch"
        && let Some(patch) = input.as_str()
    {
        let files: Vec<_> = patch
            .lines()
            .filter_map(|l| l.strip_prefix("*** ")?.split_once(" File: "))
            .map(|(_, file)| file)
            .collect();
        if !files.is_empty() {
            return files.join(", ");
        }
    }
    summarize_input(&input)
}

fn parse_tool_calls(data: &[u8]) -> ToolCalls {
    let mut calls = ToolCalls::new();
    let mut folder = String::new();
    for entry in json_lines(data) {
        let payload = &entry["payload"];
        if entry["type"] != "response_item" {
            if let Some(cwd) = payload["cwd"].as_str() {
                folder = clean_path(cwd);
            }
            continue;
        }
        let Some(id) = payload["call_id"].as_str() else { continue };
        match payload["type"].as_str() {
            Some("function_call" | "custom_tool_call") => {
                let input = input_fields(&call_input(payload));
                let diffs = patches(payload, &folder);
                let time = entry["timestamp"].as_str().and_then(parse_time);
                calls.insert(id.into(), ToolDetails { time, input, diffs, ..Default::default() });
            }
            Some("function_call_output" | "custom_tool_call_output") => {
                let call = calls.entry(id.into()).or_default();
                let output = call_output(payload);
                call.applied = patch_applied(&output);
                call.output = Some(output);
            }
            _ => {}
        }
    }
    calls
}

fn call_output(payload: &Value) -> String {
    // Some tools wrap their text in JSON along with an exit code.
    if let Some(text) = payload["output"].as_str()
        && let Ok(wrapped) = serde_json::from_str::<Value>(text)
        && let Some(output) = wrapped["output"].as_str()
    {
        return output.into();
    }
    block_texts(&payload["output"]).join("\n")
}

fn parse_requests(data: &[u8]) -> Vec<Request> {
    let mut requests = Vec::new();
    let mut model = String::from("unknown");
    let mut total = Value::Null;
    for entry in json_lines(data) {
        let payload = &entry["payload"];
        if entry["type"] == "turn_context"
            && let Some(name) = payload["model"].as_str()
        {
            model = name.into();
        }
        let info = &payload["info"];
        // The running total starts over when a session is resumed, so it only
        // serves to skip reports that repeat the previous one.
        if payload["type"] != "token_count" || !info.is_object() || info["total_token_usage"] == total
        {
            continue;
        }
        total = info["total_token_usage"].clone();
        let Some(time) = entry["timestamp"].as_str().and_then(parse_time) else { continue };
        let count = |name: &str| info["last_token_usage"][name].as_u64().unwrap_or(0);
        let (cache_read, cache_write) =
            (count("cached_input_tokens"), count("cache_write_input_tokens"));
        requests.push(Request {
            id: None,
            time,
            model: model.clone(),
            tokens: Tokens {
                // Codex includes the cached part in its input.
                input: count("input_tokens").saturating_sub(cache_read + cache_write),
                cache_read,
                cache_write,
                output: count("output_tokens"),
            },
        });
    }
    requests
}

#[derive(Deserialize)]
struct IndexEntry {
    id: String,
    thread_name: String,
}

/// Renames are appended, so the last entry for a session wins.
fn parse_titles(data: &[u8]) -> HashMap<String, String> {
    data.split(|b| *b == b'\n')
        .filter_map(|line| serde_json::from_slice::<IndexEntry>(line).ok())
        .filter_map(|e| Some((e.id, clean_title(&e.thread_name)?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::changed_files;

    const META: &str = r#"{"timestamp":"2026-01-01T00:00:00Z","type":"session_meta","payload":{"id":"x","cwd":"\\\\?\\E:\\a","source":"cli"}}"#;
    const CONTEXT: &str = r#"{"timestamp":"2026-01-01T00:00:01Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>"}]}}"#;
    const PROMPT: &str = r#"{"timestamp":"2026-01-01T00:00:02Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Explain this"}]}}"#;

    fn parse(lines: &[&str]) -> Option<Rollout> {
        parse_rollout(lines.join("\n").as_bytes())
    }

    #[test]
    fn reads_prompt_path_and_time() {
        let s = parse(&[META, CONTEXT, PROMPT]).unwrap().into_session(None).unwrap();
        assert_eq!(s.title, "Explain this");
        assert_eq!(s.path.as_deref(), Some(r"E:\a"));
        assert_eq!(Some(s.started), parse_time("2026-01-01T00:00:00Z"));
        assert_eq!(Some(s.last_activity), parse_time("2026-01-01T00:00:02Z"));
    }

    #[test]
    fn skips_empty_and_subagent_sessions() {
        assert!(parse(&[META, CONTEXT]).unwrap().into_session(None).is_none());
        let subagent = META.replace(r#""cli""#, r#"{"subagent":"review"}"#);
        assert!(parse(&[&subagent, PROMPT]).is_none());
    }

    #[test]
    fn reads_conversation_and_tool_calls() {
        let call = r#"{"type":"response_item","payload":{"type":"function_call","name":"shell","call_id":"c1","arguments":"{\"command\":[\"bash\",\"ls\"]}"}}"#;
        let output = r#"{"type":"response_item","payload":{"type":"function_call_output","call_id":"c1","output":"{\"output\":\"a.c\",\"metadata\":{\"exit_code\":0}}"}}"#;
        let patch = r#"{"type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","call_id":"c2","input":"*** Begin Patch\n*** Update File: x.c\n@@\n*** End Patch"}}"#;
        let reply = r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Done"}]}}"#;
        let data = [META, CONTEXT, PROMPT, call, output, patch, reply].join("\n");

        let tool = |id: &str, name: &str, summary: &str| Item::Tool {
            id: Some(id.into()),
            name: name.into(),
            summary: summary.into(),
            files: Vec::new(),
            agent: None,
        };
        assert_eq!(
            parse_items(data.as_bytes()),
            [
                Item::User {
                    text: "Explain this".into(),
                    time: parse_time("2026-01-01T00:00:02Z")
                },
                tool("c1", "shell", "bash ls"),
                tool("c2", "apply_patch", "x.c"),
                Item::Assistant { text: "Done".into(), time: None },
            ]
        );
        let details = &parse_tool_calls(data.as_bytes())["c1"];
        assert_eq!(details.output.as_deref(), Some("a.c"));
        assert!(parse_tool_calls(data.as_bytes())["c2"].output.is_none());
    }

    #[test]
    fn knows_which_files_patches_changed() {
        let patch = |file: &str| {
            format!("*** Begin Patch\n*** Update File: {file}\n@@\n+*** Add File: no\n*** End Patch\n")
        };
        let call = |kind: &str, id: &str, key: &str, input: &str| {
            serde_json::json!({"type": "response_item", "payload":
                {"type": kind, "name": "t", "call_id": id, key: input}})
        };
        let done = |id: &str, output: &str| call("custom_tool_call_output", id, "output", output);
        let success = "Success. Updated the following files:\nM x";
        let shell = serde_json::json!({"command": ["apply_patch", patch("b.c")], "workdir": "sub"});
        let script = format!("const p = {};\nawait tools.apply_patch(p);", Value::from(patch(r"D:\d.c")));
        let lines = [
            serde_json::from_str(META).unwrap(),
            call("custom_tool_call", "1", "input", &patch("src/a.c")),
            done("1", success),
            call("function_call", "2", "arguments", &shell.to_string()),
            done("2", &serde_json::json!({"output": success}).to_string()),
            call("custom_tool_call", "3", "input", &patch("failed.c")),
            done("3", "apply_patch verification failed: no such lines"),
            call("custom_tool_call", "4", "input", &script),
            done("4", "Script completed\nOutput:\n"),
            serde_json::json!({"type": "turn_context", "payload": {"cwd": r"E:\moved"}}),
            call("custom_tool_call", "5", "input", &patch("e.c")),
            done("5", success),
        ];
        let data = lines.map(|l| l.to_string()).join("\n");
        assert_eq!(
            changed_files(&parse_items(data.as_bytes())),
            [r"E:\a\src\a.c", r"E:\a\sub\b.c", r"D:\d.c", r"E:\moved\e.c"]
        );
        let calls = parse_tool_calls(data.as_bytes());
        assert_eq!(calls["2"].diffs[0].path, r"E:\a\sub\b.c");
        assert_eq!(calls["5"].diffs[0].path, r"E:\moved\e.c");
        assert_eq!((calls["3"].applied, calls["4"].applied), (Some(false), Some(true)));
        assert_eq!(patch_applied("Script failed"), None);
    }

    #[test]
    fn adds_up_requests_across_resumes() {
        let report = |total: u32, input: u32| {
            serde_json::json!({"timestamp": "2026-01-01T00:00:00Z", "type": "event_msg", "payload":
                {"type": "token_count", "info": {"total_token_usage": {"total_tokens": total},
                "last_token_usage": {"input_tokens": input, "cached_input_tokens": 4, "output_tokens": 1}}}})
        };
        let model = serde_json::json!({"type": "turn_context", "payload": {"model": "gpt"}});
        let empty = serde_json::json!({"type": "event_msg", "payload": {"type": "token_count", "info": null}});
        let lines = [model, empty, report(11, 10), report(11, 10), report(32, 20), report(9, 8)];
        let requests = parse_requests(lines.map(|l| l.to_string()).join("\n").as_bytes());
        assert_eq!(requests.iter().map(|r| r.tokens.input).collect::<Vec<_>>(), [6, 16, 4]);
        assert!(requests.iter().all(|r| r.model == "gpt" && r.tokens.cache_read == 4));
    }

    #[test]
    fn unwraps_voice_input() {
        let text = "<realtime_delegation>\n <input>hello</input>\n</realtime_delegation>";
        assert_eq!(shown_prompt(text).as_deref(), Some("hello"));
    }

    #[test]
    fn last_title_wins() {
        let titles = parse_titles(
            br#"{"id":"x","thread_name":"Old","updated_at":""}
{"id":"x","thread_name":"New","updated_at":""}"#,
        );
        assert_eq!(titles["x"], "New");
    }
}
