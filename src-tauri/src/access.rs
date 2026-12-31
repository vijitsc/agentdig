//! Which sessions the user lets coding agents look up.

use std::{fs, io};

use serde::{Deserialize, Serialize};

use crate::{archive, session::Session, util::is_within};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Off,
    /// Only sessions in `Access::folders` and the folders inside them.
    Chosen,
    All,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Access {
    pub mode: Mode,
    /// Kept while the mode is another one.
    pub folders: Vec<String>,
}

const FILE: &str = "agent-access.json";

impl Access {
    /// Nothing is allowed unless the file clearly says so.
    pub fn read() -> Self {
        let data = fs::read(archive::home().join(FILE)).unwrap_or_default();
        serde_json::from_slice(&data).unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        fs::create_dir_all(archive::home())?;
        // Replaced in one step, so a server never reads half of it.
        let temporary = archive::home().join(format!("{FILE}.new"));
        fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
        fs::rename(temporary, archive::home().join(FILE))
    }

    pub fn allows(&self, session: &Session) -> bool {
        match self.mode {
            Mode::Off => false,
            Mode::All => true,
            Mode::Chosen => session
                .path
                .as_deref()
                .is_some_and(|path| self.folders.iter().any(|folder| is_within(path, folder))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(path: Option<&str>) -> Session {
        Session {
            id: "x".into(),
            source: "test",
            title: String::new(),
            started: 0,
            last_activity: 0,
            path: path.map(Into::into),
            branches: Vec::new(),
            has_transcript: true,
            archived: false,
        }
    }

    #[test]
    fn allows_only_chosen_folders() {
        let mut access = Access { mode: Mode::Chosen, folders: vec![r"E:\code\app".into()] };
        for allowed in [r"E:\code\app", r"e:\Code\APP\", "E:/code/app/src"] {
            assert!(access.allows(&session(Some(allowed))), "{allowed}");
        }
        for refused in [r"E:\code", r"E:\code\app2", r"E:\code\app\..\secret", r"D:\code\app"] {
            assert!(!access.allows(&session(Some(refused))), "{refused}");
        }
        assert!(!access.allows(&session(None)));

        access.mode = Mode::All;
        assert!(access.allows(&session(None)));
        access.mode = Mode::Off;
        assert!(!access.allows(&session(Some(r"E:\code\app"))));
    }

    #[test]
    fn allows_nothing_by_default() {
        assert_eq!(Access::default().mode, Mode::Off);
        assert!(serde_json::from_str::<Access>(r#"{"mode":"everything","folders":[]}"#).is_err());
        // An empty folder must not stand for every folder.
        let access = Access { mode: Mode::Chosen, folders: vec![String::new()] };
        assert!(!access.allows(&session(Some("/home/me"))));
    }
}
