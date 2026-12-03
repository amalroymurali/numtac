//! NumTacStudio — a local macOS studio for Quarto-based computational studies.
//!
//! Instruction Set §5 module map:
//!   fs_guard      — closed chapter schema (implemented, read side)
//!   chapter_index — study discovery and validation (implemented)
//!   workbench_log — append-only decision log (phase 2)
//!   provenance    — figure → plot → data validation (phase 3)
//!   preview_server — local HTTP server for plots (phase 1)
//!   ssh_bridge    — job submission and polling (phase 4)
//!   agent_runner  — gated agent subprocesses (phase 4)
//!   watcher       — debounced filesystem events (phase 1)

pub mod chapter_index;
pub mod fs_guard;
mod commands;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::open_study,
            commands::app_info
        ])
        .run(tauri::generate_context!())
        .expect("error while running NumTacStudio");
}
