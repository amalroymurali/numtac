//! The Tauri command surface.
//!
//! Each command here is mirrored by a typed wrapper in `src/lib/api.ts`.
//! Contracts are documented in `docs/commands.md`.

use std::path::Path;

use serde::Serialize;
use tauri::State;

use crate::chapter_index::{self, StudyIndex};
use crate::error::AppResult;
use crate::fs_guard::{self, StageFile};
use crate::preview_server::{self, PlotEntry, PreviewInfo, PreviewServer};

/// Validates a study root and returns its chapter index.
///
/// Read-only: this command never creates, renames or deletes anything.
#[tauri::command]
pub fn open_study(path: String) -> AppResult<StudyIndex> {
    chapter_index::open_study(&path)
}

/// Reads one of the six stage files of a chapter. Read-only.
#[tauri::command]
pub fn read_stage_file(chapter_path: String, stage: String) -> AppResult<StageFile> {
    fs_guard::read_stage_file(Path::new(&chapter_path), &stage)
}

/// Starts the loopback plot server for a study root. Idempotent per root.
#[tauri::command]
pub async fn start_preview_server(
    server: State<'_, PreviewServer>,
    root: String,
) -> AppResult<PreviewInfo> {
    server.start(Path::new(&root)).await
}

#[tauri::command]
pub fn stop_preview_server(server: State<'_, PreviewServer>) -> AppResult<()> {
    server.stop()
}

/// Lists the files under a chapter's `plots/` folder.
#[tauri::command]
pub fn list_plots(chapter_path: String) -> AppResult<Vec<PlotEntry>> {
    preview_server::list_plots(Path::new(&chapter_path))
}

/// Study root passed on the command line (`NumTacStudio.app --args <root>`).
///
/// Lets a study be opened from the terminal or a Finder alias without going
/// through the folder picker. Returns the first non-flag argument.
#[tauri::command]
pub fn initial_study() -> Option<String> {
    std::env::args().skip(1).find(|arg| !arg.starts_with('-'))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    /// Closed-schema revision this build enforces.
    pub schema_version: String,
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        name: "NumTacStudio".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        schema_version: "1".to_string(),
    }
}
