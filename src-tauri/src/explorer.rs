//! The entry in Explorer's right-click menu that opens a file's history.
//!
//! It is one registry key of the current user, which needs no administrator.

use crate::settings::Settings;

/// Command-line argument before the file whose history to show.
pub const FILE_ARG: &str = "--file";

/// `None` where there is no such menu.
pub fn is_set() -> Option<bool> {
    cfg!(windows).then(entry::exists)
}

pub fn set(enabled: bool) -> Result<(), String> {
    let changed = if enabled { entry::create() } else { entry::delete() };
    changed.map_err(|e| format!("Could not change the right-click menu: {e}"))?;
    Settings::update(|s| s.explorer_menu = enabled)
}

/// If the user wants the entry, makes sure it exists and runs this copy of the
/// app. An update removes it.
pub fn ensure() {
    if Settings::read().explorer_menu && !entry::exists() {
        // If this fails, the setting is shown as off.
        let _ = entry::create();
    }
}

#[cfg(windows)]
mod entry {
    use std::{os::windows::process::CommandExt, process::Command};

    use super::FILE_ARG;
    use crate::launch::system_program;

    // Also in installer-hooks.nsh, which removes it on uninstall. `*` is any file.
    const KEY: &str = r"HKCU\Software\Classes\*\shell\AgentDig";

    fn reg(args: &[&str]) -> Result<String, String> {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = Command::new(system_program("reg.exe"))
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| e.to_string())?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).trim().into())
        }
    }

    fn app() -> Result<String, String> {
        let app = std::env::current_exe().map_err(|e| e.to_string())?;
        Ok(app.to_string_lossy().into())
    }

    fn command() -> Result<String, String> {
        Ok(format!("\"{}\" {FILE_ARG} \"%1\"", app()?))
    }

    /// Whether the entry is there and starts this copy of the app.
    pub fn exists() -> bool {
        let found = reg(&["query", &format!(r"{KEY}\command"), "/ve"]);
        found.is_ok_and(|text| command().is_ok_and(|command| text.contains(&command)))
    }

    pub fn create() -> Result<(), String> {
        let set = |key: &str, name: &[&str], value: &str| {
            reg(&[&["add", key], name, &["/t", "REG_SZ", "/d", value, "/f"]].concat())
        };
        set(KEY, &["/ve"], "Show history in AgentDig")?;
        set(KEY, &["/v", "Icon"], &format!("\"{}\"", app()?))?;
        // Otherwise it would open a window for each selected file.
        set(KEY, &["/v", "MultiSelectModel"], "Single")?;
        set(&format!(r"{KEY}\command"), &["/ve"], &command()?)?;
        Ok(())
    }

    pub fn delete() -> Result<(), String> {
        if reg(&["query", KEY]).is_err() {
            return Ok(());
        }
        reg(&["delete", KEY, "/f"]).map(drop)
    }
}

#[cfg(not(windows))]
mod entry {
    pub fn exists() -> bool {
        false
    }

    pub fn create() -> Result<(), String> {
        Err("There is no such menu on this system.".into())
    }

    pub fn delete() -> Result<(), String> {
        Ok(())
    }
}
