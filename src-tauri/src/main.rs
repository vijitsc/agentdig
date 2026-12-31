// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let has = |wanted: &str| std::env::args().any(|arg| arg == wanted);
    if has(agentdig_lib::ARCHIVE_ARG) {
        agentdig_lib::Registry::default().update_archive();
    } else if has(agentdig_lib::MCP_ARG) {
        agentdig_lib::serve_agents();
    } else {
        agentdig_lib::run()
    }
}
