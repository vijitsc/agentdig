mod access;
mod archive;
mod blame;
mod diff;
mod explorer;
mod export;
mod file_cache;
mod file_story;
mod handover;
mod labels;
mod launch;
mod mcp;
mod recall;
mod redact;
mod schedule;
mod search;
mod session;
mod session_cache;
mod settings;
mod sources;
mod transcript;
mod usage;
mod util;
mod versions;

use std::{
    collections::BTreeMap,
    fs,
    path::{self, Path, PathBuf},
    sync::Mutex,
};

use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow, ipc::Channel};
use tauri_plugin_dialog::{DialogExt, FilePath};

pub use access::Access;
pub use export::{Exported, Format, Options};
pub use file_story::{EditedFile, FileStory, FoundVersion};
pub use labels::{AllLabels, LabelChange, Labels};
pub use schedule::ARCHIVE_ARG;
pub use search::{Match, SearchResults};
pub use session::{Session, SessionList, SourceInfo};
pub use sources::{AgentTool, Conversation, Registry};
pub use transcript::{Item, ToolDetails};
pub use usage::UsageRow;

// `async` keeps file reading off the UI thread.

#[tauri::command(async)]
fn list_sessions(registry: State<'_, Registry>) -> SessionList {
    registry.list()
}

#[tauri::command(async)]
fn search_sessions(registry: State<'_, Registry>, query: &str) -> SearchResults {
    registry.search(query)
}

#[tauri::command(async)]
fn changed_files(registry: State<'_, Registry>) -> BTreeMap<String, Vec<String>> {
    registry.changed_files()
}

#[tauri::command(async)]
fn edited_files(registry: State<'_, Registry>) -> Vec<EditedFile> {
    registry.edited_files()
}

#[tauri::command(async)]
fn read_file_story(registry: State<'_, Registry>, path: &str) -> Result<FileStory, String> {
    registry.file_story(path)
}

#[tauri::command(async)]
fn read_file_version(
    registry: State<'_, Registry>,
    path: &str,
    id: &str,
) -> Result<FoundVersion, String> {
    registry.file_version(path, id)
}

/// Asks where to save an earlier version of a file. Never replaces the file
/// itself. Returns `None` if the user cancels.
#[tauri::command(async)]
fn save_file_version(
    window: WebviewWindow,
    registry: State<'_, Registry>,
    last: State<'_, LastExport>,
    path: &str,
    id: &str,
) -> Result<Option<PathBuf>, String> {
    let version = registry.file_version(path, id)?;
    let original = Path::new(&version.path);
    let mut dialog = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Save a copy of this version")
        .set_file_name(version.file_name());
    // A path from a conversation; asking about another computer would contact it.
    if let Some(folder) = original.parent().filter(|f| version.is_local() && f.is_dir()) {
        dialog = dialog.set_directory(folder);
    }
    let Some(chosen) = local_path(dialog.blocking_save_file())? else { return Ok(None) };
    if util::path_key(&chosen.to_string_lossy()) == util::path_key(&version.path) {
        return Err("Choose another name. This one would replace the file itself.".into());
    }
    fs::write(&chosen, &version.data)
        .map_err(|e| format!("Could not save {}: {e}", chosen.display()))?;
    last.set(&chosen);
    Ok(Some(chosen))
}

/// Whether AgentDig is in Explorer's right-click menu; `None` without Explorer.
#[tauri::command(async)]
fn explorer_menu() -> Option<bool> {
    explorer::is_set()
}

#[tauri::command(async)]
fn set_explorer_menu(enabled: bool) -> Result<(), String> {
    explorer::set(enabled)
}

/// The file whose history was asked for from outside, once.
#[tauri::command]
fn take_opened_file(opened: State<'_, OpenedFile>) -> Option<String> {
    opened.0.lock().unwrap_or_else(|e| e.into_inner()).take()
}

#[tauri::command(async)]
fn read_usage(registry: State<'_, Registry>) -> Vec<UsageRow> {
    registry.usage()
}

#[tauri::command(async)]
fn read_conversation(
    registry: State<'_, Registry>,
    source: &str,
    id: &str,
) -> Result<Conversation, String> {
    registry.conversation(source, id)
}

#[tauri::command(async)]
fn read_tool_details(
    registry: State<'_, Registry>,
    source: &str,
    id: &str,
    agent: Option<&str>,
    call_id: &str,
) -> Result<ToolDetails, String> {
    registry.tool_details(source, id, agent, call_id)
}

#[tauri::command(async)]
fn read_agent(
    registry: State<'_, Registry>,
    source: &str,
    id: &str,
    agent: &str,
) -> Result<Vec<Item>, String> {
    registry.agent(source, id, agent)
}

#[tauri::command(async)]
fn resume_session(registry: State<'_, Registry>, source: &str, id: &str) -> Result<(), String> {
    registry.resume(source, id)
}

/// The note for a new session that continues this one, to be reviewed.
#[tauri::command(async)]
fn prepare_handover(
    registry: State<'_, Registry>,
    source: &str,
    id: &str,
) -> Result<String, String> {
    registry.prepare_handover(source, id)
}

/// Starts the tool `target` in a new terminal, to continue this session.
#[tauri::command(async)]
fn hand_over(
    registry: State<'_, Registry>,
    source: &str,
    id: &str,
    target: &str,
    note: &str,
    next: &str,
) -> Result<(), String> {
    registry.hand_over(source, id, target, note, next)
}

#[tauri::command(async)]
fn open_folder(registry: State<'_, Registry>, source: &str, id: &str) -> Result<(), String> {
    registry.open_folder(source, id)
}

#[tauri::command(async)]
fn read_labels(registry: State<'_, Registry>) -> Result<AllLabels, String> {
    registry.labels()
}

#[tauri::command(async)]
fn update_labels(
    registry: State<'_, Registry>,
    source: &str,
    id: &str,
    change: LabelChange,
) -> Result<Labels, String> {
    registry.update_labels(source, id, change)
}

/// Returns problems, if any.
#[tauri::command(async)]
fn update_archive(registry: State<'_, Registry>) -> Vec<String> {
    registry.update_archive()
}

#[tauri::command(async)]
fn archive_status() -> archive::ArchiveStatus {
    archive::ArchiveStatus {
        folder: archive::folder(),
        bytes: archive::size(),
        last_run: archive::LastRun::read(),
        daily: schedule::is_set(),
        daily_decided: schedule::is_decided(),
    }
}

#[tauri::command(async)]
fn set_daily_archive(enabled: bool) -> Result<(), String> {
    schedule::set(enabled)
}

#[derive(serde::Serialize)]
struct AgentAccess {
    access: Access,
    tools: Vec<AgentTool>,
}

#[tauri::command(async)]
fn agent_access(registry: State<'_, Registry>) -> AgentAccess {
    AgentAccess { access: Access::read(), tools: registry.agent_tools() }
}

#[tauri::command(async)]
fn set_agent_access(access: Access) -> Result<(), String> {
    access.save().map_err(|e| format!("Could not save the setting: {e}"))
}

/// Adds AgentDig to the tool or removes it, in a new terminal.
#[tauri::command(async)]
fn connect_agent(registry: State<'_, Registry>, source: &str, connect: bool) -> Result<(), String> {
    registry.connect_agent(source, connect)
}

#[tauri::command(async)]
fn open_archive_folder() -> Result<(), String> {
    tauri_plugin_opener::open_path(archive::folder(), None::<&str>)
        .map_err(|e| format!("Could not open the folder: {e}"))
}

/// Where the latest export or saved copy went, so the UI can only open that.
#[derive(Default)]
struct LastExport(Mutex<Option<PathBuf>>);

impl LastExport {
    fn set(&self, path: &Path) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(path.into());
    }
}

/// Asks where to save the session. Returns `None` if the user cancels.
#[tauri::command(async)]
fn export_session(
    window: WebviewWindow,
    registry: State<'_, Registry>,
    last: State<'_, LastExport>,
    source: &str,
    id: &str,
    options: Options,
) -> Result<Option<Exported>, String> {
    let extension = options.format.extension();
    let chosen = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_file_name(registry.export_name(source, id, options.format)?)
        .add_filter(extension.to_uppercase(), &[extension])
        .blocking_save_file();
    let Some(path) = local_path(chosen)? else { return Ok(None) };
    let (text, hidden) = registry.export(source, id, options)?;
    fs::write(&path, text).map_err(|e| format!("Could not save {}: {e}", path.display()))?;
    let exported = Exported { path, sessions: 1, hidden, problems: Vec::new() };
    last.set(&exported.path);
    Ok(Some(exported))
}

/// Asks for a folder and exports every session to a new folder in it. Returns
/// `None` if the user cancels.
#[tauri::command(async)]
fn export_all(
    window: WebviewWindow,
    registry: State<'_, Registry>,
    last: State<'_, LastExport>,
    options: Options,
    progress: Channel<(usize, usize)>,
) -> Result<Option<Exported>, String> {
    let chosen = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Choose where to put the export")
        .blocking_pick_folder();
    let Some(parent) = local_path(chosen)? else { return Ok(None) };
    let exported = registry.export_all(&parent, options, |done, total| {
        // Only for show, so a closed window doesn't matter.
        let _ = progress.send((done, total));
    })?;
    last.set(&exported.path);
    Ok(Some(exported))
}

fn local_path(chosen: Option<FilePath>) -> Result<Option<PathBuf>, String> {
    chosen.map(FilePath::into_path).transpose().map_err(|e| e.to_string())
}

/// Shows the latest export in the file manager.
#[tauri::command(async)]
fn show_export(last: State<'_, LastExport>) -> Result<(), String> {
    let path = last.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let path = path.ok_or("Nothing has been exported yet.")?;
    let shown = if path.is_dir() {
        tauri_plugin_opener::open_path(path, None::<&str>)
    } else {
        tauri_plugin_opener::reveal_item_in_dir(path)
    };
    shown.map_err(|e| format!("Could not show it: {e}"))
}

/// A file to show the history of, until the UI takes it.
#[derive(Default)]
struct OpenedFile(Mutex<Option<String>>);

impl OpenedFile {
    fn from_args(args: &[String]) -> Option<String> {
        let at = args.iter().position(|arg| arg == explorer::FILE_ARG)?;
        let file = path::absolute(args.get(at + 1)?).ok()?;
        Some(file.to_string_lossy().into())
    }
}

/// AgentDig was started again while this copy was running.
fn started_again(app: &AppHandle, args: &[String]) {
    if let Some(file) = OpenedFile::from_args(args) {
        *app.state::<OpenedFile>().0.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
        // The window may be closing, and then it doesn't matter.
        let _ = app.emit("open-file", ());
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Command-line argument that lets coding agents look up earlier sessions,
/// over standard input and output.
pub const MCP_ARG: &str = "--mcp";

pub fn serve_agents() {
    let registry = Registry::for_agents();
    // It only fails when the agent is gone.
    let _ = mcp::serve(&recall::Recall(&registry), std::io::stdin().lock(), std::io::stdout());
}

pub fn run() {
    // Not while developing: the task would point at a temporary build.
    if !cfg!(debug_assertions) {
        std::thread::spawn(|| {
            schedule::ensure();
            explorer::ensure();
        });
    }
    let mut builder = tauri::Builder::default();
    // A copy with its own data, such as the demo, is separate from the others.
    if std::env::var_os("AGENTDIG_HOME").is_none() {
        builder = builder
            .plugin(tauri_plugin_single_instance::init(|app, args, _| started_again(app, &args)));
    }
    let opened = OpenedFile::from_args(&std::env::args().collect::<Vec<_>>());
    builder
        .plugin(tauri_plugin_dialog::init())
        .manage(Registry::default())
        .manage(LastExport::default())
        .manage(OpenedFile(Mutex::new(opened)))
        .invoke_handler(tauri::generate_handler![
            list_sessions,
            search_sessions,
            changed_files,
            edited_files,
            read_file_story,
            read_file_version,
            save_file_version,
            explorer_menu,
            set_explorer_menu,
            take_opened_file,
            read_usage,
            read_conversation,
            read_tool_details,
            read_agent,
            resume_session,
            prepare_handover,
            hand_over,
            open_folder,
            read_labels,
            update_labels,
            export_session,
            export_all,
            show_export,
            update_archive,
            archive_status,
            set_daily_archive,
            open_archive_folder,
            agent_access,
            set_agent_access,
            connect_agent
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
