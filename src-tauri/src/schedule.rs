//! The daily Windows task that updates the archive while the app is closed.

use crate::settings::Settings;

/// Command-line argument that updates the archive without opening a window.
pub const ARCHIVE_ARG: &str = "--archive";

/// Whether there is nothing left to ask the user about the task.
pub fn is_decided() -> bool {
    !cfg!(windows) || Settings::read().daily_archive.is_some()
}

/// If the user wants the task, makes sure it exists and runs this copy of the
/// app, which may have moved.
pub fn ensure() {
    if Settings::read().daily_archive == Some(true) {
        // If this fails, the archive panel shows the task as off.
        let _ = task::create();
    }
}

pub fn set(enabled: bool) -> Result<(), String> {
    if enabled { task::create()? } else { task::delete()? }
    Settings::update(|s| s.daily_archive = Some(enabled))
}

pub fn is_set() -> bool {
    task::find().is_some()
}

#[cfg(windows)]
mod task {
    use std::{fs, os::windows::process::CommandExt, process::Command};

    use super::ARCHIVE_ARG;
    use crate::{archive, launch::system_program};

    // Also in installer-hooks.nsh, which removes the task on uninstall.
    const NAME: &str = "AgentDig archive";

    /// Runs schtasks.exe and returns its output.
    fn schtasks(args: &[&str]) -> Result<String, String> {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = Command::new(system_program("schtasks.exe"))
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

    /// The task's definition, if it exists.
    pub fn find() -> Option<String> {
        schtasks(&["/Query", "/TN", NAME, "/XML"]).ok()
    }

    pub fn create() -> Result<(), String> {
        let failed = |e: String| format!("Could not set up the daily task: {e}");
        let app = std::env::current_exe().map_err(|e| failed(e.to_string()))?;
        let command = format!("<Command>{}</Command>", escape_xml(&app.to_string_lossy()));
        if find().is_some_and(|xml| xml.contains(&command)) {
            return Ok(());
        }

        let file = archive::home().join("task.xml");
        // Task Scheduler expects UTF-16 with a byte order mark.
        let xml: Vec<u8> = std::iter::once(0xFEFF)
            .chain(definition(&command).encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        let written = fs::create_dir_all(archive::home()).and_then(|()| fs::write(&file, xml));
        written.map_err(|e| failed(e.to_string()))?;
        let result = schtasks(&["/Create", "/TN", NAME, "/XML", &file.to_string_lossy(), "/F"]);
        let _ = fs::remove_file(&file);
        result.map(drop).map_err(failed)
    }

    pub fn delete() -> Result<(), String> {
        if find().is_none() {
            return Ok(());
        }
        schtasks(&["/Delete", "/TN", NAME, "/F"])
            .map(drop)
            .map_err(|e| format!("Could not remove the daily task: {e}"))
    }

    /// Runs at noon, or as soon as possible if the computer was off, also on battery.
    fn definition(command: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Copies new Claude Code conversations to the AgentDig archive.</Description>
  </RegistrationInfo>
  <Triggers>
    <CalendarTrigger>
      <StartBoundary>2026-01-01T12:00:00</StartBoundary>
      <ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>
    </CalendarTrigger>
  </Triggers>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
    <ExecutionTimeLimit>PT1H</ExecutionTimeLimit>
  </Settings>
  <Actions>
    <Exec>{command}<Arguments>{ARCHIVE_ARG}</Arguments></Exec>
  </Actions>
</Task>"#
        )
    }

    fn escape_xml(text: &str) -> String {
        text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }
}

#[cfg(not(windows))]
mod task {
    const UNSUPPORTED: &str = "The daily task is only supported on Windows so far.";

    pub fn find() -> Option<String> {
        None
    }

    pub fn create() -> Result<(), String> {
        Err(UNSUPPORTED.into())
    }

    pub fn delete() -> Result<(), String> {
        Err(UNSUPPORTED.into())
    }
}
