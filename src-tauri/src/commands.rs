//! The Tauri command surface.
//!
//! Each command here is mirrored by a typed wrapper in `src/lib/api.ts`.
//! Contracts are documented in `docs/commands.md`.

use std::path::Path;

use serde::Serialize;
use tauri::State;

use crate::agent_bridge::{self, AgentRun};
use crate::agent_live::{self, AgentLiveState, AgentRunView};
use crate::agent_runner::{self, RunRecord};
use crate::billboard::{self, BillboardView, CardDraft, CardProposalResult, CardRetireResult, CardRow};
use crate::chapter_index::{self, ChapterEntry, StudyIndex};
use crate::error::{AppError, AppResult};
use crate::fs_guard::{self, StageFile};
use crate::opencode_web::{self, ChatSession, LastReply, OpenCodeWebState};
use crate::present::{
    self, PresentBuild, PresentDeck, PresentFull, PresentSlidePreview, PresentSource,
};
use crate::insert_live::{InsertState, InsertView};
use crate::present_live::{self, PresentChat, PresentLiveState, PresentRunView};
use crate::preview_server::{self, PlotArtifact, PlotDimensions, PlotEntry, PreviewInfo, PreviewServer};
use crate::provenance::{self, ProvenanceReport};
use crate::ssh_bridge::{self, JobState, JobSubmission};
use crate::decision_log::{self, Decision};

/// Validates a study root and returns its chapter index.
///
/// Read-only: this command never creates, renames or deletes anything.
#[tauri::command]
pub fn open_study(path: String) -> AppResult<StudyIndex> {
    chapter_index::open_study(&path)
}

/// Creates a new chapter folder with the closed-schema scaffold under the
/// study root. `folder` defaults to the next free `chapter-NN`.
#[tauri::command]
pub fn create_chapter(
    root: String,
    folder: Option<String>,
    title: Option<String>,
) -> AppResult<ChapterEntry> {
    chapter_index::create_chapter(&root, folder.as_deref(), title.as_deref())
}

/// Starts a live Agent-at-cursor insertion; the popover polls `insert_run`.
#[tauri::command(async)]
pub async fn insert_start(
    state: State<'_, InsertState>,
    chapter_path: String,
    stage: String,
    instruction: String,
    document: String,
) -> AppResult<InsertView> {
    state.start(Path::new(&chapter_path), &stage, &instruction, &document)
}

/// The live insertion for one chapter, or an idle view.
#[tauri::command]
pub fn insert_run(state: State<'_, InsertState>, chapter_path: String) -> InsertView {
    state.view(Path::new(&chapter_path))
}

/// Interrupts the live insertion; the buffer is left untouched.
#[tauri::command(async)]
pub async fn insert_cancel(
    state: State<'_, InsertState>,
    chapter_path: String,
) -> AppResult<bool> {
    state.cancel(Path::new(&chapter_path)).await
}

/// Reads one of the seven text stage files of a chapter. Read-only.
#[tauri::command]
pub fn read_stage_file(chapter_path: String, stage: String) -> AppResult<StageFile> {
    fs_guard::read_stage_file(Path::new(&chapter_path), &stage)
}

#[tauri::command]
pub fn billboard_read(chapter_path: String) -> AppResult<BillboardView> {
    billboard::read_view(Path::new(&chapter_path))
}

#[tauri::command]
pub fn billboard_add_card(
    chapter_path: String,
    section: String,
    title: String,
    rows: Vec<CardRow>,
    source: Option<String>,
) -> AppResult<BillboardView> {
    let chapter = Path::new(&chapter_path);
    billboard::add_card(chapter, &section, &title, &rows, source.as_deref())?;
    billboard::read_view(chapter)
}

#[tauri::command]
pub fn billboard_update_card(
    chapter_path: String,
    title: String,
    rows: Vec<CardRow>,
    revise: bool,
    new_title: Option<String>,
) -> AppResult<BillboardView> {
    let chapter = Path::new(&chapter_path);
    billboard::update_card_with_title(chapter, &title, new_title.as_deref(), &rows, revise)?;
    billboard::read_view(chapter)
}

#[tauri::command]
pub fn billboard_remove_card(chapter_path: String, title: String) -> AppResult<BillboardView> {
    let chapter = Path::new(&chapter_path);
    billboard::remove_card(chapter, &title)?;
    billboard::read_view(chapter)
}

#[tauri::command]
pub fn billboard_restore_card(chapter_path: String, title: String) -> AppResult<BillboardView> {
    let chapter = Path::new(&chapter_path);
    billboard::restore_card(chapter, &title)?;
    billboard::read_view(chapter)
}

#[tauri::command]
pub fn billboard_move_card(
    chapter_path: String,
    title: String,
    section: String,
    index: usize,
) -> AppResult<BillboardView> {
    let chapter = Path::new(&chapter_path);
    billboard::move_card(chapter, &title, &section, index)?;
    billboard::read_view(chapter)
}

#[tauri::command]
pub fn billboard_move_section(
    chapter_path: String,
    title: String,
    index: usize,
) -> AppResult<BillboardView> {
    let chapter = Path::new(&chapter_path);
    billboard::move_section(chapter, &title, index)?;
    billboard::read_view(chapter)
}

/// Scans a card for blocking conflicts before signing: deterministic prose
/// checks plus a read-only agent scan of `code/` for semantic conflicts.
#[tauri::command(async)]
pub async fn billboard_check_sign(
    chapter_path: String,
    title: String,
) -> AppResult<crate::billboard::CardConflictReport> {
    let chapter = std::path::PathBuf::from(chapter_path);
    tauri::async_runtime::spawn_blocking(move || {
        let path = chapter.as_path();
        let (title_text, rows) = billboard::sign_check_card(path, &title)?;
        let prose = crate::mandates::scan_stage_conflicts_blocking(path, &title_text, &rows);
        let code = crate::agent_bridge::scan_code_conflicts(path, &title_text, &rows)?;
        Ok(billboard::build_conflict_report(
            path,
            &title_text,
            rows,
            prose,
            code,
        ))
    })
    .await
    .map_err(|err| AppError::new("cardJoin", format!("the conflict scan failed: {err}")))?
}

#[tauri::command]
pub fn billboard_propose_sign(
    chapter_path: String,
    title: String,
) -> AppResult<CardProposalResult> {
    billboard::propose_sign(Path::new(&chapter_path), &title)
}

#[tauri::command]
pub fn billboard_propose_retire(
    chapter_path: String,
    title: String,
) -> AppResult<CardRetireResult> {
    billboard::propose_retire(Path::new(&chapter_path), &title)
}

#[tauri::command(async)]
pub async fn billboard_generate_card(
    chapter_path: String,
    stage: String,
    selection: String,
    before: String,
    after: String,
) -> AppResult<CardDraft> {
    let chapter = std::path::PathBuf::from(chapter_path);
    tauri::async_runtime::spawn_blocking(move || {
        agent_bridge::generate_billboard_card(&chapter, &stage, &selection, &before, &after)
    })
    .await
    .map_err(|err| AppError::new("cardJoin", format!("the card task failed: {err}")))?
}

#[tauri::command]
pub fn billboard_mandates(chapter_path: String) -> AppResult<Vec<crate::mandates::Mandate>> {
    crate::mandates::active_mandates(Path::new(&chapter_path))
}

/// The chapter's blocks, collapsed to the latest per id and restored to file
/// order. The index is a step function of the log, so file position — not a
/// parsed date — is the sequence.
fn parameter_blocks(chapter: &Path) -> AppResult<Vec<Decision>> {
    let file = fs_guard::read_stage_file(chapter, "decisions")?;
    let mut blocks = decision_log::summarise(decision_log::parse_decisions(&file.text));
    blocks.sort_by_key(|block| block.line);
    Ok(blocks)
}

/// Every parameter name the log or the cache already uses, so the agent reuses
/// one instead of inventing a synonym.
fn known_parameter_names(
    blocks: &[Decision],
    cache: &crate::param_index::IndexCache,
) -> Vec<String> {
    let mut names = std::collections::BTreeSet::new();
    for block in blocks {
        for pair in &block.values {
            names.insert(pair.name.clone());
        }
    }
    for entry in cache.blocks.values() {
        for pair in &entry.values {
            names.insert(pair.name.clone());
        }
    }
    names.into_iter().collect()
}

/// Indexes every parameter of a chapter's decision table: the value in force,
/// its history, the pending opinions and the links between histories.
///
/// A block's own `### Values` wins; otherwise the cached agent inference is
/// used, marked as inferred. Read-only.
#[tauri::command]
pub fn parameter_index(chapter_path: String) -> AppResult<decision_log::ParameterIndex> {
    let chapter = Path::new(&chapter_path);
    let blocks = parameter_blocks(chapter)?;
    let inferred = crate::param_index::merge(&blocks, &crate::param_index::load(chapter));
    Ok(decision_log::parameter_index(&blocks, &inferred))
}

/// How much of the table the index covers, without running anything.
#[tauri::command]
pub fn parameter_index_status(
    chapter_path: String,
) -> AppResult<crate::param_index::IndexStatus> {
    let chapter = Path::new(&chapter_path);
    let blocks = parameter_blocks(chapter)?;
    Ok(crate::param_index::status(
        &blocks,
        &crate::param_index::load(chapter),
    ))
}

/// Asks the index agent about every block that is new or changed, caches the
/// answer, and returns the new coverage. Explicit: nothing spends a model call
/// until this command is invoked.
#[tauri::command(async)]
pub async fn index_parameters(
    chapter_path: String,
) -> AppResult<crate::param_index::IndexStatus> {
    let chapter = std::path::PathBuf::from(&chapter_path);
    let blocks = parameter_blocks(&chapter)?;
    let cache = crate::param_index::load(&chapter);
    let todo = crate::param_index::pending(&blocks, &cache);
    if todo.is_empty() {
        return Ok(crate::param_index::status(&blocks, &cache));
    }
    let known = known_parameter_names(&blocks, &cache);
    let task_chapter = chapter.clone();
    let inferred = tauri::async_runtime::spawn_blocking(move || {
        agent_bridge::infer_parameters(&task_chapter, &todo, &known)
    })
    .await
    .map_err(|err| AppError::new("indexJoin", format!("the index task failed: {err}")))??;
    crate::param_index::store(&chapter, &blocks, &inferred)
}

/// Replaces a decision's text by deleting its blocks and appending one fresh
/// unsigned `PROPOSED` block with the same id. Execution is the only lock.
#[tauri::command]
pub fn edit_decision(
    chapter_path: String,
    id: String,
    action: String,
    parameters: String,
    what: String,
    why: String,
    details: String,
    values: Vec<decision_log::ValuePair>,
) -> AppResult<Decision> {
    decision_log::edit_decision_full(
        Path::new(&chapter_path),
        &id,
        &action,
        &parameters,
        &what,
        &why,
        &details,
        &values,
    )
}

/// Appends one unsigned `[web edit]` block for a direct write the shared
/// OpenCode pane made to a prose stage file.
#[tauri::command]
pub fn audit_web_edit(
    chapter_path: String,
    stage: String,
    session: String,
    before: String,
    after: String,
) -> AppResult<crate::web_edit_audit::WebEditAudit> {
    crate::web_edit_audit::audit_web_edit(Path::new(&chapter_path), &stage, &session, &before, &after)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveOutcome {
    pub file: StageFile,
    /// Present when the saved stage is `results`: provenance was re-validated
    /// as part of the save (Instruction Set §1.3).
    pub provenance: Option<ProvenanceReport>,
}

/// Writes one of the seven text stage files byte for byte.
///
/// Refuses `decisions.qmd` (append-only), a chapter that violates the closed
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

/// Parses the decision and surprise blocks of a chapter.
#[tauri::command]
pub fn list_decisions(chapter_path: String) -> AppResult<Vec<Decision>> {
    decision_log::list_decisions(Path::new(&chapter_path))
}

/// Every block of the decisions log, for the graph. Read-only.
#[tauri::command]
pub fn list_decision_blocks(chapter_path: String) -> AppResult<Vec<Decision>> {
    decision_log::list_blocks(Path::new(&chapter_path))
}

/// Appends a signed status transition for a decision.
#[tauri::command]
pub fn decide(
    chapter_path: String,
    decision_id: String,
    status: String,
) -> AppResult<Decision> {
    decision_log::transition(Path::new(&chapter_path), &decision_id, &status)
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
/// The agent receives the chapter documents and works inside the chapter.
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

/// Starts the Execute queue in the live console. The command returns the first
/// snapshot immediately; the frontend polls `agent_run_view` while it works.
#[tauri::command(async)]
pub async fn start_agent_queue(
    state: State<'_, AgentLiveState>,
    chapter_path: String,
    decision_ids: Vec<String>,
) -> AppResult<AgentRunView> {
    let chapter = Path::new(&chapter_path);
    let all = decision_log::list_decisions(chapter)?;
    let mut decisions = Vec::with_capacity(decision_ids.len());
    for id in decision_ids {
        let decision = all
            .iter()
            .find(|decision| decision.id.as_deref() == Some(id.as_str()))
            .cloned()
            .ok_or_else(|| {
                AppError::new("unknownDecision", format!("no decision with id {id}"))
            })?;
        if decision.status != "SIGNED" || !decision.verified {
            return Err(AppError::new(
                "notSigned",
                format!("decision {id} is not a verified SIGNED decision"),
            ));
        }
        decisions.push(decision);
    }
    agent_live::start(&state, chapter, decisions)
}

/// The Execute console's polling endpoint: phases, reasoning, tool calls,
/// streamed stderr and the conversation.
#[tauri::command]
pub fn agent_run_view(
    state: State<'_, AgentLiveState>,
    chapter_path: String,
) -> AgentRunView {
    state.view(Path::new(&chapter_path))
}

/// Stops the active Execute queue or build chat.
#[tauri::command(async)]
pub async fn cancel_agent_run(
    state: State<'_, AgentLiveState>,
    chapter_path: String,
) -> AppResult<bool> {
    state.cancel(Path::new(&chapter_path)).await
}

/// Signs a follow-up message and sends it to the build agent's session.
#[tauri::command(async)]
pub async fn agent_chat(
    state: State<'_, AgentLiveState>,
    chapter_path: String,
    message: String,
) -> AppResult<AgentRunView> {
    let chapter = Path::new(&chapter_path);
    let text = message.trim();
    if text.is_empty() {
        return Err(AppError::new("emptyMessage", "write a message first"));
    }
    let session = state.session_id(chapter).ok_or_else(|| {
        AppError::new(
            "noAgentSession",
            "the build agent has no session to continue; run Execute first",
        )
    })?;

    let parameters = serde_json::json!({
        "agent": "opencode",
        "mode": "agent-chat",
        "session": session,
        "task": text,
    })
    .to_string();
    let action = format!(
        "Build chat: {}",
        text.replace(['\n', '\r'], " ")
            .chars()
            .take(120)
            .collect::<String>()
    );
    let decision = decision_log::sign_new(chapter, "decision", &action, &parameters)?;
    let id = decision.id.clone().unwrap_or_default();

    match agent_live::start_chat(&state, chapter, &decision, text) {
        Ok(view) => Ok(view),
        Err(err) => Err(AppError::new(
            err.code,
            format!(
                "decision {id} was signed, but the build chat could not start: {}",
                err.message
            ),
        )),
    }
}

/// Signs and appends a user-authored surprise or decision.
#[tauri::command]
pub fn add_entry(chapter_path: String, kind: String, text: String) -> AppResult<Decision> {
    decision_log::sign_new(Path::new(&chapter_path), &kind, text.trim(), "{}")
}

/// Appends an unsigned proposal; the row's Sign button calls `decide`.
#[tauri::command]
pub fn propose_entry(
    chapter_path: String,
    kind: String,
    what: String,
    why: String,
    action: String,
    parameters: String,
    details: String,
    values: Vec<decision_log::ValuePair>,
) -> AppResult<Decision> {
    let action = if action.trim().is_empty() {
        what.clone()
    } else {
        action
    };
    let parameters = if parameters.trim().is_empty() {
        "{}".to_string()
    } else {
        parameters
    };
    decision_log::propose_full(
        Path::new(&chapter_path),
        &kind,
        action.trim(),
        parameters.trim(),
        what.trim(),
        why.trim(),
        details.trim(),
        &values,
    )
}

/// Deletes an unsigned proposal. A signed or executed entry is refused.
#[tauri::command]
pub fn delete_entry(chapter_path: String, decision_id: String) -> AppResult<Decision> {
    decision_log::delete_unsigned(Path::new(&chapter_path), &decision_id)
}

/// Reads the post-execute records (agent, run, chat, job) from the log.
#[tauri::command]
pub fn list_executions(
    chapter_path: String,
) -> AppResult<Vec<decision_log::ExecutionEntry>> {
    decision_log::list_executions(Path::new(&chapter_path))
}

/// Asks the agent for a one-line surprise/decision draft. Nothing is signed
/// until the scientist presses Sign & add in the composer.
#[tauri::command(async)]
pub fn draft_entry(
    chapter_path: String,
    kind: String,
    instruction: String,
    agent: Option<String>,
    model: Option<String>,
) -> AppResult<AgentDraft> {
    let chapter = Path::new(&chapter_path);
    let kind = kind.trim().to_ascii_lowercase();
    if kind != "surprise" && kind != "decision" {
        return Err(AppError::new(
            "unknownKind",
            format!("a block is a decision or a surprise, not {kind:?}"),
        ));
    }
    if instruction.trim().is_empty() {
        return Err(AppError::new(
            "emptyTask",
            "write an instruction for the draft first",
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
        "mode": "draft",
        "kind": kind,
        "task": instruction.trim(),
        "timeout_seconds": 300,
    })
    .to_string();

    let action = format!("Draft a {kind}: {}", instruction.trim());
    let decision = decision_log::sign_new(chapter, "decision", &action, &parameters)?;
    let id = decision.id.clone().unwrap_or_default();

    match agent_bridge::draft(chapter, &decision, &kind, &instruction) {
        Ok((run, text)) => Ok(AgentDraft {
            decision,
            run,
            text,
        }),
        Err(err) => Err(AppError::new(
            err.code,
            format!("decision {id} was signed, but the draft failed: {}", err.message),
        )),
    }
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDraft {
    pub decision: Decision,
    pub run: AgentRun,
    pub text: String,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatReply {
    /// The signed block that authorised this turn.
    pub decision: Decision,
    pub run: AgentRun,
    pub session_id: String,
}

/// Runs one read-only chat turn under a signed decision.
///
/// The ScratchPad chat never writes the chapter: it runs OpenCode's `plan`
/// agent and the chapter tree is verified unchanged before the turn is logged.
/// The build agent, which may write, is only reachable from the Decisions panel.
#[tauri::command(async)]
pub fn chat_send(
    chapter_path: String,
    message: String,
    session_id: Option<String>,
    model: Option<String>,
) -> AppResult<ChatReply> {
    let chapter = Path::new(&chapter_path);
    let message = message.trim();
    if message.is_empty() {
        return Err(AppError::new("emptyMessage", "write a message first"));
    }

    let model = model
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let session_id = session_id
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());

    let parameters = serde_json::json!({
        "agent": "opencode",
        "model": model.clone(),
        "mode": "chat-readonly",
        "read_only": true,
        "session": session_id.clone(),
        "task": message,
        "timeout_seconds": 900,
    })
    .to_string();

    let action = format!("Chat (read-only): {message}");
    let decision = decision_log::sign_new(chapter, "decision", &action, &parameters)?;
    let id = decision.id.clone().unwrap_or_default();

    match agent_bridge::chat(chapter, &decision, session_id.as_deref(), message) {
        Ok((run, session)) => Ok(ChatReply {
            decision,
            run,
            session_id: session,
        }),
        Err(err) => Err(AppError::new(
            err.code,
            format!("decision {id} was signed, but the chat run failed: {}", err.message),
        )),
    }
}

/// Reads the chat turns back out of the chapter's decisions log.
#[tauri::command]
pub fn chat_history(chapter_path: String) -> AppResult<agent_bridge::ChatHistory> {
    agent_bridge::history(Path::new(&chapter_path))
}

/// Opens the read-only OpenCode web chat for a ScratchPad, creating it on the
/// first call. `fresh` starts a new conversation instead of reusing the one
/// whose title matches.
#[tauri::command]
pub async fn opencode_chat_url(
    state: State<'_, OpenCodeWebState>,
    title: String,
    directory: Option<String>,
    fresh: Option<bool>,
    profile: Option<String>,
) -> AppResult<ChatSession> {
    let profile = profile
        .as_deref()
        .map(opencode_web::ChatProfile::parse)
        .transpose()?
        .unwrap_or(opencode_web::ChatProfile::ReadOnly);
    opencode_web::chat_session(
        &state,
        &title,
        directory.as_deref(),
        fresh.unwrap_or(false),
        profile,
    )
    .await
}

/// Newest assistant reply in one OpenCode chat session, for the ScratchPad's
/// "Add to ScratchPad" and "Make decision" actions.
#[tauri::command]
pub async fn opencode_last_reply(
    state: State<'_, OpenCodeWebState>,
    session_id: String,
) -> AppResult<Option<LastReply>> {
    opencode_web::last_reply(&state, &session_id).await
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

    if stage == "decisions"
        || stage == "scratchpad"
        || fs_guard::stage_file_name(&stage).is_none()
    {
        return Err(AppError::new(
            "badStage",
            format!("cannot insert into {stage}; the ScratchPad is read-only"),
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
    let decision = decision_log::sign_new(chapter, "decision", &action, &parameters)?;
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

/// Builds the Present deck from `present.qmd` and streams the run into the
/// console state. The model returns a JSON deck; `present` validates it and
/// writes `present-master.qmd` plus `present-slides-N.qmd` under
/// `_site/<chapter>/`. Nothing in the chapter root is touched.
#[tauri::command(async)]
pub async fn build_present(
    state: State<'_, PresentLiveState>,
    chapter_path: String,
) -> AppResult<PresentBuild> {
    let chapter = Path::new(&chapter_path);
    let parameters = serde_json::json!({
        "agent": "opencode",
        "mode": "present",
        "task": "Build the Present deck from present.qmd",
        "timeout_seconds": 300,
    })
    .to_string();

    let decision =
        decision_log::sign_new(chapter, "decision", "Build the Present deck", &parameters)?;
    let id = decision.id.clone().unwrap_or_default();

    match present_live::build(&state, chapter, &decision).await {
        Ok(result) => Ok(result),
        Err(err) => Err(AppError::new(
            err.code,
            format!(
                "decision {id} was signed, but the Present build failed: {}",
                err.message
            ),
        )),
    }
}

/// Loads the last generated Present deck without calling the model.
#[tauri::command]
pub fn load_present(chapter_path: String) -> AppResult<Option<PresentDeck>> {
    present::load(Path::new(&chapter_path))
}

/// Checks `present-master.qmd` with the model, then renders the real
/// Reveal.js deck with Quarto (`--no-execute`).
#[tauri::command(async)]
pub async fn render_present_full(
    state: State<'_, PresentLiveState>,
    chapter_path: String,
) -> AppResult<PresentFull> {
    let chapter = Path::new(&chapter_path);
    let parameters = serde_json::json!({
        "agent": "opencode",
        "mode": "present-full",
        "task": "Check the Present master and render the full deck",
        "timeout_seconds": 300,
    })
    .to_string();

    // Rendering is not a decision: sign an unlogged authorisation so the
    // master check can reach the agent, but keep the Decisions panel clean.
    let decision = decision_log::sign_unlogged(
        chapter,
        "decision",
        "Render the full Present deck",
        &parameters,
    )?;

    present_live::render_full(&state, chapter, &decision)
        .await
        .map_err(|err| {
            AppError::new(
                err.code,
                format!("the full Present render failed: {}", err.message),
            )
        })
}

/// Renders one generated slide with Quarto for the real slide preview.
#[tauri::command(async)]
pub async fn render_present_slide(
    chapter_path: String,
    slide_index: usize,
) -> AppResult<PresentSlidePreview> {
    let chapter = Path::new(&chapter_path).to_path_buf();
    tokio::task::spawn_blocking(move || present::render_slide_preview(&chapter, slide_index))
        .await
        .map_err(|err| {
            AppError::new(
                "presentPreview",
                format!("the slide preview task stopped: {err}"),
            )
        })?
}

/// Loads the generated source qmds exposed in the Present editor's Source tab.
#[tauri::command]
pub fn load_present_source(chapter_path: String) -> AppResult<Option<PresentSource>> {
    present::load_source(Path::new(&chapter_path))
}

/// Saves one Source-tab view back into the single presentation qmd.
#[tauri::command(async)]
pub async fn save_present_source(
    chapter_path: String,
    id: String,
    text: String,
) -> AppResult<PresentDeck> {
    let chapter = Path::new(&chapter_path).to_path_buf();
    tokio::task::spawn_blocking(move || present::save_source(&chapter, &id, &text))
        .await
        .map_err(|err| AppError::new("io", format!("the source save task stopped: {err}")))?
}

/// Enables or disables one generated slide for Render-Full.
#[tauri::command(async)]
pub async fn set_present_slide_render(
    chapter_path: String,
    slide_file: String,
    render: bool,
) -> AppResult<PresentDeck> {
    let chapter = Path::new(&chapter_path).to_path_buf();
    tokio::task::spawn_blocking(move || present::set_slide_render(&chapter, &slide_file, render))
        .await
        .map_err(|err| {
            AppError::new("io", format!("the slide toggle task stopped: {err}"))
        })?
}

/// The Present console's polling endpoint: phases, reasoning, tool calls,
/// chat turns and the live deck.
#[tauri::command]
pub fn present_run(
    state: State<'_, PresentLiveState>,
    chapter_path: String,
) -> PresentRunView {
    state.view(Path::new(&chapter_path))
}

/// Stops the active Present build, master check or Quarto render.
#[tauri::command(async)]
pub async fn cancel_present_run(
    state: State<'_, PresentLiveState>,
    chapter_path: String,
) -> AppResult<bool> {
    state.cancel(Path::new(&chapter_path)).await
}

/// Sends a follow-up message to the Present build session. A JSON answer
/// replaces the deck; a prose answer is a normal chat reply.
#[tauri::command(async)]
pub async fn present_chat(
    state: State<'_, PresentLiveState>,
    chapter_path: String,
    message: String,
) -> AppResult<PresentChat> {
    let chapter = Path::new(&chapter_path);
    let text = message.trim().to_string();
    let parameters = serde_json::json!({
        "agent": "opencode",
        "mode": "present-chat",
        "task": text,
        "timeout_seconds": 300,
    })
    .to_string();
    let action = format!(
        "Present chat: {}",
        text.replace(['\n', '\r'], " ")
            .chars()
            .take(120)
            .collect::<String>()
    );

    let decision = decision_log::sign_new(chapter, "decision", &action, &parameters)?;
    let id = decision.id.clone().unwrap_or_default();

    match present_live::chat(&state, chapter, &decision, &text).await {
        Ok(result) => Ok(result),
        Err(err) => Err(AppError::new(
            err.code,
            format!(
                "decision {id} was signed, but the Present chat failed: {}",
                err.message
            ),
        )),
    }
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

    let decision = decision_log::sign_new(chapter, "decision", task, &parameters)?;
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

/// Records that a signed decision's work is done, without changing its status.
#[tauri::command]
pub fn complete_decision(
    chapter_path: String,
    id: String,
    note: String,
) -> AppResult<Decision> {
    decision_log::complete(Path::new(&chapter_path), &id, &note)
}

/// Submits a signed decision's script over SSH and logs the job id.
#[tauri::command]
pub fn submit_job(chapter_path: String, decision_id: String) -> AppResult<JobSubmission> {
    let chapter = Path::new(&chapter_path);
    let decision = find_decision(chapter, &decision_id)?;
    ssh_bridge::submit(chapter, &decision)
}

/// Pokes a submitted job: reads its Slurm state and appends a Job record.
#[tauri::command]
pub fn job_status(chapter_path: String, decision_id: String) -> AppResult<JobState> {
    let chapter = Path::new(&chapter_path);
    let decision = find_decision(chapter, &decision_id)?;
    ssh_bridge::status(chapter, &decision)
}

/// Records the ssh host for a submitted job so Poke can ask the cluster.
#[tauri::command]
pub fn job_set_host(
    chapter_path: String,
    decision_id: String,
    host: String,
) -> AppResult<()> {
    let chapter = Path::new(&chapter_path);
    let decision = find_decision(chapter, &decision_id)?;
    ssh_bridge::set_host(chapter, &decision, &host)
}

fn find_decision(chapter: &Path, decision_id: &str) -> AppResult<Decision> {
    decision_log::list_decisions(chapter)?
        .into_iter()
        .find(|decision| decision.id.as_deref() == Some(decision_id))
        .ok_or_else(|| {
            AppError::new("unknownDecision", format!("no decision with id {decision_id}"))
        })
}

/// Exports the rendered Present deck (or one slide) to PDF and opens it.
#[tauri::command]
pub fn present_export_pdf(
    chapter_path: String,
    slide: Option<String>,
    base_url: String,
) -> AppResult<String> {
    present::export_pdf(Path::new(&chapter_path), slide.as_deref(), &base_url)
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

/// Reveals one plot file in the OS file manager (Finder on macOS).
#[tauri::command]
pub fn reveal_plot(chapter_path: String, name: String) -> AppResult<String> {
    preview_server::reveal_plot(Path::new(&chapter_path), &name)
}

/// Reads the fixed page size declared by an HTML plot, when it has one.
#[tauri::command]
pub fn plot_dimensions(
    chapter_path: String,
    name: String,
) -> AppResult<Option<PlotDimensions>> {
    preview_server::plot_dimensions(Path::new(&chapter_path), &name)
}

/// Resolves one visual plot destination, falling back to publication.
#[tauri::command]
pub fn resolve_plot_artifact(
    chapter_path: String,
    name: String,
    destination: String,
) -> AppResult<PlotArtifact> {
    preview_server::resolve_plot_artifact(
        Path::new(&chapter_path),
        &name,
        &destination,
    )
}

/// Applies customized shortcuts to the native menu so old accelerators stop
/// firing and menu items show the scientist's current chords.
#[tauri::command]
pub fn set_menu_shortcuts(
    app: tauri::AppHandle,
    accelerators: std::collections::HashMap<String, Option<String>>,
) -> AppResult<()> {
    let menu = app
        .menu()
        .ok_or_else(|| AppError::new("noMenu", "the application menu is unavailable"))?;
    for (id, accelerator) in accelerators {
        let Some(item) = menu.get(id.as_str()) else {
            continue;
        };
        let Some(entry) = item.as_menuitem() else {
            continue;
        };
        entry
            .set_accelerator(accelerator.as_deref())
            .map_err(|err| {
                AppError::new(
                    "menuShortcut",
                    format!("cannot update the shortcut for {id}: {err}"),
                )
            })?;
    }
    Ok(())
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
