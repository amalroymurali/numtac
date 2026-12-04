//! NumTacStudio — a local macOS studio for Quarto-based computational studies.
//!
//! Instruction Set §5 module map:
//!   fs_guard       — closed chapter schema, stage-file reads (implemented)
//!   chapter_index  — study discovery and validation (implemented)
//!   preview_server — loopback HTTP server for plots/ (implemented)
//!   workbench_log  — append-only decision log (implemented)
//!   provenance     — figure → plot → data validation (implemented)
//!   ssh_bridge     — job submission and polling (phase 4)
//!   agent_runner   — gated agent subprocesses (phase 4)
//!   watcher        — debounced filesystem events (phase 1, pending)

pub mod chapter_index;
pub mod error;
pub mod fs_guard;
pub mod preview_server;
pub mod provenance;
pub mod workbench_log;

mod commands;

use preview_server::PreviewServer;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(PreviewServer::default())
        .invoke_handler(tauri::generate_handler![
            commands::open_study,
            commands::save_stage_file,
            commands::read_stage_file,
            commands::start_preview_server,
            commands::stop_preview_server,
            commands::list_plots,
            commands::check_provenance,
            commands::list_decisions,
            commands::append_workbench_entry,
            commands::initial_study,
            commands::app_info
        ])
        .run(tauri::generate_context!())
        .expect("error while running NumTacStudio");
}
