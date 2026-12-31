//! Saves conversations as Markdown or HTML files that can be read without AgentDig.

use std::{
    borrow::Cow,
    collections::HashMap,
    fmt::Write as _,
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use chrono::{DateTime, Local};
use pulldown_cmark::{Event, Options as Extensions, Parser, Tag, TagEnd};
use rayon::prelude::*;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::{
    labels::Labels,
    session::Session,
    transcript::{Item, ToolCalls, ToolDetails, changed_files},
};

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    Markdown,
    Html,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Markdown => "md",
            Format::Html => "html",
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub format: Format,
    /// Include what tools were given and returned, not just their names.
    pub tool_details: bool,
    /// Leave out likely passwords and keys.
    pub hide_secrets: bool,
}

#[derive(Debug, Serialize)]
pub struct Exported {
    /// The new file, or the new folder when exporting everything.
    pub path: PathBuf,
    pub sessions: usize,
    /// In how many places a likely password or key was left out.
    pub hidden: usize,
    pub problems: Vec<String>,
}

/// Everything known about a session.
pub struct Document {
    pub session: Session,
    pub source_label: &'static str,
    pub labels: Labels,
    pub items: Vec<Item>,
    /// Empty unless details were asked for.
    pub tools: ToolCalls,
}

impl Document {
    pub fn render(&self, format: Format) -> String {
        match format {
            Format::Markdown => self.markdown(),
            Format::Html => self.html(),
        }
    }

    /// Facts shown at the top.
    fn facts(&self) -> Vec<(&'static str, String)> {
        let Session { title, started, last_activity, path, id, has_transcript, .. } = &self.session;
        let mut facts = Vec::new();
        if self.labels.title.is_some() {
            facts.push(("Original title", title.clone()));
        }
        facts.push(("Tool", self.source_label.into()));
        facts.push(("Folder", path.clone().unwrap_or_else(|| "Unknown".into())));
        if !self.session.branches.is_empty() {
            facts.push(("Branch", self.session.branches.join(", ")));
        }
        facts.push(("Started", format_time(*started)));
        facts.push(("Last active", format_time(*last_activity)));
        facts.push(("Session ID", id.clone()));
        if !self.labels.tags.is_empty() {
            facts.push(("Tags", self.labels.tags.join(", ")));
        }
        if !self.labels.note.is_empty() {
            facts.push(("Note", self.labels.note.clone()));
        }
        let files = changed_files(&self.items);
        if !files.is_empty() {
            facts.push(("Files changed", files.join("\n")));
        }
        if !has_transcript {
            let text = "Only the prompts remain; the full conversation is no longer on disk.";
            facts.push(("Incomplete", text.into()));
        }
        facts
    }

    fn details(&self, id: &Option<String>) -> Option<&ToolDetails> {
        self.tools.get(id.as_ref()?)
    }

    fn markdown(&self) -> String {
        let title = shown_title(&self.session, &self.labels);
        let mut out = format!("# {}\n\n", escape_markdown(title));
        for (name, value) in self.facts() {
            let value = value.lines().map(escape_markdown).collect::<Vec<_>>().join("  \n  ");
            let _ = writeln!(out, "- **{name}:** {value}");
        }
        for item in &self.items {
            out.push('\n');
            let _ = match item {
                Item::User { text, time } => {
                    writeln!(out, "## You{}\n\n{}", heading_time(*time), clean(text))
                }
                Item::Assistant { text, time } => {
                    let time = heading_time(*time);
                    writeln!(out, "## {}{time}\n\n{}", self.source_label, clean(text))
                }
                Item::Notice { text } => writeln!(out, "*{}*", escape_markdown(text)),
                Item::Tool { id, name, summary, .. } => {
                    let (name, summary) = (escape_html(name), escape_html(summary));
                    match self.details(id) {
                        None => writeln!(out, "**{name}** <code>{summary}</code>"),
                        Some(details) => {
                            let _ = writeln!(
                                out,
                                "<details><summary>{name} <code>{summary}</code></summary>\n"
                            );
                            for (name, value) in sections(details) {
                                let value = clean(value);
                                let fence = fence(&value);
                                let name = escape_markdown(name);
                                let _ = writeln!(out, "**{name}**\n\n{fence}\n{value}\n{fence}\n");
                            }
                            writeln!(out, "</details>")
                        }
                    }
                }
            };
        }
        out
    }

    fn html(&self) -> String {
        let title = escape_html(shown_title(&self.session, &self.labels));
        let mut out = format!("<h1>{title}</h1>\n<dl>\n");
        for (name, value) in self.facts() {
            let _ = writeln!(out, "<dt>{name}</dt><dd>{}</dd>", escape_html(&value));
        }
        out += "</dl>\n";
        for item in &self.items {
            let _ = match item {
                Item::User { text, time } => writeln!(
                    out,
                    "<article class=\"user\"><h2>You{}</h2><div class=\"text\">{}</div></article>",
                    heading_time(*time),
                    escape_html(text)
                ),
                Item::Assistant { text, time } => writeln!(
                    out,
                    "<article><h2>{}{}</h2>{}</article>",
                    self.source_label,
                    heading_time(*time),
                    markdown_to_html(&clean(text))
                ),
                Item::Notice { text } => {
                    writeln!(out, "<p class=\"notice\">{}</p>", escape_html(text))
                }
                Item::Tool { id, name, summary, .. } => {
                    let line =
                        format!("{} <code>{}</code>", escape_html(name), escape_html(summary));
                    match self.details(id) {
                        None => writeln!(out, "<p class=\"tool\">{line}</p>"),
                        Some(details) => {
                            let _ = write!(out, "<details><summary>{line}</summary>");
                            for (name, value) in sections(details) {
                                let _ = write!(
                                    out,
                                    "<h3>{}</h3><pre>{}</pre>",
                                    escape_html(name),
                                    escape_html(value)
                                );
                            }
                            writeln!(out, "</details>")
                        }
                    }
                }
            };
        }
        page(&title, &out)
    }
}

fn sections(details: &ToolDetails) -> impl Iterator<Item = (&str, &str)> {
    let result = details.output.as_deref().unwrap_or("(No result was recorded.)");
    let input = details.input.iter().map(|f| (f.name.as_str(), f.value.as_str()));
    input.chain([("Result", result)])
}

/// Exports every session to a new folder inside `parent`: a folder per project
/// and an index. A session that can't be exported doesn't stop the others.
pub fn export_all(
    parent: &Path,
    format: Format,
    sessions: Vec<Session>,
    read: impl Fn(Session) -> io::Result<(Document, usize)> + Sync,
    progress: impl Fn(usize) + Sync,
) -> io::Result<Exported> {
    let folder = new_folder(parent)?;
    let projects = project_folders(&sessions);
    let done = AtomicUsize::new(0);
    let hidden = AtomicUsize::new(0);
    let problems = Mutex::new(Vec::new());

    let rows: Vec<Row> = sessions
        .into_par_iter()
        .zip(projects)
        .filter_map(|(session, project)| {
            let title = session.title.clone();
            let result = read(session).and_then(|(document, count)| {
                hidden.fetch_add(count, Ordering::Relaxed);
                let name = file_name(&document.session, &document.labels, format);
                fs::create_dir_all(folder.join(&project))?;
                write_new(&folder.join(&project).join(&name), &document.render(format))?;
                Ok(Row::new(document, format!("{project}/{name}")))
            });
            progress(done.fetch_add(1, Ordering::Relaxed) + 1);
            result
                .map_err(|e| {
                    let mut problems = problems.lock().unwrap_or_else(|e| e.into_inner());
                    problems.push(format!("{title}: {e}"));
                })
                .ok()
        })
        .collect();

    let index = match format {
        Format::Markdown => markdown_index(&rows),
        Format::Html => html_index(&rows),
    };
    // Written last, so an export that was cut short has none.
    write_new(&folder.join(format!("index.{}", format.extension())), &index)?;
    Ok(Exported {
        path: folder,
        sessions: rows.len(),
        hidden: hidden.into_inner(),
        problems: problems.into_inner().unwrap_or_else(|e| e.into_inner()),
    })
}

fn new_folder(parent: &Path) -> io::Result<PathBuf> {
    let name = format!("AgentDig export {}", Local::now().format("%Y-%m-%d %H%M"));
    let mut number = 1;
    loop {
        let suffix = if number > 1 { format!(" ({number})") } else { String::new() };
        let folder = parent.join(format!("{name}{suffix}"));
        match fs::create_dir(&folder) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => number += 1,
            result => return result.map(|()| folder),
        }
    }
}

fn write_new(file: &Path, text: &str) -> io::Result<()> {
    fs::File::create_new(file)?.write_all(text.as_bytes())
}

/// A line of the index.
struct Row {
    link: String,
    title: String,
    last_active: String,
    source_label: &'static str,
    path: String,
    tags: String,
}

impl Row {
    fn new(document: Document, file: String) -> Self {
        Self {
            link: encode_link(&file),
            title: shown_title(&document.session, &document.labels).into(),
            last_active: format_time(document.session.last_activity),
            source_label: document.source_label,
            path: document.session.path.unwrap_or_default(),
            tags: document.labels.tags.join(", "),
        }
    }
}

fn markdown_index(rows: &[Row]) -> String {
    let mut out = format!("# AgentDig export\n\n{} sessions, newest first.\n\n", rows.len());
    out += "| Last active | Session | Tool | Folder | Tags |\n|---|---|---|---|---|\n";
    for r in rows {
        let _ = writeln!(
            out,
            "| {} | [{}]({}) | {} | {} | {} |",
            r.last_active,
            escape_markdown(&r.title),
            r.link,
            r.source_label,
            escape_markdown(&r.path),
            escape_markdown(&r.tags)
        );
    }
    out
}

fn html_index(rows: &[Row]) -> String {
    let mut out = format!(
        "<h1>AgentDig export</h1>\n<p>{} sessions, newest first.</p>\n<table class=\"index\">\n<tr>\
         <th>Last active</th><th>Session</th><th>Tool</th><th>Folder</th><th>Tags</th></tr>\n",
        rows.len()
    );
    for r in rows {
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td><a href=\"{}\">{}</a></td><td>{}</td><td>{}</td><td>{}</td></tr>",
            r.last_active,
            r.link,
            escape_html(&r.title),
            r.source_label,
            escape_html(&r.path),
            escape_html(&r.tags)
        );
    }
    page("AgentDig export", &(out + "</table>\n"))
}

fn page(title: &str, body: &str) -> String {
    // The policy keeps anything in a conversation from running or loading.
    format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" \
         content=\"default-src 'none'; style-src 'unsafe-inline'\">\n\
         <meta name=\"viewport\" content=\"width=device-width\">\n\
         <title>{title}</title>\n<style>\n{}</style>\n</head>\n<body>\n{body}</body>\n</html>\n",
        include_str!("export.css")
    )
}

pub fn shown_title<'a>(session: &'a Session, labels: &'a Labels) -> &'a str {
    labels.title.as_deref().unwrap_or(&session.title)
}

fn local(ms: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp_millis(ms).map(Into::into)
}

pub fn format_time(ms: i64) -> String {
    local(ms).map(|t| t.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}

fn heading_time(ms: Option<i64>) -> String {
    ms.map(|ms| format!(" · {}", format_time(ms))).unwrap_or_default()
}

/// `2026-12-22 Title (end of ID).md`, unique through the ID.
pub fn file_name(session: &Session, labels: &Labels, format: Format) -> String {
    const MAX_TITLE: usize = 60;
    let date = local(session.last_activity).map(|t| t.format("%Y-%m-%d ").to_string());
    let title: String = shown_title(session, labels).chars().take(MAX_TITLE).collect();
    // The start of a Codex ID is a time, which other sessions may share.
    let skip = session.id.chars().count().saturating_sub(8);
    let id: String = session.id.chars().skip(skip).collect();
    let name = format!("{}{} ({id})", date.unwrap_or_default(), safe_name(&title));
    format!("{}.{}", safe_name(&name), format.extension())
}

/// A folder name for each session's project, the same for paths that differ
/// only in capitals.
fn project_folders(sessions: &[Session]) -> Vec<String> {
    const MAX_NAME: usize = 80;
    let mut names: HashMap<String, String> = HashMap::new();
    sessions
        .iter()
        .map(|s| {
            let path = s.path.as_deref().unwrap_or("Unknown folder");
            let parts: Vec<_> = path.split(['\\', '/', ':']).filter(|p| !p.is_empty()).collect();
            let name = parts.join("-");
            // The end of a path says most.
            let skip = name.chars().count().saturating_sub(MAX_NAME);
            let name = safe_name(&name.chars().skip(skip).collect::<String>());
            names.entry(name.to_lowercase()).or_insert(name).clone()
        })
        .collect()
}

/// Replaces what Windows doesn't allow in file names.
fn safe_name(text: &str) -> String {
    let name: String = text
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '-' } else { c })
        .collect();
    let name = name.trim().trim_end_matches(['.', ' ']);
    if name.is_empty() { "Untitled".into() } else { name.into() }
}

fn encode_link(path: &str) -> String {
    let mut out = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_./".contains(&byte) {
            out.push(byte.into());
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// Removes terminal colours and other control characters.
fn clean(text: &str) -> Cow<'_, str> {
    static ESCAPES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").expect("valid"));
    if !text.contains(|c: char| c.is_control() && c != '\n' && c != '\t') {
        return text.into();
    }
    let text = ESCAPES.replace_all(text, "").replace("\r\n", "\n").replace('\r', "\n");
    text.replace(|c: char| c.is_control() && c != '\n' && c != '\t', "").into()
}

fn escape_html(text: &str) -> String {
    clean(text)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// For a single line of plain text.
fn escape_markdown(text: &str) -> String {
    let mut out = String::new();
    for c in clean(text).chars() {
        if r"\`*_[]<>|#&~".contains(c) {
            out.push('\\');
        }
        out.push(if c == '\n' { ' ' } else { c });
    }
    out
}

/// A code fence longer than any in the text.
fn fence(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}

/// HTML in the Markdown is shown as text, images become their description, and
/// only web and mail links stay links.
fn markdown_to_html(text: &str) -> String {
    let extensions =
        Extensions::ENABLE_TABLES | Extensions::ENABLE_STRIKETHROUGH | Extensions::ENABLE_TASKLISTS;
    let mut links = Vec::new();
    let events = Parser::new_ext(text, extensions).filter_map(|event| match event {
        Event::Html(html) | Event::InlineHtml(html) => Some(Event::Text(html)),
        Event::Start(Tag::Image { .. }) | Event::End(TagEnd::Image) => None,
        Event::Start(Tag::Link { ref dest_url, .. }) => {
            let url = dest_url.to_ascii_lowercase();
            let safe = ["https://", "http://", "mailto:"].iter().any(|s| url.starts_with(s));
            links.push(safe);
            safe.then_some(event)
        }
        Event::End(TagEnd::Link) => links.pop().unwrap_or(false).then_some(event),
        event => Some(event),
    });
    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, events);
    html
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::transcript::Field;

    pub fn document(id: &str, path: &str, items: Vec<Item>) -> Document {
        Document {
            session: Session {
                id: id.into(),
                source: "test",
                title: "What's *this*? <b>".into(),
                started: 0,
                last_activity: 1_700_000_000_000,
                path: Some(path.into()),
                branches: vec!["main".into()],
                has_transcript: true,
                archived: false,
            },
            source_label: "Test",
            labels: Labels::default(),
            items,
            tools: ToolCalls::new(),
        }
    }

    fn assistant(text: &str) -> Item {
        Item::Assistant { text: text.into(), time: None }
    }

    #[test]
    fn html_runs_and_loads_nothing_from_a_conversation() {
        let html = markdown_to_html(
            "**bold** <script>x()</script> [a](javascript:x) [b](https://e.com) ![pic](http://e.com/p.png)\n\n<img src=x>",
        );
        assert!(html.contains("<strong>bold</strong>") && html.contains("&lt;script&gt;"));
        assert!(html.contains(r#"<a href="https://e.com">b</a>"#) && html.contains("pic"));
        assert!(!html.contains("javascript") && !html.contains("<img"), "{html}");

        let user = Item::User { text: "<script>".into(), time: None };
        let html = document("1", "/x", vec![user]).render(Format::Html);
        assert!(!html.contains("<script>") && html.contains("<h1>What's *this*? &lt;b&gt;</h1>"));
    }

    #[test]
    fn markdown_keeps_replies_and_fences_tool_output() {
        let call = Item::Tool {
            id: Some("c".into()),
            name: "Bash".into(),
            summary: "a < b".into(),
            files: vec![r"E:\my_app\x.c".into()],
            agent: None,
        };
        let mut document = document("1", "/x", vec![assistant("# Hi\n\n`x`"), call]);
        let short = document.render(Format::Markdown);
        assert!(short.contains("## Test\n\n# Hi\n\n`x`\n"));
        assert!(short.contains("- **Branch:** main\n"));
        assert!(short.contains("- **Files changed:** E:\\\\my\\_app\\\\x.c\n"), "{short}");
        assert!(short.contains("**Bash** <code>a &lt; b</code>") && !short.contains("Result"));

        let input = vec![Field { name: "command".into(), value: "ls".into() }];
        let output = Some("\u{1b}[31mred\u{1b}[0m\r\n```\nend".into());
        document.tools.insert("c".into(), ToolDetails { input, output, ..Default::default() });
        let full = document.render(Format::Markdown);
        assert!(full.contains("**command**\n\n```\nls\n```\n"));
        assert!(full.contains("**Result**\n\n````\nred\n```\nend\n````\n"), "{full}");
    }

    #[test]
    fn makes_safe_file_names() {
        assert_eq!(safe_name(r#" a/b:c?"d". "#), "a-b-c--d-");
        assert_eq!(safe_name("..."), "Untitled");
        let session = document("0123456789abcdef", "/x", vec![]).session;
        let name = file_name(&session, &Labels::default(), Format::Html);
        assert!(name.ends_with("What's -this-- -b- (89abcdef).html"), "{name}");
        assert_eq!(encode_link("a b/ü#(1).md"), "a%20b/%C3%BC%23%281%29.md");
    }

    #[test]
    fn exports_everything_it_can() {
        let parent = std::env::temp_dir().join(format!("agentdig-export-{}", std::process::id()));
        let _ = fs::remove_dir_all(&parent);
        fs::create_dir_all(&parent).unwrap();
        let sessions = [("one", r"E:\Work\app"), ("bad", r"E:\x"), ("two", r"e:\work\APP")]
            .map(|(id, path)| document(id, path, vec![]).session);
        let run = || {
            let read = |session: Session| match session.id.as_str() {
                "bad" => Err(io::Error::other("damaged")),
                _ => Ok((Document { session, ..document("", "", vec![assistant("hello")]) }, 2)),
            };
            export_all(&parent, Format::Markdown, sessions.to_vec(), read, |_| {}).unwrap()
        };

        let first = run();
        assert_eq!((first.sessions, first.problems.len(), first.hidden), (2, 1, 4));
        assert!(first.problems[0].ends_with("damaged"));
        assert_eq!(fs::read_dir(first.path.join("E-Work-app")).unwrap().count(), 2);
        let index = fs::read_to_string(first.path.join("index.md")).unwrap();
        assert_eq!(index.matches("](E-Work-app/").count(), 2);
        assert_ne!(run().path, first.path);
        fs::remove_dir_all(&parent).unwrap();
    }
}
