//! How much each tool was used: prompts and tokens per session, day and model.

use std::{
    collections::{BTreeMap, HashSet},
    ops::AddAssign,
};

use chrono::{DateTime, Local};
use serde::Serialize;

use crate::{
    labels,
    session::Session,
    session_cache::SessionCache,
    transcript::Item,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    /// Input that was neither read from nor written to the cache.
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// Includes reasoning.
    pub output: u64,
}

impl AddAssign for Tokens {
    fn add_assign(&mut self, other: Self) {
        self.input += other.input;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.output += other.output;
    }
}

/// The tokens of one request to a model.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// Counted once if it occurs again, for example in a copy of the session.
    pub id: Option<String>,
    /// Unix milliseconds.
    pub time: i64,
    pub model: String,
    pub tokens: Tokens,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageRow {
    /// `labels::key` of the session.
    pub session: String,
    /// Local date as `yyyy-mm-dd`.
    pub day: String,
    /// `None` in the row that counts the day's prompts.
    pub model: Option<String>,
    pub prompts: u32,
    pub requests: u32,
    #[serde(flatten)]
    pub tokens: Tokens,
}

#[derive(Default)]
pub struct SessionUsage {
    /// When each prompt was sent.
    prompts: Vec<i64>,
    requests: Vec<Request>,
}

impl SessionUsage {
    pub fn new(items: &[Item], requests: Vec<Request>) -> Self {
        let prompts = items.iter().filter_map(|item| match item {
            Item::User { time, .. } => *time,
            _ => None,
        });
        Self { prompts: prompts.collect(), requests }
    }
}

#[derive(Default)]
pub struct UsageIndex(SessionCache<SessionUsage>);

impl UsageIndex {
    pub fn rows(
        &self,
        sessions: &[Session],
        read: impl Fn(&Session) -> Option<SessionUsage> + Sync,
    ) -> Vec<UsageRow> {
        let entries = self.0.update(sessions, read);
        let mut sessions: Vec<_> = sessions.iter().zip(&entries).collect();
        // What two sessions share belongs to the older one; the other is a copy.
        sessions.sort_by_key(|(s, _)| (s.started, &s.id));

        let mut seen_requests = HashSet::new();
        let mut seen_prompts = HashSet::new();
        let mut rows = Vec::new();
        for (session, usage) in sessions {
            let mut days: BTreeMap<(String, Option<&str>), (u32, u32, Tokens)> = BTreeMap::new();
            for time in &usage.prompts {
                if seen_prompts.insert((session.source, *time)) {
                    days.entry((local_day(*time), None)).or_default().0 += 1;
                }
            }
            for r in &usage.requests {
                if r.id.as_ref().is_none_or(|id| seen_requests.insert((session.source, id))) {
                    let day = days.entry((local_day(r.time), Some(&r.model))).or_default();
                    day.1 += 1;
                    day.2 += r.tokens;
                }
            }
            rows.extend(days.into_iter().map(|((day, model), (prompts, requests, tokens))| {
                UsageRow {
                    session: labels::key(session.source, &session.id),
                    day,
                    model: model.map(Into::into),
                    prompts,
                    requests,
                    tokens,
                }
            }));
        }
        rows
    }
}

fn local_day(ms: i64) -> String {
    let time = DateTime::from_timestamp_millis(ms).unwrap_or_default();
    time.with_timezone(&Local).format("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOON: i64 = 1_767_268_800_000;

    fn session(id: &str, started: i64) -> Session {
        Session {
            id: id.into(),
            source: "test",
            title: String::new(),
            started,
            last_activity: started,
            path: None,
            branches: Vec::new(),
            has_transcript: true,
            archived: false,
        }
    }

    fn request(id: &str, model: &str, output: u64) -> Request {
        let tokens = Tokens { input: 1, output, ..Tokens::default() };
        Request { id: Some(id.into()), time: NOON, model: model.into(), tokens }
    }

    #[test]
    fn counts_shared_history_once_for_the_older_session() {
        // Listed newest first, as sessions are.
        let sessions = [session("copy", 2), session("original", 1)];
        let prompt = |time| Item::User { text: "hi".into(), time: Some(time) };
        let read = |s: &Session| {
            let mut requests = vec![request("1", "a", 10), request("2", "b", 5)];
            let mut items = vec![prompt(NOON)];
            if s.id == "copy" {
                requests.push(request("3", "a", 7));
                items.push(prompt(NOON + 1));
            }
            Some(SessionUsage::new(&items, requests))
        };
        let rows = UsageIndex::default().rows(&sessions, read);
        let summary: Vec<_> = rows
            .iter()
            .map(|r| (r.session.as_str(), r.model.as_deref(), r.prompts, r.requests, r.tokens.output))
            .collect();
        assert_eq!(
            summary,
            [
                ("test:original", None, 1, 0, 0),
                ("test:original", Some("a"), 0, 1, 10),
                ("test:original", Some("b"), 0, 1, 5),
                ("test:copy", None, 1, 0, 0),
                ("test:copy", Some("a"), 0, 1, 7),
            ]
        );
    }
}
