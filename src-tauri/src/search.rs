//! Full-text search. The text of all conversations is small enough to keep in
//! memory and scan, which also finds parts of words, paths and identifiers.

use std::{borrow::Cow, ops::Range, sync::Arc};

use rayon::prelude::*;
use regex::{Regex, RegexBuilder};
use serde::Serialize;

use crate::{
    labels::{self, AllLabels, Labels},
    session::Session,
    session_cache::SessionCache,
    transcript::{Item, changed_files},
};

const SNIPPET_BEFORE: usize = 40;
const SNIPPET_AFTER: usize = 160;

#[derive(Debug, Default, Serialize)]
pub struct SearchResults {
    /// What was searched for, for highlighting. Whitespace matches any whitespace.
    pub terms: Vec<String>,
    pub matches: Vec<Match>,
}

/// A session that contains every term.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Match {
    pub source: &'static str,
    pub id: String,
    /// Indexes of the matching conversation items. Empty if only the title, path or labels match.
    pub items: Vec<usize>,
    /// Text around the first match in the conversation, or else in the note.
    pub snippet: Option<String>,
}

impl Item {
    pub fn searchable(&self) -> Option<Cow<'_, str>> {
        match self {
            Item::User { text, .. } | Item::Assistant { text, .. } => Some(text.into()),
            Item::Tool { name, summary, .. } => Some(format!("{name} {summary}").into()),
            Item::Notice { .. } => None,
        }
    }
}

/// What is remembered about a conversation.
#[derive(Default)]
struct Entry {
    /// Searchable text with the index of the item it came from.
    texts: Vec<(usize, String)>,
    changed_files: Vec<String>,
}

#[derive(Default)]
pub struct SearchIndex {
    cache: SessionCache<Entry>,
}

impl SearchIndex {
    pub fn search(
        &self,
        query: &str,
        sessions: &[Session],
        labels: &AllLabels,
        read: impl Fn(&Session) -> Option<Vec<Item>> + Sync,
    ) -> SearchResults {
        let terms = parse_terms(query);
        if terms.is_empty() {
            return SearchResults::default();
        }
        let patterns: Vec<_> = terms.iter().map(|t| pattern(t)).collect();
        let entries = self.update(sessions, read);
        let matches = sessions
            .par_iter()
            .zip(entries)
            .filter_map(|(session, entry)| {
                let labels = labels.get(&labels::key(session.source, &session.id));
                find(session, labels, &entry.texts, &patterns)
            })
            .collect();
        SearchResults { terms, matches }
    }

    /// The files each session changed, in the same order.
    pub fn changed_files(
        &self,
        sessions: &[Session],
        read: impl Fn(&Session) -> Option<Vec<Item>> + Sync,
    ) -> Vec<Vec<String>> {
        self.update(sessions, read).iter().map(|e| e.changed_files.clone()).collect()
    }

    fn update(
        &self,
        sessions: &[Session],
        read: impl Fn(&Session) -> Option<Vec<Item>> + Sync,
    ) -> Vec<Arc<Entry>> {
        self.cache.update(sessions, |session| {
            let items = read(session)?;
            Some(Entry { texts: collect_texts(&items), changed_files: changed_files(&items) })
        })
    }
}

fn collect_texts(items: &[Item]) -> Vec<(usize, String)> {
    let texts = items.iter().enumerate();
    texts.filter_map(|(i, item)| Some((i, item.searchable()?.into_owned()))).collect()
}

/// Words, or phrases in double quotes.
pub fn parse_terms(query: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for (i, part) in query.split('"').enumerate() {
        if i % 2 == 1 {
            terms.push(part.trim().into());
        } else {
            terms.extend(part.split_whitespace().map(Into::into));
        }
    }
    terms.retain(|t| !t.is_empty());
    terms
}

fn pattern(term: &str) -> Regex {
    let words: Vec<_> = term.split_whitespace().map(regex::escape).collect();
    RegexBuilder::new(&words.join(r"\s+"))
        .case_insensitive(true)
        // Room for a whole pasted paragraph.
        .size_limit(100 << 20)
        .build()
        .unwrap_or_else(|_| Regex::new(r"[^\s\S]").expect("matches nothing"))
}

fn find(
    session: &Session,
    labels: Option<&Labels>,
    texts: &[(usize, String)],
    patterns: &[Regex],
) -> Option<Match> {
    let mut found = vec![false; patterns.len()];
    for (found, pattern) in found.iter_mut().zip(patterns) {
        *found = pattern.is_match(&session.title)
            || session.path.as_deref().is_some_and(|p| pattern.is_match(p))
            || labels.is_some_and(|l| {
                l.title.iter().chain(&l.tags).chain([&l.note]).any(|text| pattern.is_match(text))
            });
    }

    // Keep the items that contain the most terms.
    let mut most = 0;
    let mut items = Vec::new();
    let mut first: Option<(&str, Range<usize>)> = None;
    for (index, text) in texts {
        let mut count = 0;
        let mut range = None;
        for (found, pattern) in found.iter_mut().zip(patterns) {
            if let Some(hit) = pattern.find(text) {
                *found = true;
                count += 1;
                range = range.or(Some(hit.range()));
            }
        }
        let Some(range) = range else { continue };
        if count > most {
            most = count;
            items.clear();
            first = Some((text, range));
        }
        if count == most {
            items.push(*index);
        }
    }

    let first = first.or_else(|| {
        let note = &labels?.note;
        Some((note, patterns.iter().find_map(|p| p.find(note))?.range()))
    });

    found.iter().all(|f| *f).then(|| Match {
        source: session.source,
        id: session.id.clone(),
        items,
        snippet: first.map(|(text, range)| snippet(text, range)),
    })
}

fn snippet(text: &str, range: Range<usize>) -> String {
    let start = text[..range.start]
        .char_indices()
        .rev()
        .nth(SNIPPET_BEFORE - 1)
        .map_or(0, |(i, _)| i);
    let end = text[range.start..]
        .char_indices()
        .nth(SNIPPET_AFTER)
        .map_or(text.len(), |(i, _)| range.start + i);
    let line = text[start..end].split_whitespace().collect::<Vec<_>>().join(" ");
    let before = if start > 0 { "…" } else { "" };
    let after = if end < text.len() { "…" } else { "" };
    format!("{before}{line}{after}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn session(id: &str, title: &str, last_activity: i64) -> Session {
        Session {
            id: id.into(),
            source: "test",
            title: title.into(),
            started: last_activity,
            last_activity,
            path: Some(r"E:\code".into()),
            branches: Vec::new(),
            has_transcript: true,
            archived: false,
        }
    }

    fn said(text: &str) -> Item {
        Item::User { text: text.into(), time: None }
    }

    #[test]
    fn splits_words_and_phrases() {
        assert_eq!(parse_terms(r#"a  "b c" d"#), ["a", "b c", "d"]);
        assert_eq!(parse_terms(r#""still typing"#), ["still typing"]);
        assert!(parse_terms(r#" "" "#).is_empty());
    }

    #[test]
    fn requires_every_term_and_prefers_items_with_most() {
        let sessions = [session("x", "Reset bug", 1)];
        let items = || {
            Some(vec![
                said("the Watchdog"),
                Item::notice("watchdog timeout"),
                said("watchdog\n  timeout in WdogTimeout()"),
            ])
        };
        let index = SearchIndex::default();
        let search = |q: &str| index.search(q, &sessions, &AllLabels::new(), |_| items()).matches;

        assert_eq!(search("watchdog")[0].items, [0, 2]);
        assert_eq!(search("timeout WATCHDOG")[0].items, [2]);
        assert_eq!(search(r#""watchdog timeout""#)[0].items, [2]);
        assert_eq!(search("dogtime")[0].items, [2]);
        // Terms may be spread over the title, path and conversation.
        assert_eq!(search(r"reset e:\code watchdog")[0].items, [0, 2]);
        assert_eq!(search("reset")[0].snippet, None);
        assert!(search("watchdog missing").is_empty());
        assert!(search("  ").is_empty());
    }

    #[test]
    fn finds_titles_tags_and_notes_the_user_added() {
        let labels = Labels {
            title: Some("Renamed".into()),
            tags: vec!["firmware".into()],
            note: "see the bootloader".into(),
            ..Labels::default()
        };
        let all = AllLabels::from([("test:x".into(), labels)]);
        let sessions = [session("x", "Original", 1), session("y", "Original", 1)];
        let index = SearchIndex::default();
        let search = |q: &str| index.search(q, &sessions, &all, |_| Some(vec![said("hi")])).matches;

        for query in ["renamed", "FIRMWARE original", "firmware hi"] {
            let found = search(query);
            assert_eq!(found.len(), 1, "{query}");
            assert_eq!(found[0].id, "x");
        }
        assert_eq!(search("bootloader")[0].snippet.as_deref(), Some("see the bootloader"));
        assert_eq!(search("original").len(), 2);
    }

    #[test]
    fn rereads_only_continued_sessions() {
        let index = SearchIndex::default();
        let reads = AtomicUsize::new(0);
        let search = |time| {
            let read = |_: &Session| {
                reads.fetch_add(1, Ordering::Relaxed);
                Some(vec![said("hello")])
            };
            index.search("hello", &[session("x", "", time)], &AllLabels::new(), read);
            reads.load(Ordering::Relaxed)
        };
        assert_eq!((search(1), search(1), search(2)), (1, 1, 2));
    }

    #[test]
    fn cuts_snippets_on_character_boundaries() {
        let text = format!("{}needle\n{}", "é".repeat(100), "ü".repeat(300));
        let start = text.find("needle").unwrap();
        let snippet = snippet(&text, start..start + 6);
        assert!(snippet.starts_with("…é") && snippet.ends_with("ü…"));
        assert!(snippet.contains("needle ü"));
    }
}
