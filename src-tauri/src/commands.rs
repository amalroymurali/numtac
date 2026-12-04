//! The Tauri command surface.
//!
//! Each command here is mirrored by a typed wrapper in `src/lib/api.ts`.
//! Contracts are documented in `docs/commands.md`.

use std::path::Path;

use serde::Serialize;
use tauri::State;

use crate::agent_bridge::{self, AgentRun};
use crate::agent_runner::{self, RunRecord};
use crate::chapter_index::{self, StudyIndex};
use crate::error::{AppError, AppResult};
use crate::fs_guard::{self, StageFile};
use crate::preview_server::{self, PlotEntry, PreviewInfo, PreviewServer};
use crate::provenance::{self, ProvenanceReport};
use crate::ssh_bridge::{self, JobSubmission};
use crate::workbench_log::{self, AppendResult, Decision};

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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveOutcome {
    pub file: StageFile,
    /// Present when the saved stage is `results`: provenance was re-validated
    /// as part of the save (Instruction Set §1.3).
    pub provenance: Option<ProvenanceReport>,
}

/// Writes one of the six stage files byte for byte.
///
/// Refuses `workbench.qmd` (append-only), a chapter that violates the closed
/// schema, and a stale `expected_fingerprint` (the file changed on disk).
#[tauri::command]
pub fn save_stage_file(
    chapter_path: String,
    stage: String,
    text: String,
    expected_fingerprint: String,
) -> AppResult<SaveOutcome> {
    let file = fs_guard::save_stage_file(
        Path::new(&chapter_path),
        &stage,
        &text,
        &expected_fingerprint,
    )?;

    let provenance = if stage == "results" {
        Some(provenance::check_text(Path::new(&chapter_path), &text))
    } else {
        None
    };

    Ok(SaveOutcome { file, provenance })
}

/// Re-validates figure provenance in a chapter's `results.qmd`.
#[tauri::command]
pub fn check_provenance(chapter_path: String) -> AppResult<ProvenanceReport> {
    provenance::check(Path::new(&chapter_path))
}

/// Parses the decision blocks of a chapter's workbench log.
#[tauri::command]
pub fn list_decisions(chapter_path: String) -> AppResult<Vec<Decision>> {
    workbench_log::list_decisions(Path::new(&chapter_path))
}

/// Appends a signed status transition for a decision.
#[tauri::command]
pub fn decide(
    chapter_path: String,
    decision_id: String,
    status: String,
) -> AppResult<Decision> {
    workbench_log::transition(Path::new(&chapter_path), &decision_id, &status)
}

/// Runs a signed decision's command inside the chapter and logs the result.
///
/// `async` so a long-running child never blocks the UI event loop.
#[tauri::command(async)]
pub fn run_decision(chapter_path: String, decision_id: String) -> AppResult<RunRecord> {
    let chapter = Path::new(&chapter_path);
    let decision = find_decision(chapter, &decision_id)?;
    agent_runner::run(chapter, &decision)
}

/// Hands a signed decision to the local coding agent and logs every tool call.
///
/// The agent receives the six chapter documents and works inside the chapter.
#[tauri::command(async)]
pub fn run_agent(
    chapter_path: String,
    decision_id: String,
    task: Option<String>,
) -> AppResult<AgentRun> {
    let chapter = Path::new(&chapter_path);
    let decision = find_decision(chapter, &decision_id)?;
    agent_bridge::run(chapter, &decision, task)
}

/// Asks the agent for a snippet at the cursor, without touching any file.
///
/// The signed decision is appended first; the snippet is returned to the editor
/// and only reaches disk when the scientist saves.
#[tauri::command(async)]
pub fn agent_insert(
    chapter_path: String,
    stage: String,
    instruction: String,
    document: String,
    agent: Option<String>,
    model: Option<String>,
) -> AppResult<AgentInsert> {
    let chapter = Path::new(&chapter_path);

    if stage == "workbench" || !fs_guard::CHAPTER_FILES.contains(&format!("{stage}.qmd").as_str()) {
        return Err(AppError::new(
            "badStage",
            format!("cannot insert into {stage}.qmd; pick one of the five prose stages"),
        ));
    }
    if instruction.trim().is_empty() {
        return Err(AppError::new(
            "emptyTask",
            "write an instruction for the agent first",
        ));
    }

    let agent = agent
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "opencode".to_string());
    let model = model
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());

    let parameters = serde_json::json!({
        "agent": agent,
        "model": model,
        "mode": "insert",
        "stage": stage,
        "task": instruction.trim(),
        "timeout_seconds": 300,
    })
    .to_string();

    let action = format!("Insert into {stage}: {}", instruction.trim());
    let decision = workbench_log::sign_new(chapter, &action, &parameters)?;
    let id = decision.id.clone().unwrap_or_default();

    match agent_bridge::insert(chapter, &decision, &stage, &document) {
        Ok((run, insertion)) => Ok(AgentInsert {
            decision,
            run,
            insertion,
        }),
        Err(err) => Err(AppError::new(
            err.code,
            format!(
                "decision {id} was signed, but the insertion failed: {}",
                err.message
            ),
        )),
    }
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInsert {
    pub decision: Decision,
    pub run: AgentRun,
    pub insertion: String,
}

/// One click from the agent composer: sign a decision, then run the agent.
///
/// The signed block is written first, so the audit log always contains the
/// authorisation even when the agent then fails to start.
#[tauri::command(async)]
pub fn dispatch_agent(
    chapter_path: String,
    task: String,
    agent: Option<String>,
    model: Option<String>,
) -> AppResult<AgentDispatch> {
    let chapter = Path::new(&chapter_path);
    let task = task.trim();
    if task.is_empty() {
        return Err(AppError::new("emptyTask", "write a task for the agent first"));
    }

    let agent = agent
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "opencode".to_string());
    let model = model
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());

    let parameters = serde_json::json!({
        "agent": agent,
        "model": model,
        "task": task,
        "timeout_seconds": 900,
    })
    .to_string();

    let decision = workbench_log::sign_new(chapter, task, &parameters)?;
    let id = decision.id.clone().unwrap_or_default();

    match agent_bridge::run(chapter, &decision, None) {
        Ok(run) => Ok(AgentDispatch { decision, run }),
        Err(err) => Err(AppError::new(
            err.code,
            format!("decision {id} was signed, but the agent failed: {}", err.message),
        )),
    }
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDispatch {
    pub decision: Decision,
    pub run: AgentRun,
}

/// Submits a signed decision's script over SSH and logs the job id.
#[tauri::command]
pub fn submit_job(chapter_path: String, decision_id: String) -> AppResult<JobSubmission> {
    let chapter = Path::new(&chapter_path);
    let decision = find_decision(chapter, &decision_id)?;
    ssh_bridge::submit(chapter, &decision)
}

fn find_decision(chapter: &Path, decision_id: &str) -> AppResult<Decision> {
    workbench_log::list_decisions(chapter)?
        .into_iter()
        .find(|decision| decision.id.as_deref() == Some(decision_id))
        .ok_or_else(|| {
            AppError::new("unknownDecision", format!("no decision with id {decision_id}"))
        })
}

/// Appends one entry at the end of `workbench.qmd`; never rewrites history.
#[tauri::command]
pub fn append_workbench_entry(
    chapter_path: String,
    markdown: String,
) -> AppResult<AppendResult> {
    workbench_log::append(Path::new(&chapter_path), &markdown)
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
