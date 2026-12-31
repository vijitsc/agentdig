//! What the user chose, except for what agents may see (`access.rs`).

use std::{fs, io, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::archive;

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// `None` until the user has decided.
    pub daily_archive: Option<bool>,
    /// Whether files have an entry for AgentDig in Explorer's right-click menu.
    pub explorer_menu: bool,
}

fn file() -> PathBuf {
    archive::home().join("settings.json")
}

impl Settings {
    pub fn read() -> Self {
        fs::read(file()).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default()
    }

    pub fn update(change: impl FnOnce(&mut Self)) -> Result<(), String> {
        let mut settings = Self::read();
        change(&mut settings);
        let save = || -> io::Result<()> {
            fs::create_dir_all(archive::home())?;
            fs::write(file(), serde_json::to_vec_pretty(&settings)?)
        };
        save().map_err(|e| format!("Could not save the setting: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_settings_of_earlier_versions() {
        let read = |json: &str| serde_json::from_str::<Settings>(json).unwrap();
        let old = read(r#"{"dailyArchive": false}"#);
        assert_eq!((old.daily_archive, old.explorer_menu), (Some(false), false));
        assert_eq!(read(r#"{"explorerMenu": true}"#).daily_archive, None);
    }
}
