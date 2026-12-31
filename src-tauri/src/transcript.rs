//! The tool-independent shape of a conversation, plus helpers for building it.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;

use crate::{diff::FileDiff, util::clean_title};

/// Longer tool inputs and outputs are cut so the UI stays responsive.
const MAX_DETAIL_CHARS: usize = 200_000;
const MAX_DIFF_LINES: usize = 5_000;

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Item {
    User { text: String, time: Option<i64> },
    /// `text` is Markdown.
    Assistant { text: String, time: Option<i64> },
    /// Only a one-line summary; `ToolDetails` are loaded on demand using `id`.
    Tool {
        id: Option<String>,
        name: String,
        summary: String,
        /// Full paths of files this call changed. Changes made by shell
        /// commands aren't known.
        files: Vec<String>,
        /// The subagent this call started, if its conversation can be read.
        agent: Option<String>,
    },
    /// Something that happened, rather than something that was said.
    Notice { text: String },
}

impl Item {
    pub fn notice(text: &str) -> Self {
        Item::Notice { text: text.into() }
    }
}

/// The files changed by any of these items, without repeats.
pub fn changed_files(items: &[Item]) -> Vec<String> {
    let mut seen = HashSet::new();
    let files = items.iter().flat_map(|item| match item {
        Item::Tool { files, .. } => files.as_slice(),
        _ => &[],
    });
    // The same file may be written with different capitals.
    files.filter(|f| seen.insert(f.to_lowercase())).cloned().collect()
}

pub const INTERRUPTED: &str = "Interrupted";
pub const COMPACTED: &str = "Earlier conversation was summarized to free up space";

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDetails {
    /// When the call was made.
    #[serde(skip)]
    pub time: Option<i64>,
    pub input: Vec<Field>,
    /// `None` if the call never finished.
    pub output: Option<String>,
    /// What the call changed or tried to, if it was an edit.
    pub diffs: Vec<FileDiff>,
    /// Whether the edit went through; `None` if that isn't clear.
    pub applied: Option<bool>,
    /// Whether part of the diffs was left out.
    pub diffs_cut: bool,
}

/// Every tool call in a session, by its ID.
pub type ToolCalls = HashMap<String, ToolDetails>;

impl ToolDetails {
    /// Cut to what the UI can show.
    pub fn clipped(mut self) -> Self {
        let (mut chars, mut lines) = (MAX_DETAIL_CHARS, MAX_DIFF_LINES);
        for diff in &mut self.diffs {
            self.diffs_cut |= diff.clip(&mut chars, &mut lines);
        }
        let clip_field = |f: Field| Field { value: clip(f.value), ..f };
        Self {
            input: self.input.into_iter().map(clip_field).collect(),
            output: self.output.map(clip),
            ..self
        }
    }
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Field {
    pub name: String,
    pub value: String,
}

/// Splits a tool's input into named values, keeping line breaks readable.
pub fn input_fields(input: &Value) -> Vec<Field> {
    let field = |name: &str, value: &Value| Field {
        name: name.into(),
        value: match value {
            Value::String(s) => s.clone(),
            other => serde_json::to_string_pretty(other).unwrap_or_default(),
        },
    };
    match input {
        Value::Object(map) => map.iter().map(|(k, v)| field(k, v)).collect(),
        other => vec![field("input", other)],
    }
}

/// The most telling part of a tool's input, on one line.
pub fn summarize_input(input: &Value) -> String {
    const TELLING: [&str; 8] =
        ["file_path", "command", "pattern", "query", "url", "path", "skill", "description"];
    let text = match input {
        Value::Object(map) => TELLING
            .iter()
            .find_map(|key| map.get(*key).and_then(as_line))
            .or_else(|| map.values().find_map(as_line)),
        other => as_line(other),
    };
    text.and_then(|t| clean_title(&t)).unwrap_or_default()
}

fn as_line(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Array(parts) => {
            let words: Option<Vec<_>> = parts.iter().map(Value::as_str).collect();
            words.filter(|w| !w.is_empty()).map(|w| w.join(" "))
        }
        _ => None,
    }
}

/// Text of a message or tool result: a string, or a list of typed blocks.
pub fn block_texts(content: &Value) -> Vec<String> {
    match content {
        Value::String(s) => vec![s.clone()],
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|block| match block["type"].as_str() {
                Some("image" | "input_image") => Some("[Image]".into()),
                _ => block["text"].as_str().map(Into::into),
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn clip(text: String) -> String {
    match text.char_indices().nth(MAX_DETAIL_CHARS) {
        Some((end, _)) => format!("{}\n… (cut: too long to show)", &text[..end]),
        None => text,
    }
}

/// Parses each line, skipping blank ones and a last one still being written.
pub fn json_lines(data: &[u8]) -> impl Iterator<Item = Value> {
    data.split(|b| *b == b'\n').filter_map(|line| serde_json::from_slice(line).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn summarizes_inputs() {
        assert_eq!(summarize_input(&json!({"description": "d", "command": "ls\n-la"})), "ls -la");
        assert_eq!(summarize_input(&json!({"command": ["bash", "-lc", "ls"]})), "bash -lc ls");
        assert_eq!(summarize_input(&json!({"n": 1, "other": "x"})), "x");
        assert_eq!(summarize_input(&json!({})), "");
    }

    #[test]
    fn clips_on_character_boundaries() {
        assert_eq!(clip("é".into()), "é");
        assert!(clip("é".repeat(MAX_DETAIL_CHARS + 1)).starts_with('é'));
    }
}
