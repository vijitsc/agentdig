//! Opens a terminal running a tool.

use std::path::Path;

/// A command line that starts a tool.
pub struct ToolCommand {
    /// Name of the program, looked up on `PATH`.
    pub program: &'static str,
    pub args: Vec<String>,
}

#[cfg(windows)]
pub fn open_terminal(folder: &Path, command: &ToolCommand) -> Result<(), String> {
    use std::{os::windows::process::CommandExt, process::Command};

    const CREATE_NEW_CONSOLE: u32 = 0x10;

    // Resolved up front so that a same-named file in the session's folder can never run.
    let program = find_program(command.program)
        .ok_or_else(|| format!("Could not find “{}”. Is it installed?", command.program))?;
    let script = powershell_command(&program.to_string_lossy(), &command.args);
    let shell = system_program(r"WindowsPowerShell\v1.0\powershell.exe");
    // -NoExit leaves a usable prompt in the folder after the tool closes.
    let shell_args = ["-NoLogo", "-NoExit", "-Command", &script];

    if let Some(terminal) = find_program("wt") {
        let folder = folder.to_string_lossy();
        let args = ["-w", "new", "new-tab", "-d", &folder, &shell];
        let started = Command::new(terminal)
            .args(args.iter().chain(&shell_args).map(|a| escape_for_wt(a)))
            .spawn();
        if started.is_ok() {
            return Ok(());
        }
    }
    Command::new(shell)
        .args(shell_args)
        .current_dir(folder)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map(drop)
        .map_err(|e| format!("Could not open a terminal: {e}"))
}

#[cfg(not(windows))]
pub fn open_terminal(_: &Path, _: &ToolCommand) -> Result<(), String> {
    Err("Opening a terminal is only supported on Windows so far.".into())
}

/// Full path of a program that comes with Windows.
#[cfg(windows)]
pub fn system_program(name: &str) -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    format!(r"{root}\System32\{name}")
}

#[cfg(windows)]
fn find_program(name: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| ["exe", "cmd"].map(|ext| dir.join(format!("{name}.{ext}"))))
        // Not `exists()`: it fails for app aliases such as wt.exe.
        .find(|file| file.symlink_metadata().is_ok())
}

/// Every part is a single-quoted literal, so nothing in it is interpreted.
#[cfg(windows)]
fn powershell_command(program: &str, args: &[String]) -> String {
    let quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let mut command = format!("& {}", quote(program));
    for arg in args {
        command += " ";
        command += &quote(arg);
    }
    command
}

/// Windows Terminal treats `;` as the start of another command.
#[cfg(windows)]
fn escape_for_wt(arg: &str) -> String {
    arg.replace(';', r"\;")
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn quotes_commands() {
        let args = ["--resume".to_string(), "a-b".to_string()];
        assert_eq!(
            powershell_command(r"C:\it's\claude.exe", &args),
            r"& 'C:\it''s\claude.exe' '--resume' 'a-b'"
        );
        assert_eq!(escape_for_wt("a;b"), r"a\;b");
    }
}
