//! The Tauri command surface.
//!
//! Each command here is mirrored by a typed wrapper in `src/lib/api.ts`.
//! Contracts are documented in `docs/commands.md`.

use serde::Serialize;

use crate::chapter_index::{self, StudyError, StudyIndex};

/// Validates a study root and returns its chapter index.
///
/// Read-only: this command never creates, renames or deletes anything.
#[tauri::command]
pub fn open_study(path: String) -> Result<StudyIndex, StudyError> {
    chapter_index::open_study(&path)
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
