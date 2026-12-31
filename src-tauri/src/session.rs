use serde::Serialize;

/// The tool-independent shape every source converts its data into.
/// The UI only ever sees this, never raw session files.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    /// Matches `SourceInfo::id`.
    pub source: &'static str,
    pub title: String,
    /// Time the conversation began, in Unix milliseconds.
    pub started: i64,
    /// Time of the last conversation activity, in Unix milliseconds.
    pub last_activity: i64,
    /// Directory the session was started in.
    pub path: Option<String>,
    /// Git branches it was used on, latest first, as far as the tool recorded them.
    pub branches: Vec<String>,
    /// False when only the prompt history survives, not the conversation.
    pub has_transcript: bool,
    /// True when the tool deleted the original and this is AgentDig's copy.
    pub archived: bool,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct SourceInfo {
    pub id: &'static str,
    pub label: &'static str,
}

#[derive(Debug, Serialize)]
pub struct SessionList {
    pub sources: Vec<SourceInfo>,
    /// Newest first.
    pub sessions: Vec<Session>,
    /// Problems that may have left sessions out of the list.
    pub warnings: Vec<String>,
}
