//! What the user adds to sessions: favourites, titles, tags and notes. Kept in
//! one file of AgentDig's own; the tools' files are never changed.

use std::{collections::BTreeMap, fs, io, path::PathBuf, sync::Mutex};

use serde::{Deserialize, Serialize};

use crate::{archive, util::clean_title};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Labels {
    pub favourite: bool,
    /// Shown instead of the session's own title.
    pub title: Option<String>,
    pub tags: Vec<String>,
    pub note: String,
}

/// The labels of every session that has any, by `key`.
pub type AllLabels = BTreeMap<String, Labels>;

pub fn key(source: &str, id: &str) -> String {
    format!("{source}:{id}")
}

/// Changes only the fields that are set, so that two quick edits to the same
/// session can't undo each other.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct LabelChange {
    favourite: Option<bool>,
    /// Empty to go back to the session's own title.
    title: Option<String>,
    tags: Option<Vec<String>>,
    note: Option<String>,
}

pub struct LabelStore {
    file: PathBuf,
    saving: Mutex<()>,
}

impl Default for LabelStore {
    fn default() -> Self {
        Self { file: archive::home().join("labels.json"), saving: Mutex::default() }
    }
}

impl LabelStore {
    pub fn read(&self) -> Result<AllLabels, String> {
        let failed = |e: String| format!("Could not read {}: {e}", self.file.display());
        match fs::read(&self.file) {
            Ok(data) => serde_json::from_slice(&data).map_err(|e| failed(e.to_string())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(AllLabels::new()),
            Err(e) => Err(failed(e.to_string())),
        }
    }

    /// Saves a change and returns the session's new labels. A file that can't
    /// be read is left alone rather than replaced.
    pub fn update(&self, key: String, change: LabelChange) -> Result<Labels, String> {
        let _one_at_a_time = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.read()?;
        let mut labels = all.remove(&key).unwrap_or_default();
        if let Some(favourite) = change.favourite {
            labels.favourite = favourite;
        }
        if let Some(title) = change.title {
            labels.title = clean_title(&title);
        }
        if let Some(tags) = change.tags {
            labels.tags = clean_tags(&tags, &all);
        }
        if let Some(note) = change.note {
            labels.note = note.trim().into();
        }
        if labels != Labels::default() {
            all.insert(key, labels.clone());
        }
        self.write(&all).map_err(|e| format!("Could not save {}: {e}", self.file.display()))?;
        Ok(labels)
    }

    fn write(&self, all: &AllLabels) -> io::Result<()> {
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        // Written in full before it replaces the old file.
        let temporary = self.file.with_extension("json.tmp");
        let file = fs::File::create(&temporary)?;
        serde_json::to_writer_pretty(&file, all)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, &self.file)
    }
}

/// Tidies tags and drops repeats. Capitals follow a tag already in use, so
/// “Bug” and “bug” stay one tag.
fn clean_tags(tags: &[String], others: &AllLabels) -> Vec<String> {
    let mut clean: Vec<String> = Vec::new();
    for tag in tags {
        let Some(tag) = clean_title(tag.trim().trim_start_matches('#')) else { continue };
        let lower = tag.to_lowercase();
        if clean.iter().any(|t| t.to_lowercase() == lower) {
            continue;
        }
        let mut in_use = others.values().flat_map(|l| &l.tags);
        let existing = in_use.find(|t| t.to_lowercase() == lower).cloned();
        clean.push(existing.unwrap_or(tag));
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store in a new temporary folder.
    fn store(name: &str) -> LabelStore {
        let folder = std::env::temp_dir().join(format!("agentdig-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        LabelStore { file: folder.join("labels.json"), saving: Mutex::default() }
    }

    fn change(json: &str) -> LabelChange {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn changes_only_given_fields_and_forgets_empty_labels() {
        let store = store("fields");
        let update = |json| store.update("claude:a".into(), change(json)).unwrap();

        update(r#"{"note":" fix is in the\nlast reply "}"#);
        update(r#"{"title":"  Watchdog   reset "}"#);
        let labels = update(r#"{"favourite":true}"#);
        assert_eq!(labels.note, "fix is in the\nlast reply");
        assert_eq!(labels.title.as_deref(), Some("Watchdog reset"));
        assert_eq!(store.read().unwrap()["claude:a"], labels);

        update(r#"{"favourite":false,"title":"","note":""}"#);
        assert!(store.read().unwrap().is_empty());
        fs::remove_dir_all(store.file.parent().unwrap()).unwrap();
    }

    #[test]
    fn tidies_tags_and_reuses_spelling() {
        let store = store("tags");
        let update = |key: &str, json| store.update(key.into(), change(json)).unwrap().tags;

        assert_eq!(update("a", r##"{"tags":["#Bug"," ","bug","can  bus"]}"##), ["Bug", "can bus"]);
        assert_eq!(update("b", r#"{"tags":["BUG","new"]}"#), ["Bug", "new"]);
        // The only session with a tag may change its capitals.
        assert_eq!(update("a", r#"{"tags":["CAN bus"]}"#), ["CAN bus"]);
        fs::remove_dir_all(store.file.parent().unwrap()).unwrap();
    }

    #[test]
    fn never_replaces_a_file_it_cannot_read() {
        let store = store("damaged");
        fs::create_dir_all(store.file.parent().unwrap()).unwrap();
        fs::write(&store.file, "{ damaged").unwrap();
        assert!(store.update("a".into(), change(r#"{"favourite":true}"#)).is_err());
        assert_eq!(fs::read(&store.file).unwrap(), b"{ damaged");
        fs::remove_dir_all(store.file.parent().unwrap()).unwrap();
    }
}
