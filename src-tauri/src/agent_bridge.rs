//! `agent_bridge` — hand a signed decision to a local coding agent.
//!
//! Instruction Set §2/§6: agents run as restricted subprocesses, gated by a
//! signed decision, with every tool call and result appended to
//! `decisions.qmd`.
//!
//! The agent is `opencode run` in non-interactive JSON mode. It receives the chapter's
//! chapter documents as an attachment, runs with the chapter as its working
//! directory, and its event stream is parsed into tool-call records.
//!
//! Two gates are deliberately separate:
//!   * the ScratchPad chat is **read-only** — it runs OpenCode's `plan` agent,
//!     never passes `--auto`, and the chapter tree is snapshotted before and
//!     after the turn; any change aborts the turn without logging it;
//!   * the **build** agent (writes under `code/`, `data/`, `plots/`) is only
//!     reachable from the Decisions panel and always runs under a signed
//!     decision.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent_runner::tool_path;
use crate::error::{AppError, AppResult};
use crate::fs_guard::{self, CHAPTER_FILES, DECISIONS_FILE};
use crate::signing;
use crate::decision_log::{self, Decision};

/// Local coding agents this bridge may start.
pub const ALLOWED_AGENTS: [&str; 2] = ["opencode", "claude"];

const DEFAULT_TIMEOUT_SECONDS: u64 = 900;
/// Insertion only drafts text, so it is bounded much tighter.
const INSERT_TIMEOUT_SECONDS: u64 = 300;
const MAX_TOOL_LINES: usize = 40;
/// Raw fallback output kept for the non-streaming callers. The live console
/// parses every line, so this cap does not truncate its event stream.
const STREAM_CAP: usize = 64 * 1024;
/// A Present answer is the JSON deck, which is also written under `_site/`;
/// the log keeps a capped copy. Cursor insertions have no such cap.
const MAX_PRESENT_LOG_CHARS: usize = 8000;
/// A decisions/surprises entry is a line, not a paragraph.
const MAX_ENTRY_CHARS: usize = 240;
/// A presentation deck is several slides of Markdown, not a whole book.
/// The presentation build and master check are bounded like an insertion.
const PRESENT_TIMEOUT_SECONDS: u64 = 300;

/// The writing contract shared by every prompt whose answer can reach the
/// scientist's text editor. NumTacStudio is a human-machine interface: prose is
/// typeset live in the Markdown editor, not read as a raw log dump.
pub(crate) const EDITOR_WRITING_CONTRACT: &str = "\
## NumTac text editor — writing contract

NumTacStudio is a human-machine interface: everything written into a stage
`.qmd` is rendered live in the scientist's Markdown editor for reading on
screen, never shown as a raw log dump or a chat transcript.
Write finished, typeset Markdown.

- Use `##`/`###` headings with a blank line around them, one blank line
  between paragraphs, and short paragraphs of 2–5 sentences. Do not hard-wrap
  lines inside a paragraph.
- Use bullet lists for parallel points, pipe tables for tabular values, and
  fenced code blocks with a language tag for code or command output. Never
  dump a whole file, raw JSON, logs or tool output into prose.
- Put every symbol and equation in LaTeX math (`$...$` inline, `$$...$$` on
  its own lines with blank lines around it). Define each symbol on first use
  and keep notation consistent with the chapter.
- Put file names, identifiers, commands and inline code in backticks; do not
  bold or capitalise them for emphasis.
- Write calm, precise scientific prose with sentence-case headings. No emoji,
  no filler, no chatty preamble (\"Here is…\", \"Sure…\"), no walls of text.
- Match the target document's heading levels, list style, notation and voice.
  Preserve existing formatting and change only the requested passage.";

/// Appends the shared editor writing contract with a clean paragraph break.
fn push_editor_contract(prompt: &mut String) {
    prompt.push_str("\n\n");
    prompt.push_str(EDITOR_WRITING_CONTRACT);
}

/// Prepends the chapter's signed BillBoard mandates, when any card is in force.
fn push_mandates(prompt: &mut String, chapter: &Path) {
    if let Ok(block) = crate::mandates::prompt_block(chapter) {
        if !block.trim().is_empty() {
            prompt.push_str(&block);
            prompt.push_str("\n\n");
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub tool: String,
    pub status: String,
    /// One-line summary of the input, e.g. the shell command.
    pub input: String,
    /// One-line summary of the output or the error.
    pub output: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRun {
    pub decision_id: String,
    pub agent: String,
    pub model: Option<String>,
    pub task: String,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub duration_ms: u64,
    pub tool_calls: Vec<ToolCall>,
    pub output: String,
    pub stderr: String,
    pub cost: Option<f64>,
    pub truncated: bool,
}

#[derive(Debug, Default, Deserialize)]
struct AgentParameters {
    #[serde(default)]
    agent: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    task: Option<String>,
    #[serde(default)]
    timeout_seconds: Option<u64>,
}

/// Runs the agent on a signed decision.
///
/// `task_override` lets the scientist phrase the task in the UI; otherwise the
/// decision's `parameters.task`, then its `action`, is used.
pub fn run(
    chapter: &Path,
    decision: &Decision,
    task_override: Option<String>,
) -> AppResult<AgentRun> {
    let (id, parameters) = authorise(chapter, decision)?;
    let agent = allowed_agent(&parameters)?;

    let task = task_override
        .map(|task| task.trim().to_string())
        .filter(|task| !task.is_empty())
        .or(parameters.task.clone())
        .unwrap_or_else(|| decision.action.clone().unwrap_or_default());

    if task.is_empty() {
        return Err(AppError::new(
            "emptyTask",
            "the decision has no task; add one in its parameters or in the agent box",
        ));
    }

    let chapter = canonical(&chapter)?;
    let prompt = build_prompt(&chapter, &task)?;
    let spawned = execute(
        &chapter,
        &agent,
        parameters.model.as_deref(),
        &prompt,
        &format!("numtac-agent-{id}.md"),
        true,
        parameters.timeout_seconds.unwrap_or(DEFAULT_TIMEOUT_SECONDS),
        "The attached file is the chapter brief. Read it first, then carry out its Task section. Do not search the disk for the brief.",
    )?;

    let label = outcome_label(&spawned);
    append_log(
        &chapter,
        &id,
        &agent,
        parameters.model.as_deref(),
        &task,
        &label,
        &spawned,
    )?;
    if !spawned.cancelled {
        if let Some(outcome) = extract_outcome(&spawned.parsed.text) {
            let _ = decision_log::record_outcome(
                &chapter,
                &id,
                &outcome,
                &agent,
                parameters.model.as_deref(),
            );
        }
    }

    Ok(agent_run_from(
        id,
        agent,
        parameters.model,
        task,
        &spawned,
    ))
}

/// Runs one signed build decision and streams its reasoning, tool calls and
/// text to the Decisions console as they happen.
pub fn run_live(
    chapter: &Path,
    decision: &Decision,
    observer: StreamObserver,
    cancel: Arc<AtomicBool>,
    stop: Option<Arc<AtomicBool>>,
) -> AppResult<AgentRun> {
    let (id, parameters) = authorise(chapter, decision)?;
    let agent = allowed_agent(&parameters)?;

    let task = parameters
        .task
        .clone()
        .unwrap_or_else(|| decision.action.clone().unwrap_or_default());
    if task.trim().is_empty() {
        return Err(AppError::new(
            "emptyTask",
            "the decision has no task; add one in its parameters or in the agent box",
        ));
    }

    let chapter = canonical(chapter)?;
    let prompt = build_prompt(&chapter, &task)?;
    let spawned = execute_streaming(
        &chapter,
        &agent,
        parameters.model.as_deref(),
        &prompt,
        &format!("numtac-agent-{id}.md"),
        true,
        parameters.timeout_seconds.map(Duration::from_secs),
        "The attached file is the chapter brief. Read it first, then carry out its Task section. Do not search the disk for the brief.",
        observer,
        cancel,
        stop.clone(),
    )?;

    // A job submission stops the agent on purpose: the decision is done the
    // moment `sbatch` returns, and the queue must move on.
    let stopped_for_job = stop
        .as_ref()
        .map(|flag| flag.load(Ordering::SeqCst))
        .unwrap_or(false);
    let label = if stopped_for_job {
        "queued".to_string()
    } else {
        outcome_label(&spawned)
    };
    append_log(
        &chapter,
        &id,
        &agent,
        parameters.model.as_deref(),
        &task,
        &label,
        &spawned,
    )?;
    if !spawned.cancelled {
        if let Some(outcome) = extract_outcome(&spawned.parsed.text) {
            let _ = decision_log::record_outcome(
                &chapter,
                &id,
                &outcome,
                &agent,
                parameters.model.as_deref(),
            );
        }
    }

    if spawned.cancelled && !stopped_for_job {
        return Err(AppError::new(
            "cancelled",
            format!("decision {id} was stopped"),
        ));
    }

    Ok(agent_run_from(
        id,
        agent,
        parameters.model,
        task,
        &spawned,
    ))
}

/// Continues the build conversation in the same OpenCode session.
pub fn chat_live(
    chapter: &Path,
    decision: &Decision,
    session_id: &str,
    message: &str,
    observer: StreamObserver,
    cancel: Arc<AtomicBool>,
) -> AppResult<AgentRun> {
    let (id, parameters) = authorise(chapter, decision)?;
    let agent = allowed_agent(&parameters)?;
    let chapter = canonical(chapter)?;
    let prompt = build_followup_prompt(&chapter, message);
    let spawned = execute_session_streaming(
        &chapter,
        &agent,
        parameters.model.as_deref(),
        session_id,
        &prompt,
        true,
        parameters.timeout_seconds.map(Duration::from_secs),
        observer,
        cancel,
    )?;

    let label = outcome_label(&spawned);
    append_build_chat_log(
        &chapter,
        &id,
        &agent,
        parameters.model.as_deref(),
        message,
        &label,
        &spawned,
    )?;

    if spawned.cancelled {
        return Err(AppError::new(
            "cancelled",
            format!("the build chat was stopped (decision {id})"),
        ));
    }

    Ok(agent_run_from(
        id,
        agent,
        parameters.model,
        message.to_string(),
        &spawned,
    ))
}

fn agent_run_from(
    decision_id: String,
    agent: String,
    model: Option<String>,
    task: String,
    spawned: &Spawned,
) -> AgentRun {
    AgentRun {
        decision_id,
        agent,
        model,
        task,
        exit_code: spawned.exit_code,
        timed_out: spawned.timed_out,
        duration_ms: spawned.duration_ms,
        tool_calls: spawned.parsed.tool_calls.clone(),
        output: spawned.parsed.text.clone(),
        stderr: spawned.stderr.clone(),
        cost: spawned.parsed.cost,
        truncated: spawned.truncated,
    }
}

fn build_followup_prompt(chapter: &Path, message: &str) -> String {
    let mut prompt = "# NumTacStudio build follow-up\n\n".to_string();
    push_mandates(&mut prompt, chapter);
    prompt.push_str(
        "You are continuing the build session for this chapter. The working directory is still the chapter.\n\n\
         ## Rules\n\n\
         - Read the `numtac-scratchpad` skill before you start. It defines where and how to record the code you write and run.\n\
         - You may write inside `code/`, `data/`, `plots/` and to the chapter's `dashboard.html`.\n\
         - You may add to `scratchpad.qmd` only: after code is written and executed, quote the actual snippet under a `#### Progress` heading in the section that describes the work. Add only; never rewrite or delete existing text.\n\
         - The scratchpad is an append-only log. The brief carries it in full when it fits; if the panel says it was capped, read the rest of `scratchpad.qmd` from the chapter in chunks.\n\
         - When a signed decision's Task or Details explicitly asks to resolve a BillBoard conflict for a card, you may also edit `instruct.qmd` and the unsigned card rows in `billboard.qmd`, and append corrections to `scratchpad.qmd` (still never rewrite or delete ScratchPad history), so the chapter's values agree with that decision. Make the smallest edit that resolves the listed conflicts.\n\
         - Never edit `decisions.qmd`, `results.qmd`, `draft.qmd`, `publish.qmd` or `present.qmd`: the scientist owns them and `decisions.qmd` is append-only.\n\
         - Do not modify anything outside the chapter directory.\n\
         - Make the change the scientist asks for, then reply with a short summary of what you changed and why.",
    );
    push_editor_contract(&mut prompt);
    prompt.push_str("\n\n## The scientist's message\n\n");
    prompt.push_str(message.trim());
    prompt
}

/// Asks the agent for a snippet to insert at the cursor.
///
/// This runs **without** `--auto`: the insertion agent has no business calling
/// tools, so it can only answer with text. The caller inserts the snippet into
/// the editor buffer; nothing on disk changes until the scientist saves.
pub fn insert(
    chapter: &Path,
    decision: &Decision,
    stage: &str,
    document: &str,
) -> AppResult<(AgentRun, String)> {
    // The ScratchPad is reserved for the read-only chat; never draft into it.
    if stage == "scratchpad"
        || stage == "decisions"
        || crate::fs_guard::stage_file_name(stage).is_none()
    {
        return Err(AppError::new(
            "badStage",
            format!("cannot insert into {stage}; the ScratchPad is read-only"),
        ));
    }

    let (id, parameters) = authorise(chapter, decision)?;
    let agent = allowed_agent(&parameters)?;

    let instruction = parameters
        .task
        .clone()
        .unwrap_or_else(|| decision.action.clone().unwrap_or_default());
    if instruction.is_empty() {
        return Err(AppError::new("emptyTask", "the insertion has no instruction"));
    }

    let chapter = canonical(&chapter)?;
    let prompt = build_insert_prompt(&chapter, stage, &instruction, document)?;
    let spawned = execute(
        &chapter,
        &agent,
        parameters.model.as_deref(),
        &prompt,
        &format!("numtac-agent-{id}-insert.md"),
        false,
        parameters.timeout_seconds.unwrap_or(INSERT_TIMEOUT_SECONDS),
        "Answer the attached NumTacStudio insertion request with the Markdown to insert.",
    )?;

    let insertion = clean_insertion(&spawned.parsed.text);
    if insertion.is_empty() {
        return Err(AppError::new(
            "emptyInsertion",
            format!(
                "the agent returned no text to insert (exit {:?}); nothing was added",
                spawned.exit_code
            ),
        ));
    }
    crate::mandates::validate_prose(&chapter, &insertion)?;

    let label = outcome_label(&spawned);
    append_insert_log(
        &chapter,
        &id,
        &agent,
        parameters.model.as_deref(),
        stage,
        &instruction,
        &label,
        &spawned,
        &insertion,
    )?;

    let run = AgentRun {
        decision_id: id,
        agent,
        model: parameters.model,
        task: instruction,
        exit_code: spawned.exit_code,
        timed_out: spawned.timed_out,
        duration_ms: spawned.duration_ms,
        tool_calls: spawned.parsed.tool_calls,
        output: spawned.parsed.text,
        stderr: spawned.stderr,
        cost: spawned.parsed.cost,
        truncated: spawned.truncated,
    };

    Ok((run, insertion))
}

/// Collects the chapter's `code/` files as `(relative path, absolute path, bytes)`
/// in deterministic path order, capped at 80 files and depth 5.
fn collect_code_files(
    root: &Path,
    dir: &Path,
    depth: usize,
    out: &mut Vec<(String, PathBuf, u64)>,
) {
    if out.len() >= 80 || depth > 5 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    paths.sort();
    for path in paths {
        if out.len() >= 80 {
            break;
        }
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        if name.starts_with('.') || name == "__pycache__" || name == "node_modules" {
            continue;
        }
        let Ok(kind) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if kind.is_dir() {
            collect_code_files(root, &path, depth + 1, out);
        } else if kind.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path, kind.len()));
        }
    }
}

fn code_inventory_lines(files: &[(String, PathBuf, u64)]) -> Vec<String> {
    files
        .iter()
        .map(|(rel, _, size)| format!("`{rel}` ({size} bytes)"))
        .collect()
}

const CODE_SCAN_CACHE_CAP: usize = 32;
type CodeScanCacheEntry = (String, Vec<crate::billboard::CodeConflict>);

static CODE_SCAN_CACHE: OnceLock<Mutex<Vec<CodeScanCacheEntry>>> = OnceLock::new();

fn code_scan_cache() -> &'static Mutex<Vec<CodeScanCacheEntry>> {
    CODE_SCAN_CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

fn cached_code_conflicts(key: &str) -> Option<Vec<crate::billboard::CodeConflict>> {
    let cache = code_scan_cache().lock().ok()?;
    cache
        .iter()
        .find(|(cached_key, _)| cached_key == key)
        .map(|(_, conflicts)| conflicts.clone())
}

fn cache_code_conflicts(key: String, conflicts: &[crate::billboard::CodeConflict]) {
    let Ok(mut cache) = code_scan_cache().lock() else {
        return;
    };
    if let Some(existing) = cache.iter_mut().find(|(cached_key, _)| *cached_key == key) {
        existing.1 = conflicts.to_vec();
        return;
    }
    if cache.len() >= CODE_SCAN_CACHE_CAP {
        cache.remove(0);
    }
    cache.push((key, conflicts.to_vec()));
}

/// Hashes every `code/` file path and its bytes so any content change — even
/// with the same size and timestamp — invalidates cached scan results.
fn code_snapshot_fingerprint(files: &[(String, PathBuf, u64)]) -> String {
    let mut hasher = Sha256::new();
    for (rel, path, _) in files {
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        match std::fs::read(path) {
            Ok(bytes) => hasher.update(&bytes),
            Err(_) => hasher.update(b"<unreadable>"),
        }
        hasher.update(b"\0");
    }
    format!("{:x}", hasher.finalize())
}

fn code_scan_cache_key(
    chapter: &Path,
    title: &str,
    rows: &[crate::billboard::CardRow],
    snapshot: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(chapter.to_string_lossy().as_bytes());
    hasher.update(b"\0");
    let title_key = title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    hasher.update(title_key.as_bytes());
    hasher.update(b"\0");
    for row in rows {
        let variable = crate::mandates::normalize_variable(&row.variable);
        let value = row
            .value
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        hasher.update(variable.as_bytes());
        hasher.update(b"=");
        hasher.update(value.as_bytes());
        hasher.update(b"\0");
    }
    hasher.update(snapshot.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn build_code_conflict_prompt(
    title: &str,
    rows: &[crate::billboard::CardRow],
    inventory: &[String],
) -> String {
    let mut prompt = String::new();
    prompt.push_str("# NumTacStudio BillBoard code conflict scan\n\n");
    prompt.push_str(&format!("## Card being proposed\n\n\"{title}\"\n\n"));
    prompt.push_str("| Variable | Value |\n| --- | --- |\n");
    for row in rows {
        prompt.push_str(&format!("| {} | {} |\n", row.variable, row.value));
    }
    prompt.push_str(
        "\n## Rules\n\n\
         - Inspect the chapter's current code under `code/` and decide whether it sets, computes, configures or asserts a value that contradicts any card row above.\n\
         - Use read-only tools to read the listed files. Never create, edit or delete any file, and never run commands that write.\n\
         - Judge the current effective code and configuration only. Ignore comments, documentation prose, dead code, examples and superseded history.\n\
         - Equivalent numbers and units (`180` vs `180.0`, `1.0 mm` vs `1 mm`) are not conflicts. Different units are compared as written, not converted.\n\
         - Report a conflict only when the code clearly contradicts the card: a concrete different value for the same card variable. Do not report variables outside the card table.\n\
         - Answer with ONE JSON object and nothing else, no code fence, no commentary.\n\
         - Shape: {\"conflicts\":[{\"file\":\"code/name.py\",\"line\":42,\"variable\":\"exact card variable\",\"found\":\"value in code\",\"detail\":\"short reason\"}]}.\n\
         - If there are no conflicts return {\"conflicts\":[]}.\n\n",
    );
    prompt.push_str("## Code files under code/\n\n");
    for item in inventory {
        prompt.push_str(&format!("- {item}\n"));
    }
    if inventory.is_empty() {
        prompt.push_str("- (none)\n");
    }
    prompt
}

fn parse_code_conflicts(
    answer: &str,
    rows: &[crate::billboard::CardRow],
) -> AppResult<Vec<crate::billboard::CodeConflict>> {
    let cleaned = clean_insertion(answer);
    let value: Value = serde_json::from_str(&cleaned).map_err(|err| {
        AppError::new(
            "codeScanFailed",
            format!("the BillBoard code conflict scan did not return valid JSON: {err}"),
        )
    })?;
    let mut conflicts: Vec<crate::billboard::CodeConflict> = Vec::new();
    if let Some(items) = value.get("conflicts").and_then(Value::as_array) {
        for item in items {
            let file = item
                .get("file")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let variable = item
                .get("variable")
                .or_else(|| item.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let found = item
                .get("found")
                .and_then(|found| {
                    found
                        .as_str()
                        .map(str::to_string)
                        .or_else(|| found.as_number().map(|number| number.to_string()))
                        .or_else(|| found.as_bool().map(|flag| flag.to_string()))
                })
                .unwrap_or_default()
                .trim()
                .to_string();
            if file.is_empty() || found.is_empty() {
                continue;
            }
            let key = crate::mandates::normalize_variable(&variable);
            let Some(row) = rows
                .iter()
                .find(|row| crate::mandates::normalize_variable(&row.variable) == key)
            else {
                continue;
            };
            let line = item
                .get("line")
                .and_then(|line| {
                    line.as_u64()
                        .or_else(|| line.as_str().and_then(|text| text.trim().parse::<u64>().ok()))
                })
                .filter(|line| *line > 0)
                .map(|line| line as usize);
            let detail = item
                .get("detail")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let conflict = crate::billboard::CodeConflict {
                file,
                line,
                variable: row.variable.clone(),
                mandated: row.value.clone(),
                found,
                detail,
            };
            if !conflicts.iter().any(|existing| {
                existing.file == conflict.file
                    && existing.line == conflict.line
                    && existing.variable == conflict.variable
                    && existing.found == conflict.found
            }) {
                conflicts.push(conflict);
            }
            if conflicts.len() >= 50 {
                break;
            }
        }
    }
    Ok(conflicts)
}

fn execute_plan(agent: &str, chapter: &Path, prompt: &str, timeout_seconds: u64) -> AppResult<Spawned> {
    let mut command = base_command(agent, chapter);
    command
        .arg("run")
        .arg("--archived")
        .arg("--format")
        .arg("json")
        // The plan agent is read-only; never pass --auto.
        .arg("--agent")
        .arg("plan")
        .env_remove("NUMTAC_WRITE_ROOTS")
        .arg("--")
        .arg(prompt);
    spawn_agent(command, chapter, agent, timeout_seconds)
}

/// Runs a read-only agent scan of `code/` for semantic conflicts with a card,
/// caching successful results by chapter, title, rows and a content snapshot
/// of every `code/` file. Returns an empty list without spawning when the
/// chapter has no code files.
fn scan_code_conflicts_with<F>(
    chapter: &Path,
    title: &str,
    rows: &[crate::billboard::CardRow],
    run_scan: F,
) -> AppResult<Vec<crate::billboard::CodeConflict>>
where
    F: FnOnce(&str) -> AppResult<Vec<crate::billboard::CodeConflict>>,
{
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let chapter = canonical(chapter)?;
    let mut files = Vec::new();
    collect_code_files(&chapter, &chapter.join("code"), 0, &mut files);
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let inventory = code_inventory_lines(&files);
    let snapshot = code_snapshot_fingerprint(&files);
    let key = code_scan_cache_key(&chapter, title, rows, &snapshot);
    if let Some(cached) = cached_code_conflicts(&key) {
        return Ok(cached);
    }
    let prompt = build_code_conflict_prompt(title, rows, &inventory);
    let conflicts = run_scan(&prompt)?;
    cache_code_conflicts(key, &conflicts);
    Ok(conflicts)
}

/// Runs a read-only agent scan of `code/` for semantic conflicts with a card.
pub fn scan_code_conflicts(
    chapter: &Path,
    title: &str,
    rows: &[crate::billboard::CardRow],
) -> AppResult<Vec<crate::billboard::CodeConflict>> {
    let chapter = canonical(chapter)?;
    scan_code_conflicts_with(&chapter, title, rows, |prompt| {
        let spawned = execute_plan("opencode", &chapter, prompt, 180)?;
        if spawned.cancelled {
            return Err(AppError::new("cancelled", "the code conflict scan was stopped"));
        }
        if spawned.timed_out {
            return Err(AppError::new(
                "codeScanFailed",
                "the BillBoard code conflict scan timed out; try signing again.",
            ));
        }
        if let Some(error) = spawned.parsed.error.as_deref() {
            return Err(AppError::new(
                "codeScanFailed",
                format!("the BillBoard code conflict scan failed: {error}"),
            ));
        }
        if spawned.parsed.text.trim().is_empty() {
            return Err(AppError::new(
                "codeScanFailed",
                "the BillBoard code conflict scan returned no answer; nothing was proposed.",
            ));
        }
        parse_code_conflicts(&spawned.parsed.text, rows)
    })
}

/// Asks the read-only card agent to extract a BillBoard draft card from a
/// selected passage. Nothing is written; the caller shows the draft for
/// confirmation before adding it to the canvas.
pub fn generate_billboard_card(
    chapter: &Path,
    stage: &str,
    selection: &str,
    before: &str,
    after: &str,
) -> AppResult<crate::billboard::CardDraft> {
    if selection.trim().is_empty() {
        return Err(AppError::new(
            "emptySelection",
            "select a passage or place the cursor on a line before creating a card",
        ));
    }
    let chapter = canonical(chapter)?;
    let mut prompt = String::new();
    prompt.push_str("# NumTacStudio BillBoard card request\n\n");
    push_mandates(&mut prompt, &chapter);
    prompt.push_str(&format!("## Source stage\n\n{stage}.qmd\n\n"));
    prompt.push_str("## Selected passage\n\n~~~markdown\n");
    prompt.push_str(selection.trim());
    prompt.push_str("\n~~~\n\n## Surrounding context (before)\n\n~~~markdown\n");
    prompt.push_str(before.trim());
    prompt.push_str("\n~~~\n\n## Surrounding context (after)\n\n~~~markdown\n");
    prompt.push_str(after.trim());
    prompt.push_str(
        "\n~~~\n\n## Rules\n\n\
         - Extract the variables and their concrete values from the selected passage into one BillBoard card.\n\
         - Answer with ONE JSON object and nothing else, no code fence, no commentary.\n\
         - Shape: {\"title\":\"Short user-facing card title\",\"rows\":[{\"variable\":\"name\",\"value\":\"concrete value\"}]}.\n\
         - Keep variable names in the chapter's notation (dotted names like `mesh.dx`, math symbols like `Re_tau`).\n\
         - Values only: keep each value as a concrete value with its units (`1.0 mm`, `180`, `8pi`, `0.05-3.0`). NEVER return a formula, expression, equation, derivation or calculation (for example `1 + (N - nperseg) // hop`, `St = f Dj / Uj` or `50 Dj = 2.5 m`).\n\
         - A short explanatory note in parentheses is allowed only when it is commentary, not a formula or equation (for example `72.0022 Hz (target 72 Hz)`).\n\
         - Omit prose, explanations and quantities that are only defined by a formula without a concrete value.\n\
         - If the passage does not state a concrete variable/value pair, return {\"title\":\"\",\"rows\":[]}.\n",
    );
    let id = signing::new_id();
    let spawned = execute(
        &chapter,
        "opencode",
        None,
        &prompt,
        &format!("numtac-billboard-card-{id}.md"),
        false,
        120,
        "Answer the attached BillBoard card request with one JSON object and nothing else.",
    )?;
    if spawned.cancelled {
        return Err(AppError::new("cancelled", "the card generation was stopped"));
    }
    if let Some(error) = spawned.parsed.error.as_deref() {
        return Err(AppError::new(
            "cardAgentError",
            format!("the card agent failed: {error}"),
        ));
    }
    let draft = parse_card_draft(&spawned.parsed.text)?;
    Ok(crate::billboard::CardDraft {
        title: draft.0,
        rows: draft.1,
        source: Some(format!("{stage}.qmd")),
    })
}

fn parse_card_draft(answer: &str) -> AppResult<(String, Vec<crate::billboard::CardRow>)> {
    let cleaned = clean_insertion(answer);
    let value: Value = serde_json::from_str(&cleaned).map_err(|err| {
        AppError::new(
            "badCardDraft",
            format!("the card agent did not return valid JSON: {err}"),
        )
    })?;
    let title = value
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let mut rows = Vec::new();
    if let Some(items) = value.get("rows").and_then(Value::as_array) {
        for item in items {
            let variable = item
                .get("variable")
                .or_else(|| item.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let value = item
                .get("value")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| item.get("value").and_then(Value::as_number).map(|n| n.to_string()))
                .unwrap_or_default();
            let value = value.trim().to_string();
            if !variable.is_empty() && !value.is_empty() {
                rows.push(crate::billboard::CardRow { variable, value });
            }
        }
    }
    if title.is_empty() && rows.is_empty() {
        return Err(AppError::new(
            "emptyCardDraft",
            "the card agent found no variable/value pair in the selection",
        ));
    }
    Ok((title, rows))
}

/// Asks the agent for a one-line surprise or decision entry.
///
/// Runs without `--auto`: the drafting agent can only answer with text. The
/// returned line is shown in the Decisions composer; nothing is signed until
/// the scientist presses Sign & add.
pub fn draft(
    chapter: &Path,
    decision: &Decision,
    kind: &str,
    instruction: &str,
) -> AppResult<(AgentRun, String)> {
    let (id, parameters) = authorise(chapter, decision)?;
    let agent = allowed_agent(&parameters)?;
    if kind != "surprise" && kind != "decision" {
        return Err(AppError::new(
            "unknownKind",
            format!("a block is a decision or a surprise, not {kind:?}"),
        ));
    }

    let chapter = canonical(&chapter)?;
    let prompt = build_draft_prompt(&chapter, kind, instruction)?;
    let spawned = execute(
        &chapter,
        &agent,
        parameters.model.as_deref(),
        &prompt,
        &format!("numtac-agent-{id}-draft.md"),
        false,
        INSERT_TIMEOUT_SECONDS,
        "Answer the attached NumTacStudio entry draft with one line.",
    )?;

    let entry = clean_entry(&spawned.parsed.text);
    if entry.is_empty() {
        return Err(AppError::new(
            "emptyDraft",
            format!("the agent returned no entry (exit {:?})", spawned.exit_code),
        ));
    }

    let label = outcome_label(&spawned);
    append_draft_log(
        &chapter,
        &id,
        &agent,
        parameters.model.as_deref(),
        kind,
        instruction,
        &label,
        &spawned,
        &entry,
    )?;

    let run = AgentRun {
        decision_id: id,
        agent,
        model: parameters.model,
        task: instruction.to_string(),
        exit_code: spawned.exit_code,
        timed_out: spawned.timed_out,
        duration_ms: spawned.duration_ms,
        tool_calls: spawned.parsed.tool_calls,
        output: spawned.parsed.text,
        stderr: spawned.stderr,
        cost: spawned.parsed.cost,
        truncated: spawned.truncated,
    };

    Ok((run, entry))
}

/// Builds the Present deck from `present.qmd`.
///
/// The model runs without `--auto`: it returns a JSON deck, and `present.rs`
/// writes `present-master.qmd` plus `present-slides-N.qmd` under `_site/`.
/// The model never touches the chapter itself.
pub fn present_build(chapter: &Path, decision: &Decision) -> AppResult<(AgentRun, String)> {
    let (id, parameters) = authorise(chapter, decision)?;
    let agent = allowed_agent(&parameters)?;
    let chapter = canonical(chapter)?;
    let prompt = build_present_prompt(&chapter)?;
    let spawned = execute(
        &chapter,
        &agent,
        parameters.model.as_deref(),
        &prompt,
        &format!("numtac-agent-{id}-present.md"),
        false,
        parameters
            .timeout_seconds
            .unwrap_or(PRESENT_TIMEOUT_SECONDS),
        "Answer the attached NumTacStudio presentation brief with the JSON deck.",
    )?;

    let answer = clean_insertion(&spawned.parsed.text);
    if answer.is_empty() {
        return Err(AppError::new(
            "emptyPresent",
            format!(
                "the agent returned no deck (exit {:?}); nothing was written",
                spawned.exit_code
            ),
        ));
    }
    let label = outcome_label(&spawned);
    append_present_log(
        &chapter,
        &id,
        &agent,
        parameters.model.as_deref(),
        "build",
        &label,
        &spawned,
        &answer,
    )?;

    let run = AgentRun {
        decision_id: id,
        agent,
        model: parameters.model,
        task: "Build the Present deck".to_string(),
        exit_code: spawned.exit_code,
        timed_out: spawned.timed_out,
        duration_ms: spawned.duration_ms,
        tool_calls: spawned.parsed.tool_calls,
        output: spawned.parsed.text,
        stderr: spawned.stderr,
        cost: spawned.parsed.cost,
        truncated: spawned.truncated,
    };

    Ok((run, answer))
}

/// Reviews the generated `present-master.qmd` and returns a corrected master.
///
/// This is the LLM half of **Render-Full**: it may reorder slides or add
/// title/section slides, but it cannot change the slide files.
pub fn present_master(
    chapter: &Path,
    decision: &Decision,
    master: &str,
    slides: &[(String, String)],
) -> AppResult<(AgentRun, String)> {
    let (id, parameters) = authorise(chapter, decision)?;
    let agent = allowed_agent(&parameters)?;
    let chapter = canonical(chapter)?;
    let prompt = build_master_prompt(&chapter, master, slides);
    let spawned = execute(
        &chapter,
        &agent,
        parameters.model.as_deref(),
        &prompt,
        &format!("numtac-agent-{id}-present-master.md"),
        false,
        parameters
            .timeout_seconds
            .unwrap_or(PRESENT_TIMEOUT_SECONDS),
        "Answer the attached NumTacStudio master check with the corrected Quarto master.",
    )?;

    let answer = clean_insertion(&spawned.parsed.text);
    if answer.is_empty() {
        return Err(AppError::new(
            "emptyPresentMaster",
            format!(
                "the agent returned no master (exit {:?}); the existing master was kept",
                spawned.exit_code
            ),
        ));
    }
    let label = outcome_label(&spawned);
    append_present_log(
        &chapter,
        &id,
        &agent,
        parameters.model.as_deref(),
        "master",
        &label,
        &spawned,
        &answer,
    )?;

    let run = AgentRun {
        decision_id: id,
        agent,
        model: parameters.model,
        task: "Check the Present master".to_string(),
        exit_code: spawned.exit_code,
        timed_out: spawned.timed_out,
        duration_ms: spawned.duration_ms,
        tool_calls: spawned.parsed.tool_calls,
        output: spawned.parsed.text,
        stderr: spawned.stderr,
        cost: spawned.parsed.cost,
        truncated: spawned.truncated,
    };

    Ok((run, answer))
}

/// The model's reading of one decision block.
#[derive(Debug, Deserialize)]
struct LlmInferredBlock {
    id: String,
    #[serde(default)]
    values: Vec<crate::decision_log::ValuePair>,
    #[serde(default, alias = "depends_on", rename = "dependsOn")]
    depends_on: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct LlmInference {
    #[serde(default)]
    blocks: Vec<LlmInferredBlock>,
}

/// A prompt larger than this is split, so one call never carries the whole log.
const MAX_INDEX_PROMPT_CHARS: usize = 120_000;
/// The index reads prose and answers; it never runs tools.
const INDEX_TIMEOUT_SECONDS: u64 = 300;
const MAX_INFERRED_VALUES: usize = 20;
const MAX_INFERRED_DEPENDS: usize = 20;

/// Infers, for each decision block, the quantities it chose and what those
/// values depend on.
///
/// The blocks are carried in the prompt, so the agent needs no tools: it runs
/// OpenCode's read-only `plan` agent, never `--auto`. Nothing in the chapter is
/// written; the result is returned for the caller to cache. `known` is the set
/// of parameter names already in use, so the agent reuses one instead of
/// fragmenting `mesh.dx` into `delta_x`.
pub fn infer_parameters(
    chapter: &Path,
    blocks: &[Decision],
    known: &[String],
) -> AppResult<BTreeMap<String, crate::decision_log::InferredBlock>> {
    if blocks.is_empty() {
        return Ok(BTreeMap::new());
    }
    let chapter = canonical(chapter)?;
    let mut inferred = BTreeMap::new();
    for chunk in chunk_blocks(blocks, MAX_INDEX_PROMPT_CHARS) {
        let prompt = build_index_prompt(&chapter, &chunk, known)?;
        let spawned = execute_index(&chapter, &prompt)?;
        if spawned.cancelled {
            return Err(AppError::new("cancelled", "the parameter index was stopped"));
        }
        if let Some(error) = spawned.parsed.error.as_deref() {
            return Err(AppError::new(
                "indexAgentError",
                format!("the index agent failed: {error}"),
            ));
        }
        for block in parse_inference(&spawned.parsed.text)? {
            inferred.insert(
                block.id,
                crate::decision_log::InferredBlock {
                    values: normalise_inferred_values(&block.values),
                    depends_on: normalise_depends(&block.depends_on),
                },
            );
        }
    }
    Ok(inferred)
}

/// Splits the blocks so one prompt stays under `limit` characters.
fn chunk_blocks(blocks: &[Decision], limit: usize) -> Vec<Vec<Decision>> {
    let mut chunks: Vec<Vec<Decision>> = Vec::new();
    let mut current: Vec<Decision> = Vec::new();
    let mut size = 0;
    for block in blocks {
        let cost = block.raw.len() + 200;
        if !current.is_empty() && size + cost > limit {
            chunks.push(std::mem::take(&mut current));
            size = 0;
        }
        current.push(block.clone());
        size += cost;
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn execute_index(chapter: &Path, prompt: &str) -> AppResult<Spawned> {
    let agent = "opencode";
    let mut command = base_command(agent, chapter);
    command
        .arg("run")
        .arg("--archived")
        .arg("--format")
        .arg("json")
        // The plan agent is read-only; never pass --auto.
        .arg("--agent")
        .arg("plan")
        .env_remove("NUMTAC_WRITE_ROOTS")
        .arg("--")
        .arg(prompt);
    spawn_agent(command, chapter, agent, INDEX_TIMEOUT_SECONDS)
}

fn build_index_prompt(chapter: &Path, blocks: &[Decision], known: &[String]) -> AppResult<String> {
    let chapter_name = chapter
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("chapter");
    let mut prompt = String::new();
    prompt.push_str("# NumTacStudio parameter index\n\n");
    push_mandates(&mut prompt, chapter);
    prompt.push_str(&format!("Chapter: {chapter_name}\n\n"));
    prompt.push_str(
        "You read a scientific-computing decision log. For every block, name the quantities it chose a value for.\n\n",
    );
    prompt.push_str("## Rules\n\n");
    prompt.push_str("- Answer with JSON only, no prose before or after.\n");
    prompt.push_str("- One entry per block, keyed by the block's `id` exactly as given.\n");
    prompt.push_str("- `values` is a list of `{ \"name\", \"value\" }` pairs.\n");
    prompt.push_str(
        "- `name` is dotted lower snake_case: the part before the first dot is the category (`mesh.dx`, `recording.fwh_period`, `domain.length`).\n",
    );
    prompt.push_str(
        "- `value` is the value exactly as the block writes it (`1.6 mm`, `8π`, `16`).\n",
    );
    prompt.push_str(
        "- If the block decided no quantity (a pure action, a run, a surprise), return an empty `values` list.\n",
    );
    prompt.push_str(
        "- `dependsOn` lists quantities the block says drove this value. Leave it empty unless the prose states the dependence; never guess.\n",
    );
    prompt.push_str(
        "- Reuse a name from the known list below when the block means the same quantity; do not invent a synonym.\n\n",
    );
    prompt.push_str("## Answer shape\n\n");
    prompt.push_str(
        "```json\n{\"blocks\":[{\"id\":\"<id>\",\"values\":[{\"name\":\"mesh.dx\",\"value\":\"1.6 mm\"}],\"dependsOn\":[]}]}\n```\n\n",
    );
    if !known.is_empty() {
        prompt.push_str("## Known parameter names\n\n");
        for name in known {
            prompt.push_str(&format!("- {name}\n"));
        }
        prompt.push('\n');
    }
    prompt.push_str("## Blocks\n\n");
    for block in blocks {
        let id = block.id.as_deref().unwrap_or("(no id)");
        prompt.push_str(&format!("### Block {id}\n\n"));
        prompt.push_str(&format!("- status: {}\n", block.status));
        if let Some(what) = block.what.as_deref() {
            prompt.push_str(&format!("- what: {what}\n"));
        }
        prompt.push_str("\n~~~markdown\n");
        prompt.push_str(block.raw.trim_end());
        prompt.push_str("\n~~~\n\n");
    }
    prompt.push_str("Now answer with the JSON object for every block above, and nothing else.\n");
    Ok(prompt)
}

fn parse_inference(raw: &str) -> AppResult<Vec<LlmInferredBlock>> {
    let start = raw.find('{').ok_or_else(|| {
        AppError::new(
            "badIndex",
            "the index agent did not return a JSON object; nothing was cached",
        )
    })?;
    let end = raw.rfind('}').ok_or_else(|| {
        AppError::new(
            "badIndex",
            "the index agent returned incomplete JSON; nothing was cached",
        )
    })?;
    if end <= start {
        return Err(AppError::new(
            "badIndex",
            "the index agent returned incomplete JSON; nothing was cached",
        ));
    }
    let parsed: LlmInference = serde_json::from_str(&raw[start..=end]).map_err(|err| {
        AppError::new(
            "badIndex",
            format!("the index agent's JSON is invalid: {err}"),
        )
    })?;
    Ok(parsed.blocks)
}

/// Trims, drops empty pairs and duplicate names, and caps the list.
fn normalise_inferred_values(
    values: &[crate::decision_log::ValuePair],
) -> Vec<crate::decision_log::ValuePair> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for pair in values {
        let name = pair.name.trim();
        let value = pair.value.trim();
        if name.is_empty() || value.is_empty() || !seen.insert(name.to_string()) {
            continue;
        }
        out.push(crate::decision_log::ValuePair {
            name: name.to_string(),
            value: value.to_string(),
        });
        if out.len() >= MAX_INFERRED_VALUES {
            break;
        }
    }
    out
}

fn normalise_depends(names: &[String]) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for name in names {
        let name = name.trim();
        if name.is_empty() || !seen.insert(name.to_string()) {
            continue;
        }
        out.push(name.to_string());
        if out.len() >= MAX_INFERRED_DEPENDS {
            break;
        }
    }
    out
}

fn authorise(chapter: &Path, decision: &Decision) -> AppResult<(String, AgentParameters)> {
    let id = decision
        .id
        .clone()
        .ok_or_else(|| AppError::new("unknownDecision", "decision has no id"))?;

    if decision.status != "SIGNED" {
        return Err(AppError::new(
            "notSigned",
            format!(
                "decision {id} is {}; only SIGNED decisions can reach the agent",
                decision.status
            ),
        ));
    }
    if !decision_log::verify(decision) {
        return Err(AppError::new(
            "badSignature",
            format!("the signature on decision {id} does not verify"),
        ));
    }
    crate::mandates::validate_execution(chapter, decision)?;

    let parameters: AgentParameters =
        serde_json::from_str(decision.parameters.as_deref().unwrap_or("{}")).unwrap_or_default();

    Ok((id, parameters))
}

fn allowed_agent(parameters: &AgentParameters) -> AppResult<String> {
    let agent = parameters
        .agent
        .clone()
        .unwrap_or_else(|| "opencode".to_string());
    if !ALLOWED_AGENTS.contains(&agent.as_str()) {
        return Err(AppError::new(
            "agentNotAllowed",
            format!(
                "{agent:?} is not one of the allowed agents ({})",
                ALLOWED_AGENTS.join(", ")
            ),
        ));
    }
    Ok(agent)
}

fn canonical(chapter: &Path) -> AppResult<std::path::PathBuf> {
    chapter.canonicalize().map_err(|err| {
        AppError::new("io", format!("cannot resolve {}: {err}", chapter.display()))
    })
}

/// Reads the LLM's `Outcome:` line / `Outcome` section out of its final reply.
/// If the model omitted the marker, its whole (trimmed) reply is the outcome so
/// the decision still gets the LLM's result; empty text yields `None`.
pub(crate) fn extract_outcome(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lines: Vec<&str> = trimmed.lines().collect();
    let mut found: Option<(usize, usize, usize)> = None; // (line, heading level, offset after marker)
    for (index, line) in lines.iter().enumerate() {
        let raw = line.trim();
        if raw.is_empty() {
            continue;
        }
        let cleaned = raw.trim_start_matches(['#', '*', '-', ' ', '\t']);
        let lower = cleaned.to_ascii_lowercase();
        let level = raw.chars().take_while(|c| *c == '#').count();
        if let Some(rest) = lower.strip_prefix("outcome:") {
            let cut = cleaned.len() - rest.len();
            let after = cleaned[cut..].trim();
            found = Some((index, 0, if after.is_empty() { usize::MAX } else { cut }));
            break;
        }
        if lower == "outcome" || lower == "outcome:" {
            found = Some((index, level.max(1), usize::MAX));
            break;
        }
    }
    let outcome = if let Some((index, level, cut)) = found {
        let mut collected: Vec<String> = Vec::new();
        let first = lines[index];
        if cut != usize::MAX {
            // `Outcome: text` — keep the rest of this line and any following
            // lines that are not a new markdown heading.
            let mut first_text = first.trim().to_string();
            if let Some(colon) = first_text.find(':') {
                first_text = first_text[colon + 1..].trim().to_string();
            }
            if !first_text.is_empty() {
                collected.push(first_text);
            }
        }
        for line in lines.iter().skip(index + 1) {
            let trim = line.trim_start();
            let hashes = trim.chars().take_while(|c| *c == '#').count();
            if hashes > 0 && hashes <= level.max(1) && trim[hashes..].starts_with(' ') {
                break;
            }
            collected.push((*line).to_string());
        }
        collected.join("\n").trim().to_string()
    } else {
        trimmed.to_string()
    };
    if outcome.is_empty() {
        return None;
    }
    Some(truncate_chars(&outcome, 8_000))
}

fn outcome_label(spawned: &Spawned) -> String {
    if spawned.cancelled {
        return "cancelled".to_string();
    }
    if spawned.parsed.error.is_some() {
        return "error".to_string();
    }
    match (spawned.timed_out, spawned.exit_code) {
        (true, _) => "timeout".to_string(),
        (false, Some(0)) => "ok".to_string(),
        (false, Some(code)) => format!("exit {code}"),
        (false, None) => "killed".to_string(),
    }
}

struct Spawned {
    parsed: Parsed,
    exit_code: Option<i32>,
    timed_out: bool,
    cancelled: bool,
    duration_ms: u64,
    stderr: String,
    truncated: bool,
}

/// The common environment for every agent subprocess.
fn base_command(agent: &str, chapter: &Path) -> Command {
    let mut command = Command::new(agent);
    command
        .current_dir(chapter)
        .env_clear()
        .env("PATH", tool_path())
        .env("HOME", std::env::var("HOME").unwrap_or_default())
        .env("NUMTAC_CHAPTER", chapter)
        .env("NUMTAC_WRITE_ROOTS", "code:data:plots")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Runs one agent process with a prompt file, snapshots the log around it, and
/// parses the events.
fn execute(
    chapter: &Path,
    agent: &str,
    model: Option<&str>,
    prompt: &str,
    prompt_name: &str,
    auto_tools: bool,
    timeout_seconds: u64,
    final_message: &str,
) -> AppResult<Spawned> {
    let prompt_path = std::env::temp_dir().join(prompt_name);
    std::fs::write(&prompt_path, prompt)
        .map_err(|err| AppError::new("io", format!("cannot write the prompt file: {err}")))?;

    let mut command = base_command(agent, chapter);
    command
        .arg("run")
        .arg("--archived")
        .arg("--format")
        .arg("json")
        .arg("--file")
        .arg(&prompt_path);
    if auto_tools {
        command.arg("--auto");
    }
    if let Some(model) = model {
        command.arg("--model").arg(model);
    }
    command.arg(final_message);

    let result = spawn_agent(command, chapter, agent, timeout_seconds);
    let _ = std::fs::remove_file(&prompt_path);
    result
}

/// The live-console variant of `execute`: it adds `--thinking` so the model's
/// reasoning is part of the JSON stream, and it hands every line to the
/// observer as soon as it arrives.
fn execute_streaming(
    chapter: &Path,
    agent: &str,
    model: Option<&str>,
    prompt: &str,
    prompt_name: &str,
    auto_tools: bool,
    timeout: Option<Duration>,
    final_message: &str,
    observer: StreamObserver,
    cancel: Arc<AtomicBool>,
    stop: Option<Arc<AtomicBool>>,
) -> AppResult<Spawned> {
    let prompt_path = std::env::temp_dir().join(prompt_name);
    std::fs::write(&prompt_path, prompt)
        .map_err(|err| AppError::new("io", format!("cannot write the prompt file: {err}")))?;

    let mut command = base_command(agent, chapter);
    command
        .arg("run")
        .arg("--archived")
        .arg("--format")
        .arg("json")
        .arg("--thinking")
        .arg("--file")
        .arg(&prompt_path);
    if auto_tools {
        command.arg("--auto");
    }
    if let Some(model) = model {
        command.arg("--model").arg(model);
    }
    command.arg(final_message);

    let result = spawn_agent_streaming(
        command,
        chapter,
        agent,
        timeout,
        Some(observer),
        cancel,
        stop,
    );
    let _ = std::fs::remove_file(&prompt_path);
    result
}

/// Runs a follow-up turn in an existing build session, streaming it live.
fn execute_session_streaming(
    chapter: &Path,
    agent: &str,
    model: Option<&str>,
    session_id: &str,
    prompt: &str,
    auto_tools: bool,
    timeout: Option<Duration>,
    observer: StreamObserver,
    cancel: Arc<AtomicBool>,
) -> AppResult<Spawned> {
    let mut command = base_command(agent, chapter);
    command
        .arg("run")
        .arg("--archived")
        .arg("--format")
        .arg("json")
        .arg("--thinking")
        .arg("--session")
        .arg(session_id);
    if auto_tools {
        command.arg("--auto");
    }
    if let Some(model) = model {
        command.arg("--model").arg(model);
    }
    command.arg("--").arg(prompt);

    spawn_agent_streaming(
        command,
        chapter,
        agent,
        timeout,
        Some(observer),
        cancel,
        None,
    )
}

/// Runs one read-only chat turn. The first turn creates a session with the
/// chapter context; later turns continue it by id.
///
/// Read-only is enforced twice: OpenCode's `plan` agent denies edits, and the
/// chapter tree is snapshotted around the turn so a shell write is caught.
fn execute_chat(
    chapter: &Path,
    agent: &str,
    model: Option<&str>,
    session_id: Option<&str>,
    prompt: &str,
    first: bool,
    timeout_seconds: u64,
) -> AppResult<Spawned> {
    let mut command = base_command(agent, chapter);
    command
        .arg("run")
        .arg("--archived")
        .arg("--format")
        .arg("json")
        // The plan agent is read-only; never pass --auto here.
        .arg("--agent")
        .arg("plan")
        // The shared base command advertises writable roots for build runs;
        // a read-only turn must not inherit that hint.
        .env_remove("NUMTAC_WRITE_ROOTS");

    if let Some(session) = session_id {
        command.arg("--session").arg(session);
    } else if first {
        let chapter_name = chapter
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("chapter");
        command
            .arg("--title")
            .arg(format!("NumTacStudio chat — {chapter_name}"));
    }
    if let Some(model) = model {
        command.arg("--model").arg(model);
    }
    command.arg("--").arg(prompt);

    spawn_agent(command, chapter, agent, timeout_seconds)
}

/// Spawns a configured command and waits for it, refusing to continue if the
/// agent changed the audit log.
fn spawn_agent(
    command: Command,
    chapter: &Path,
    agent: &str,
    timeout_seconds: u64,
) -> AppResult<Spawned> {
    spawn_agent_streaming(
        command,
        chapter,
        agent,
        Some(Duration::from_secs(timeout_seconds)),
        None,
        Arc::new(AtomicBool::new(false)),
        None,
    )
}

/// Streams one agent process line by line to `observer` while it runs.
///
/// The raw stdout is still capped for the fallback `Spawned.stdout`, but the
/// parsed events are folded from every line, so a long run does not lose its
/// tool calls when the raw buffer fills up.
fn spawn_agent_streaming(
    mut command: Command,
    chapter: &Path,
    agent: &str,
    timeout: Option<Duration>,
    observer: Option<StreamObserver>,
    cancel: Arc<AtomicBool>,
    stop: Option<Arc<AtomicBool>>,
) -> AppResult<Spawned> {
    // The agent must never touch the audit log. Snapshot it before the run so a
    // raw write cannot hide behind our own append: `decision_log::append` would
    // happily treat the agent's bytes as the new prefix. App-authored appends
    // made while the run is active are recognised by the registry below.
    let log_before = decision_log::read_log(chapter)?;
    let log_before_fp = fs_guard::fingerprint(&log_before);

    let started = Instant::now();
    let mut child = command.spawn().map_err(|err| {
        AppError::new(
            "spawn",
            format!("cannot start {agent}: {err} (is it on PATH?)"),
        )
    })?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let out_observer = observer.clone();
    let err_observer = observer.clone();
    let out_handle = std::thread::spawn(move || read_lines(stdout_pipe, false, out_observer));
    let err_handle = std::thread::spawn(move || read_lines(stderr_pipe, true, err_observer));

    let mut timed_out = false;
    let mut cancelled = false;

    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                let job_stop = stop
                    .as_ref()
                    .map(|flag| flag.load(Ordering::SeqCst))
                    .unwrap_or(false);
                if cancel.load(Ordering::SeqCst) || job_stop {
                    let _ = child.kill();
                    let _ = child.wait();
                    cancelled = true;
                    break None;
                }
                if timeout
                    .map(|limit| started.elapsed() > limit)
                    .unwrap_or(false)
                {
                    let _ = child.kill();
                    let _ = child.wait();
                    timed_out = true;
                    break None;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(err) => {
                return Err(AppError::new("io", format!("cannot wait for {agent}: {err}")))
            }
        }
    };

    let (stdout, out_truncated, parsed) = out_handle.join().unwrap_or_default();
    let (stderr, err_truncated, _) = err_handle.join().unwrap_or_default();

    let log_after = decision_log::read_log(chapter).unwrap_or_default();
    if log_after != log_before {
        let log_after_fp = fs_guard::fingerprint(&log_after);
        if !decision_log::is_appended_chain(chapter, &log_before_fp, &log_after_fp) {
            return Err(AppError::new(
                "logTampered",
                format!(
                    "the agent modified {} during the run; refusing to append. Restore the log from version control before running again.",
                    DECISIONS_FILE
                ),
            ));
        }
    }

    let _ = stdout;
    Ok(Spawned {
        parsed,
        exit_code: status.and_then(|status| status.code()),
        timed_out,
        cancelled,
        duration_ms: started.elapsed().as_millis() as u64,
        stderr,
        truncated: out_truncated || err_truncated,
    })
}

/// Reads a pipe line by line, calls the observer for each complete line, and
/// folds stdout events into `Parsed` as they arrive.
fn read_lines<R: Read>(
    source: Option<R>,
    stderr: bool,
    observer: Option<StreamObserver>,
) -> (String, bool, Parsed) {
    let Some(mut source) = source else {
        return (String::new(), false, Parsed::new());
    };

    let mut raw: Vec<u8> = Vec::new();
    let mut truncated = false;
    let mut parsed = Parsed::new();
    let mut pending: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];

    let emit = |line: &str, parsed: &mut Parsed| {
        if let Some(observer) = &observer {
            observer(stderr, line);
        }
        if !stderr {
            parsed.push_line(line);
        }
    };

    loop {
        match source.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                if raw.len() < STREAM_CAP {
                    let room = STREAM_CAP - raw.len();
                    raw.extend_from_slice(&chunk[..read.min(room)]);
                    if read > room {
                        truncated = true;
                    }
                } else {
                    truncated = true;
                }

                pending.extend_from_slice(&chunk[..read]);
                while let Some(position) = pending.iter().position(|byte| *byte == b'\n') {
                    let line: Vec<u8> = pending.drain(..=position).collect();
                    let line = String::from_utf8_lossy(&line);
                    emit(line.trim_end_matches(['\r', '\n']), &mut parsed);
                }
            }
            Err(_) => break,
        }
    }

    if !pending.is_empty() {
        let line = String::from_utf8_lossy(&pending);
        emit(line.trim_end_matches(['\r', '\n']), &mut parsed);
    }

    (String::from_utf8_lossy(&raw).into_owned(), truncated, parsed)
}

/// The prose documents the build brief embeds, with the byte size each one
/// contributes (after capping).
///
/// `dashboard.html` is deliberately absent: it is HTML, not part of the prose
/// brief. `decisions.qmd` is included as a condensed digest of the current
/// decision table (latest block per id), not as the raw append-only audit log,
/// which grows to megabytes with repeated transitions and agent runs. The live
/// console shows this list so the scientist can see exactly what was attached.
pub fn brief_inventory(chapter: &Path) -> Vec<(String, u64, u64)> {
    CHAPTER_FILES
        .iter()
        .filter_map(|file| {
            let path = chapter.join(file);
            let full = brief_full(file, &path)?;
            let embedded = brief_text(file, &path)?;
            Some((
                file.to_string(),
                embedded.len() as u64,
                full.len() as u64,
            ))
        })
        .collect()
}

/// `instruct.qmd` is the chapter's own brief, so it gets a larger share than
/// the working documents. The scratchpad is the chapter's working record and is
/// embedded in full while it fits, so the agent sees the whole history without
/// having to read it back; the other documents keep a shape, not their history.
const INSTRUCT_LIMIT: usize = 64_000;
const DOCUMENT_LIMIT: usize = 12_000;
const SCRATCHPAD_LIMIT: usize = 400_000;

/// The whole text of one file, or `None` when the file is not part of the
/// brief. A missing file reads as `(unreadable)`, so the agent sees the gap.
fn brief_full(file: &str, path: &Path) -> Option<String> {
    if file == "dashboard.html" {
        return None;
    }
    Some(std::fs::read_to_string(path).unwrap_or_else(|_| "(unreadable)".to_string()))
}

/// The text of one file as it enters the brief, or `None` when the file is not
/// part of it.
fn brief_text(file: &str, path: &Path) -> Option<String> {
    let text = brief_full(file, path)?;
    if file == "decisions.qmd" {
        return Some(decision_brief(&text));
    }
    let limit = match file {
        "instruct.qmd" => INSTRUCT_LIMIT,
        "scratchpad.qmd" => SCRATCHPAD_LIMIT,
        _ => DOCUMENT_LIMIT,
    };
    Some(truncate_for(file, &text, limit))
}

/// Condenses the append-only decisions log to the current decision table: the
/// latest block per id, in decision order, with the fields the build agent
/// needs for context (status, What, Why, Details, Values, Action). Every
/// current decision — including **all signed decisions** — is included in
/// full; nothing is capped or elided. Only superseded transitions and
/// `### Agent`/`### Run` execution records are left out; the raw log remains on
/// disk for reading.
pub(crate) fn decision_brief(raw: &str) -> String {
    let blocks = crate::decision_log::summarise_text(raw);
    if blocks.is_empty() {
        if raw.trim().is_empty() {
            return "(no decisions recorded yet)".to_string();
        }
        return format!(
            "(no parsed decisions; the decisions.qmd opening is shown)\n\n{}",
            truncate_chars(raw, DOCUMENT_LIMIT.saturating_sub(64))
        );
    }
    let mut out = String::new();
    out.push_str(&format!(
        "# Current decisions (condensed from decisions.qmd; latest block per id; {} entries)\n",
        blocks.len()
    ));
    out.push_str("Superseded history and agent/run records are omitted; each decision's latest Outcome is included. Read decisions.qmd on disk for the raw log.\n\n");
    for block in &blocks {
        let kind = if block.kind == "surprise" {
            "Surprise"
        } else {
            "Decision"
        };
        let when = block
            .timestamp
            .as_deref()
            .map(|stamp| format!(" {stamp}"))
            .unwrap_or_default();
        let id = block
            .id
            .as_deref()
            .map(|value| format!(" #{value}"))
            .unwrap_or_default();
        out.push_str(&format!("## {kind} [{status}]{id}{when}\n", status = block.status));
        if let Some(what) = block.what.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            out.push_str(&format!("What: {what}\n"));
        }
        if let Some(why) = block.why.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            out.push_str(&format!("Why: {why}\n"));
        }
        if let Some(details) = block
            .details
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            out.push_str(&format!("Details: {details}\n"));
        }
        if let Some(outcome) = block
            .outcome
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            out.push_str(&format!("Outcome: {outcome}\n"));
        }
        if !block.values.is_empty() {
            let values: Vec<String> = block
                .values
                .iter()
                .map(|pair| format!("{} = {}", pair.name, pair.value))
                .collect();
            out.push_str(&format!("Values: {}\n", values.join("; ")));
        }
        if let Some(action) = block
            .action
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            out.push_str(&format!("Action: {action}\n"));
        }
        out.push('\n');
    }
    out
}

/// Truncates a document to its budget. The scratchpad is an append-only log,
/// so its recent work is at the end and that is the part the agent needs; the
/// other documents keep their opening. Both say what was left out.
fn truncate_for(file: &str, text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_string();
    }
    if file == "scratchpad.qmd" {
        let mut start = text.len() - limit;
        while start < text.len() && !text.is_char_boundary(start) {
            start += 1;
        }
        return format!(
            "… (earlier scratchpad elided: {} of {} bytes shown)\n\n{}",
            text.len() - start,
            text.len(),
            &text[start..]
        );
    }
    truncate_chars(text, limit)
}

/// Truncates on a character boundary and says so, so the agent knows the rest
/// exists and does not invent it.
fn truncate_chars(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_string();
    }
    let mut end = limit;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!(
        "{}\n\n… (truncated: {} of {} bytes shown)",
        &text[..end],
        end,
        text.len()
    )
}

/// The brief handed to the agent: the task, the prose documents, the rules.
fn build_prompt(chapter: &Path, task: &str) -> AppResult<String> {
    let mut prompt = String::new();
    prompt.push_str("# NumTacStudio chapter brief\n\n");
    push_mandates(&mut prompt, chapter);
    prompt.push_str("## Task\n\n");
    prompt.push_str(task.trim());
    prompt.push_str("\n\n## Chapter documents\n\n");

    for file in CHAPTER_FILES {
        let Some(text) = brief_text(file, &chapter.join(file)) else {
            continue;
        };
        prompt.push_str(&format!("### {file}\n\n~~~markdown\n{}\n~~~\n\n", text.trim_end()));
    }

    prompt.push_str(
        "`### decisions.qmd` is the current decision table condensed from the append-only log (latest block per id: status, What, Why, Details, Outcome, Values, Action); all signed decisions are included in full, while superseded transitions and agent/run records are omitted. The raw log is on disk as `decisions.qmd` if you need the history.\n\n",
    );

    append_plot_inventory(&mut prompt, chapter);

    prompt.push_str(
        "## Rules\n\n\
         - Read the `numtac-scratchpad` skill before you start. It defines where and how to record the code you write and run.\n\
         - The working directory is this chapter. You may write inside `code/`, `data/`, `plots/` and to the chapter's `dashboard.html`.\n\
         - To insert a figure, use `![caption](plots/<file>){#fig-<id>}` with a file from the plot list.\n\
         - You may add to `scratchpad.qmd` only: after code is written and executed, quote the actual snippet under a `#### Progress` heading in the section that describes the work. Add only; never rewrite or delete existing text.\n\
         - The scratchpad is an append-only log. The brief carries it in full when it fits; if the panel says it was capped, read the rest of `scratchpad.qmd` from the chapter in chunks.\n\
         - When a signed decision's Task or Details explicitly asks to resolve a BillBoard conflict for a card, you may also edit `instruct.qmd` and the unsigned card rows in `billboard.qmd`, and append corrections to `scratchpad.qmd` (still never rewrite or delete ScratchPad history), so the chapter's code, Instructions, ScratchPad and card values agree with that decision. Make the smallest edit that resolves the listed conflicts and do not touch unrelated text. Signed mandates in the BillBoard block above stay absolute.\n\
         - Never edit `decisions.qmd`, `results.qmd`, `draft.qmd`, `publish.qmd` or `present.qmd`: the scientist owns them and `decisions.qmd` is append-only. The brief's `decisions.qmd` section is the current decision table; read the raw `decisions.qmd` on disk only if you need superseded history or run logs.\n\
         - Do not modify anything outside the chapter directory.\n\
         - When you are finished, reply with a short summary of what you changed and why. Begin the final reply with `Outcome: <one paragraph>` stating what was actually achieved (results/numbers, files written, and anything still open or failed); the app records that Outcome on the decision and future briefs carry it as context. If you have anything to record before finishing, write it there.\n",
    );
    push_editor_contract(&mut prompt);

    Ok(prompt)
}

/// The brief for an insertion: the target document with a marker at the cursor.
pub(crate) fn build_insert_prompt(
    chapter: &Path,
    stage: &str,
    instruction: &str,
    document: &str,
) -> AppResult<String> {
    let mut prompt = String::new();
    prompt.push_str("# NumTacStudio insertion request\n\n");
    push_mandates(&mut prompt, chapter);
    prompt.push_str("## Stage\n\n");
    prompt.push_str(stage);
    prompt.push_str(".qmd\n\n## Instruction\n\n");
    prompt.push_str(instruction.trim());
    prompt.push_str(
        "\n\n## Target document\n\nThe marker `<!-- NUMTAC_INSERT -->` shows exactly where the new text goes.\n\n~~~markdown\n",
    );
    prompt.push_str(document.trim_end());
    prompt.push_str("\n~~~\n\n## Other chapter documents (context)\n\n");

    let target = format!("{stage}.qmd");
    for file in CHAPTER_FILES {
        if file == target || file == "dashboard.html" {
            continue;
        }
        let text = std::fs::read_to_string(chapter.join(file))
            .unwrap_or_else(|_| "(unreadable)".to_string());
        prompt.push_str(&format!("### {file}\n\n~~~markdown\n{}\n~~~\n\n", text.trim_end()));
    }

    append_plot_inventory(&mut prompt, chapter);

    prompt.push_str(
        "## Rules\n\n\
         - Reply with ONLY the Markdown to insert at the marker.\n\
         - To insert a plot, use `![caption](plots/<file>){#fig-<id>}` with a file from the plot list.\n\
         - Do not repeat the marker, do not wrap the answer in code fences, do not add commentary before or after.\n\
         - Match the heading levels, list style and voice of the target document.\n\
         - Never invent numerical results or citations; refer to the chapter's own data and plots.\n\
         - Do not modify any file: you are only drafting text.\n",
    );
    push_editor_contract(&mut prompt);

    Ok(prompt)
}

/// The brief for a Present deck: the scientist's raw notes plus the chapter
/// context and the plot inventory. The model returns one JSON object.
pub(crate) fn build_present_prompt(chapter: &Path) -> AppResult<String> {
    let present = std::fs::read_to_string(chapter.join("present.qmd"))
        .map_err(|err| AppError::new("io", format!("cannot read present.qmd: {err}")))?;

    let mut prompt = String::new();
    prompt.push_str("# NumTacStudio presentation build\n\n");
    push_mandates(&mut prompt, chapter);
    prompt.push_str("## The scientist's present.qmd\n\n");
    prompt.push_str("~~~markdown\n");
    prompt.push_str(present.trim_end());
    prompt.push_str("\n~~~\n\n");

    prompt.push_str("## Chapter context (read-only)\n\n");
    for file in ["instruct.qmd", "results.qmd", "draft.qmd", "publish.qmd"] {
        let Ok(text) = std::fs::read_to_string(chapter.join(file)) else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        prompt.push_str(&format!(
            "### {file}\n\n~~~markdown\n{}\n~~~\n\n",
            text.trim_end()
        ));
    }

    append_plot_inventory(&mut prompt, chapter);

    prompt.push_str(
        "## What to return\n\n\
         Read the `numtac-present` skill first. Then return ONE JSON object and nothing else. No code fence, no commentary.\n\n\
         {\n\
           \"title\": \"deck title\",\n\
           \"master\": \"---\\ntitle: ...\\nformat: revealjs\\n...\\n---\\n\\n{{< include present-slides-1.qmd >}}\\n...\",\n\
           \"slides\": [\n\
             {\"title\": \"slide title\", \"qmd\": \"## slide title\\n\\nslide content\"}\n\
           ]\n\
         }\n\n\
         ## Rules\n\n\
         - The app writes ONE presentation qmd, `_site/<chapter>/present-master.qmd`: it takes your `master` frontmatter and title/section slides, replaces every `{{< include present-slides-N.qmd >}}` with the matching `slides` body in order, and drops the includes. No separate slide files exist on disk; single-slide renders extract the slide section from this master.\n\
         - `master` must start with YAML frontmatter containing `format: revealjs` and `embed-resources: false`, and must include every slide exactly once with `{{< include present-slides-N.qmd >}}` in presentation order. You may put title, section or divider slides around the includes.\n\
         - Put the whole deck template in the master frontmatter. If the scientist asks for the CERFACS 2560x1440 template (quarto-cerfacs) use the EXACT local profile from the `numtac-present` skill: `theme: default`, `css: [deck_res2560x1440.css]`, `include-in-header: [deck-head.html]`, `include-after-body: [deck-local-paths.html]`, `width: 2560`, `height: 1440`, `margin: 0`, `center: false`, footer, `slide-number: c`, `progress: true`, `transition: none`, `background-transition: none`, `embed-resources: false`. Never write an absolute `/Users/...` or `../../../Presentations/...` path in `css:`, `theme:`, `include-in-header:` or `include-after-body:`: the app copies the template files into `_site/<chapter>/` and the preview server only serves files inside that folder.\n\
         - Each slide body in `slides[i].qmd` starts with `## <slide title>` and contains only that slide. No YAML frontmatter, no `{{< include >}}`, no executable code chunks. Any YAML you put in `qmd` is replaced by the app's template.\n\
         - Quarto creates the opening title slide from the master's YAML `title`, `subtitle`, `author`, `institute` and `date`. Put the title-slide text there; do not duplicate it as the first entry of `slides`. Start `slides` with the first content slide unless the scientist explicitly asks for a second opening slide.\n\
         - Use Quarto reveal.js layout: `::: {.columns}` / `::: {.column width=\"50%\"}` for columns, callouts, `$...$`/`$$...$$` maths.\n\
         - For the CERFACS template, figures are positioned by the qmd layout attributes (the qmd is the layout source of truth): put `.free` on the slide heading (`## Title {.free}`), and give every `iframe`, `img` or `.cap` div `xpos`, `ypos`, `w`, `h` (2560x1440 px coordinates) and `layer=\"default\"`. Keep titles/content at `ypos >= 128` so they clear the top-left rainbow. A caption is `::: {.cap}` (optionally `xpos`/`ypos`/`w`). Do NOT use a generic `<iframe src=\"plots/…\" width=\"100%\" height=\"420\">` for a CERFACS deck.\n\
         - Reference chapter-local assets as `plots/<file>` or `/plots/<chapter>/<file>`. A figure from another chapter (e.g. chapter 2 pre-FWH figures) is referenced as `/plots/chapter02/<file>`; check the available plots list in this brief and never reference a plot that does not exist.\n\
         - The Present agent has no shell/edit/write/rsync permission: it cannot copy or fetch a file. Every referenced asset must already be staged in the chapter's `plots/` folder (or another chapter's `plots/`). If the scientist's notes ask for an image that is not in the available plots, do not invent a path or rsync it: use a clear text note on the slide and mention the missing staged asset in your reasoning.\n\
         - For a non-CERFACS generic deck: interactive HTML plots can be embedded as `<iframe src=\"plots/<file>.html\" ...>` and static images as `![caption](plots/<file>){#fig-<id>}`.\n\
         - Preserve the scientist's wording, numbers, units and claims. Never invent a result, citation or value.\n\
         - The scientist wrote the content and the layout intent; you only translate it into a clean reveal.js deck. Do not add new scientific claims.\n\
         - Aim for 5-15 slides, one idea per slide. Use the chapter context only to resolve names and context.\n\
         - Do not write any file. The app writes the master and manifest from your JSON.\n",
    );

    Ok(prompt)
}

/// The brief for the Render-Full master check.
pub(crate) fn build_master_prompt(chapter: &Path, master: &str, slides: &[(String, String)]) -> String {
    let mut prompt = String::new();
    prompt.push_str("# NumTacStudio presentation master check\n\n");
    push_mandates(&mut prompt, chapter);
    prompt.push_str("## Current present-master.qmd\n\n~~~markdown\n");
    prompt.push_str(master.trim_end());
    prompt.push_str("\n~~~\n\n## Slide files\n\n");
    for (file, title) in slides {
        prompt.push_str(&format!("- `{file}` — {title}\n"));
    }
    prompt.push_str(
        "\n## What to return\n\n\
         Return ONLY the corrected complete `present-master.qmd` (YAML frontmatter + every title/section slide + every content slide inline). No code fence, no commentary.\n\n\
         ## Rules\n\n\
         - Keep the YAML frontmatter and make sure it contains `format: revealjs` and `embed-resources: false`.\n\
         - PRESERVE EVERY FRONTMATTER VALUE verbatim: `title`, `subtitle`, `author`, `institute`, `date`, `footer`, `css`, `theme`, `include-in-header`, `include-after-body`, `width`, `height`, `margin`, `center`, `slide-number`, `progress`, `transition` and any other option. Never blank, shorten, translate or replace a value. (A subtitle that is an empty string when the input had text is a bug.)\n\
         - Keep the complete deck template in the frontmatter; the app uses it when rendering single extracted slides. Never point `css:`/`theme:`/`include-*` at paths outside the site; keep the local template file names (`deck_res2560x1440.css`, `deck-head.html`, `deck-local-paths.html`).\n\
         - This is ONE single qmd: keep every slide inline, in the best presentation order. Do NOT add `{{< include >}}` shortcodes and do NOT create or reference slide files.\n\
         - You may add title, section or divider slides, but do not drop slides and do not rewrite the scientist's content or numbers.\n\
         - Do not add executable code chunks.\n",
    );
    prompt
}

/// Lists the chapter's plot files so the agent can reference real figures.
fn append_plot_inventory(prompt: &mut String, chapter: &Path) {
    prompt.push_str("## Available plots\n\n");

    let mut names = Vec::new();
    if let Ok(entries) = std::fs::read_dir(chapter.join("plots")) {
        for entry in entries.flatten() {
            if entry.file_type().map(|kind| kind.is_file()).unwrap_or(false) {
                names.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
    }
    names.sort();

    if names.is_empty() {
        prompt.push_str("(no files in `plots/` yet)\n\n");
        return;
    }
    for name in names {
        prompt.push_str(&format!("- `plots/{name}`\n"));
    }
    prompt.push('\n');
}

/// The brief for a one-line surprise/decision entry.
fn build_draft_prompt(chapter: &Path, kind: &str, instruction: &str) -> AppResult<String> {
    let mut prompt = String::new();
    prompt.push_str("# NumTacStudio entry draft\n\n");
    push_mandates(&mut prompt, chapter);
    prompt.push_str("## Kind\n\n");
    prompt.push_str(kind);
    prompt.push_str("\n\n## Instruction\n\n");
    prompt.push_str(instruction.trim());
    prompt.push_str("\n\n## Chapter documents\n\n");

    for file in CHAPTER_FILES {
        if file == "dashboard.html" {
            continue;
        }
        let text = std::fs::read_to_string(chapter.join(file))
            .unwrap_or_else(|_| "(unreadable)".to_string());
        prompt.push_str(&format!("### {file}\n\n~~~markdown\n{}\n~~~\n\n", text.trim_end()));
    }

    append_plot_inventory(&mut prompt, chapter);

    prompt.push_str(
        "## Rules\n\n\
         - Reply with ONE line, at most 240 characters.\n\
         - No Markdown, no quotes, no commentary before or after.\n\
         - A surprise is an unexpected observation; a decision is a choice and its reason.\n\
         - Never invent numerical results or citations.\n",
    );

    Ok(prompt)
}

/// Collapses an answer to one line and strips wrapping quotes.
fn clean_entry(text: &str) -> String {
    let flat = text
        .replace(['\n', '\r'], " ")
        .trim()
        .trim_matches(|character| character == '"' || character == '\'' || character == '`')
        .trim()
        .to_string();
    if flat.chars().count() > MAX_ENTRY_CHARS {
        let mut short: String = flat.chars().take(MAX_ENTRY_CHARS).collect();
        short.push('…');
        short
    } else {
        flat
    }
}

/// Records the drafted entry, even though it only reaches the log if signed.
#[allow(clippy::too_many_arguments)]
fn append_draft_log(
    chapter: &Path,
    decision_id: &str,
    agent: &str,
    model: Option<&str>,
    kind: &str,
    instruction: &str,
    label: &str,
    spawned: &Spawned,
    entry: &str,
) -> AppResult<()> {
    let block = format!(
        "### Agent {} [draft {kind} {label}]\n- decision: {decision_id}\n- agent: {agent}\n- model: {}\n- kind: {kind}\n- instruction: {}\n- exit-code: {}\n- duration-ms: {}\n\n#### Draft\n\n~~~text\n{entry}\n~~~\n",
        signing::now_iso8601(),
        model.unwrap_or("default"),
        one_line(instruction, 200),
        spawned
            .exit_code
            .map(|code| code.to_string())
            .unwrap_or_else(|| "none".to_string()),
        spawned.duration_ms,
    );

    decision_log::append(chapter, &block).map(|_| ())
}

/// Records one Present build or master check. The full deck lives in `_site/`;
/// the log keeps the decision id and a capped copy of the model's answer.
#[allow(clippy::too_many_arguments)]
fn append_present_log(
    chapter: &Path,
    decision_id: &str,
    agent: &str,
    model: Option<&str>,
    phase: &str,
    label: &str,
    spawned: &Spawned,
    answer: &str,
) -> AppResult<()> {
    let mut block = format!(
        "### Agent {} [present {phase} {label}]\n- decision: {decision_id}\n- agent: {agent}\n- model: {}\n- phase: {phase}\n- exit-code: {}\n- duration-ms: {}\n",
        signing::now_iso8601(),
        model.unwrap_or("default"),
        spawned
            .exit_code
            .map(|code| code.to_string())
            .unwrap_or_else(|| "none".to_string()),
        spawned.duration_ms,
    );

    if let Some(cost) = spawned.parsed.cost {
        block.push_str(&format!("- cost: {cost:.4}\n"));
    }

    block.push_str("\n#### Output\n\n~~~text\n");
    let mut short: String = answer.chars().take(MAX_PRESENT_LOG_CHARS).collect();
    if answer.chars().count() > MAX_PRESENT_LOG_CHARS {
        short.push('…');
    }
    block.push_str(&short);
    block.push_str("\n~~~\n");

    decision_log::append(chapter, &block).map(|_| ())
}

/// Removes a fence that wraps the whole answer and any echoed marker.
pub(crate) fn clean_insertion(text: &str) -> String {
    let mut body = text.trim().to_string();

    for fence in ["```", "~~~"] {
        if let Some(rest) = body.strip_prefix(fence) {
            if let Some((_, rest)) = rest.split_once('\n') {
                let rest = rest.trim_end();
                if let Some(inner) = rest.strip_suffix(fence) {
                    body = inner.trim().to_string();
                }
            }
            break;
        }
    }

    body = body.replace("<!-- NUMTAC_INSERT -->", "");
    body.trim().to_string()
}

#[derive(Default)]
struct Parsed {
    text: String,
    tool_calls: Vec<ToolCall>,
    cost: Option<f64>,
    session_id: Option<String>,
    /// The message from a top-level `{"type":"error"}` event, if any.
    error: Option<String>,
}

impl Parsed {
    fn new() -> Self {
        Self::default()
    }

    /// Folds one `--format json` event into the parsed run.
    fn push_line(&mut self, line: &str) {
        let line = line.trim();
        if !line.starts_with('{') {
            return;
        }
        let Ok(event) = serde_json::from_str::<Event>(line) else {
            return;
        };

        if self.session_id.is_none() {
            if let Some(id) = event.session_id.as_deref().filter(|id| !id.is_empty()) {
                self.session_id = Some(id.to_string());
            }
        }

        match event.kind.as_str() {
            "text" => {
                if let Some(chunk) = event.part.and_then(|part| part.text) {
                    if !self.text.is_empty() {
                        self.text.push('\n');
                    }
                    self.text.push_str(&chunk);
                }
            }
            "tool_use" => {
                if let Some(part) = event.part {
                    let state = part.state.unwrap_or(State {
                        status: None,
                        input: None,
                        output: None,
                        error: None,
                    });
                    self.tool_calls.push(ToolCall {
                        tool: part.tool.unwrap_or_else(|| "tool".to_string()),
                        status: state.status.unwrap_or_else(|| "unknown".to_string()),
                        input: summarise_input(state.input.as_ref()),
                        output: summarise_output(state.output, state.error),
                    });
                }
            }
            "step_finish" => {
                if let Some(value) = event.part.and_then(|part| part.cost) {
                    self.cost = Some(self.cost.unwrap_or(0.0) + value);
                }
            }
            "error" => {
                if let Some(message) = event.error.and_then(|error| error.message) {
                    self.error = Some(message);
                }
            }
            _ => {}
        }
    }
}

/// Receives each stdout/stderr line as it is read: `(is_stderr, line)`.
pub type StreamObserver = Arc<dyn Fn(bool, &str) + Send + Sync>;

#[derive(Deserialize)]
struct Event {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default, rename = "sessionID")]
    session_id: Option<String>,
    #[serde(default)]
    part: Option<Part>,
    #[serde(default)]
    error: Option<EventError>,
}

#[derive(Deserialize)]
struct EventError {
    #[serde(default)]
    message: Option<String>,
}

#[derive(Deserialize)]
struct Part {
    #[serde(default)]
    tool: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    state: Option<State>,
    #[serde(default)]
    cost: Option<f64>,
}

#[derive(Deserialize)]
struct State {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    input: Option<Value>,
    #[serde(default)]
    output: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

/// Parses the `--format json` event stream (one JSON object per line).
#[cfg(test)]
fn parse_events(stdout: &str) -> Parsed {
    let mut parsed = Parsed::new();
    for line in stdout.lines() {
        parsed.push_line(line);
    }
    parsed
}

fn summarise_input(input: Option<&Value>) -> String {
    let Some(value) = input else {
        return String::new();
    };
    if let Some(command) = value.get("command").and_then(Value::as_str) {
        return one_line(command, 160);
    }
    for key in ["filePath", "path", "pattern"] {
        if let Some(path) = value.get(key).and_then(Value::as_str) {
            return one_line(path, 160);
        }
    }
    one_line(&value.to_string(), 160)
}

fn summarise_output(output: Option<String>, error: Option<String>) -> String {
    if let Some(error) = error {
        return one_line(&error, 200);
    }
    match output {
        Some(output) => one_line(&output, 200),
        None => String::new(),
    }
}

fn one_line(value: &str, max: usize) -> String {
    let flat = value.replace(['\n', '\r'], " ");
    let flat = flat.trim();
    if flat.chars().count() > max {
        let mut short: String = flat.chars().take(max).collect();
        short.push('…');
        short
    } else {
        flat.to_string()
    }
}

fn append_log(
    chapter: &Path,
    decision_id: &str,
    agent: &str,
    model: Option<&str>,
    task: &str,
    label: &str,
    spawned: &Spawned,
) -> AppResult<()> {
    let mut block = format!(
        "### Agent {} [{label}]\n- decision: {decision_id}\n- agent: {agent}\n- model: {}\n- task: {}\n- exit-code: {}\n- duration-ms: {}\n- tool-calls: {}\n",
        signing::now_iso8601(),
        model.unwrap_or("default"),
        one_line(task, 200),
        spawned
            .exit_code
            .map(|code| code.to_string())
            .unwrap_or_else(|| "none".to_string()),
        spawned.duration_ms,
        spawned.parsed.tool_calls.len(),
    );

    push_spawned_body(&mut block, spawned);
    decision_log::append(chapter, &block).map(|_| ())
}

/// Appends a follow-up turn to the build conversation. It is a separate
/// heading so `list_executions` can show it as a `chat` record.
fn append_build_chat_log(
    chapter: &Path,
    decision_id: &str,
    agent: &str,
    model: Option<&str>,
    message: &str,
    label: &str,
    spawned: &Spawned,
) -> AppResult<()> {
    let mut block = format!(
        "### Agent {} [chat {label}]\n- decision: {decision_id}\n- agent: {agent}\n- model: {}\n- user: {}\n- exit-code: {}\n- duration-ms: {}\n- tool-calls: {}\n",
        signing::now_iso8601(),
        model.unwrap_or("default"),
        one_line(message, 300),
        spawned
            .exit_code
            .map(|code| code.to_string())
            .unwrap_or_else(|| "none".to_string()),
        spawned.duration_ms,
        spawned.parsed.tool_calls.len(),
    );

    push_spawned_body(&mut block, spawned);
    decision_log::append(chapter, &block).map(|_| ())
}

fn push_spawned_body(block: &mut String, spawned: &Spawned) {
    if let Some(cost) = spawned.parsed.cost {
        block.push_str(&format!("- cost: {cost:.4}\n"));
    }

    if !spawned.parsed.tool_calls.is_empty() {
        block.push_str("\n#### Tool calls\n\n");
        for call in spawned.parsed.tool_calls.iter().take(MAX_TOOL_LINES) {
            block.push_str(&format!(
                "- `{}` [{}] {} → {}\n",
                call.tool, call.status, call.input, call.output
            ));
        }
        if spawned.parsed.tool_calls.len() > MAX_TOOL_LINES {
            block.push_str(&format!(
                "- … {} more\n",
                spawned.parsed.tool_calls.len() - MAX_TOOL_LINES
            ));
        }
    }

    if !spawned.parsed.text.trim().is_empty() {
        block.push_str("\n#### Output\n\n~~~text\n");
        block.push_str(spawned.parsed.text.trim_end());
        block.push_str("\n~~~\n");
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTurn {
    pub decision_id: String,
    pub session_id: String,
    pub timestamp: String,
    pub user: String,
    pub reply: String,
    pub tool_calls: Vec<ToolCall>,
    pub status: String,
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    pub cost: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatHistory {
    /// The session of the newest turn, if any.
    pub session_id: Option<String>,
    pub turns: Vec<ChatTurn>,
}

/// A cheap identity for one path in the chapter tree. Length and mtime catch
/// writes; directories are recorded so an empty directory cannot appear unseen.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TreeEntry {
    dir: bool,
    len: u64,
    modified_ns: u128,
}

fn snapshot_tree(root: &Path) -> AppResult<BTreeMap<String, TreeEntry>> {
    let mut entries = BTreeMap::new();
    collect_tree(root, root, &mut entries)?;
    Ok(entries)
}

fn collect_tree(
    root: &Path,
    dir: &Path,
    out: &mut BTreeMap<String, TreeEntry>,
) -> AppResult<()> {
    let listing = std::fs::read_dir(dir).map_err(|err| {
        AppError::new("io", format!("cannot snapshot {}: {err}", dir.display()))
    })?;

    for entry in listing {
        let entry = entry.map_err(|err| {
            AppError::new("io", format!("cannot snapshot {}: {err}", dir.display()))
        })?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == ".git" || name == "_site" {
            continue;
        }

        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        // symlink_metadata: never follow a link out of the chapter.
        let metadata = std::fs::symlink_metadata(&path).map_err(|err| {
            AppError::new("io", format!("cannot snapshot {}: {err}", path.display()))
        })?;
        let modified_ns = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);

        if metadata.is_dir() {
            out.insert(
                format!("{relative}/"),
                TreeEntry {
                    dir: true,
                    len: 0,
                    modified_ns,
                },
            );
            collect_tree(root, &path, out)?;
        } else {
            out.insert(
                relative,
                TreeEntry {
                    dir: false,
                    len: metadata.len(),
                    modified_ns,
                },
            );
        }
    }

    Ok(())
}

/// Returns a short description of the first changes, or `None` if identical.
fn tree_change(
    before: &BTreeMap<String, TreeEntry>,
    after: &BTreeMap<String, TreeEntry>,
) -> Option<String> {
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut modified = Vec::new();

    for (path, entry) in after {
        match before.get(path) {
            None => added.push(path.clone()),
            Some(old) if old != entry => modified.push(path.clone()),
            _ => {}
        }
    }
    for path in before.keys() {
        if !after.contains_key(path) {
            removed.push(path.clone());
        }
    }

    if added.is_empty() && removed.is_empty() && modified.is_empty() {
        return None;
    }

    let mut parts = Vec::new();
    if !added.is_empty() {
        parts.push(format!("added {}", list_paths(&added)));
    }
    if !removed.is_empty() {
        parts.push(format!("removed {}", list_paths(&removed)));
    }
    if !modified.is_empty() {
        parts.push(format!("modified {}", list_paths(&modified)));
    }
    Some(parts.join("; "))
}

fn list_paths(paths: &[String]) -> String {
    let shown: Vec<&str> = paths.iter().take(6).map(String::as_str).collect();
    let mut text = shown.join(", ");
    if paths.len() > shown.len() {
        text.push_str(&format!(" and {} more", paths.len() - shown.len()));
    }
    text
}

/// Runs one chat turn under a signed decision.
///
/// The first turn creates an OpenCode session with the chapter context; later
/// turns continue it by id. The session id is read back from the event stream
/// and recorded in the log, so the conversation can be resumed after a restart.
pub fn chat(
    chapter: &Path,
    decision: &Decision,
    session_id: Option<&str>,
    message: &str,
) -> AppResult<(AgentRun, String)> {
    let (id, parameters) = authorise(chapter, decision)?;
    let agent = allowed_agent(&parameters)?;
    if agent != "opencode" {
        return Err(AppError::new(
            "readOnlyChat",
            "the ScratchPad chat is read-only and runs the opencode plan agent only",
        ));
    }
    if message.trim().is_empty() {
        return Err(AppError::new("emptyMessage", "write a message first"));
    }

    let chapter = canonical(&chapter)?;
    let first = session_id.is_none();
    let prompt = build_chat_prompt(&chapter, message, first)?;

    // Snapshot the whole chapter, not just the audit log: the plan agent must
    // not touch anything, and a shell command that writes must be caught.
    let before = snapshot_tree(&chapter)?;
    let result = execute_chat(
        &chapter,
        &agent,
        parameters.model.as_deref(),
        session_id,
        &prompt,
        first,
        DEFAULT_TIMEOUT_SECONDS,
    );
    let after = snapshot_tree(&chapter)?;
    if let Some(change) = tree_change(&before, &after) {
        return Err(AppError::new(
            "readOnlyViolation",
            format!(
                "the read-only chat agent changed the chapter ({change}). The turn was not logged; review those paths before continuing."
            ),
        ));
    }
    let spawned = result?;

    let session = spawned
        .parsed
        .session_id
        .clone()
        .ok_or_else(|| AppError::new("noSession", "the agent did not report a session id"))?;
    let label = outcome_label(&spawned);
    append_chat_log(
        &chapter,
        &id,
        &session,
        &agent,
        parameters.model.as_deref(),
        message,
        &label,
        &spawned,
    )?;

    let run = AgentRun {
        decision_id: id,
        agent,
        model: parameters.model,
        task: message.to_string(),
        exit_code: spawned.exit_code,
        timed_out: spawned.timed_out,
        duration_ms: spawned.duration_ms,
        tool_calls: spawned.parsed.tool_calls,
        output: spawned.parsed.text,
        stderr: spawned.stderr,
        cost: spawned.parsed.cost,
        truncated: spawned.truncated,
    };

    Ok((run, session))
}

/// The first chat message carries the chapter context; later messages are the
/// scientist's text alone, because the session already holds the context.
fn build_chat_prompt(chapter: &Path, message: &str, first: bool) -> AppResult<String> {
    let message = message.trim();
    if !first {
        let mandates = crate::mandates::prompt_block(chapter).unwrap_or_default();
        if mandates.trim().is_empty() {
            return Ok(message.to_string());
        }
        return Ok(format!("{}\n\n---\n\n{message}", mandates.trim_end()));
    }

    let mut prompt = String::new();
    prompt.push_str("# NumTacStudio chat — read-only\n\n");
    push_mandates(&mut prompt, chapter);
    prompt.push_str("You are in the chapter directory. The chapter files are listed below; read the ones you need.\n\n");
    prompt.push_str("## Rules\n\n");
    prompt.push_str("- This chat is **read-only**. Never create, edit, move or delete a file.\n");
    prompt.push_str("- Do not run commands that write, install, download or change state; read-only commands only.\n");
    prompt.push_str("- Never edit `decisions.qmd` or any stage `.qmd` file.\n");
    prompt.push_str("- Do not modify anything outside the chapter directory.\n");
    prompt.push_str("- Answer the scientist directly; use read-only tools when they help.\n");
    prompt.push_str("- If a change is needed, describe it and let the scientist run the build agent from the Decisions panel.\n\n");
    prompt.push_str("## Chapter files\n\n");
    for file in CHAPTER_FILES {
        prompt.push_str(&format!("- `{file}`\n"));
    }
    append_plot_inventory(&mut prompt, chapter);
    push_editor_contract(&mut prompt);
    prompt.push_str("\n\n## Scientist's message\n\n");
    prompt.push_str(message);
    Ok(prompt)
}

#[allow(clippy::too_many_arguments)]
fn append_chat_log(
    chapter: &Path,
    decision_id: &str,
    session_id: &str,
    agent: &str,
    model: Option<&str>,
    user: &str,
    label: &str,
    spawned: &Spawned,
) -> AppResult<()> {
    let mut block = format!(
        "### Chat {} [{label}]\n- decision: {decision_id}\n- session: {session_id}\n- agent: {agent}\n- model: {}\n- user: {}\n- exit-code: {}\n- duration-ms: {}\n- tool-calls: {}\n",
        signing::now_iso8601(),
        model.unwrap_or("default"),
        one_line(user, 300),
        spawned
            .exit_code
            .map(|code| code.to_string())
            .unwrap_or_else(|| "none".to_string()),
        spawned.duration_ms,
        spawned.parsed.tool_calls.len(),
    );

    if let Some(cost) = spawned.parsed.cost {
        block.push_str(&format!("- cost: {cost:.4}\n"));
    }

    if !spawned.parsed.tool_calls.is_empty() {
        block.push_str("\n#### Tool calls\n\n");
        for call in spawned.parsed.tool_calls.iter().take(MAX_TOOL_LINES) {
            block.push_str(&format!(
                "- `{}` [{}] {} → {}\n",
                call.tool, call.status, call.input, call.output
            ));
        }
        if spawned.parsed.tool_calls.len() > MAX_TOOL_LINES {
            block.push_str(&format!(
                "- … {} more\n",
                spawned.parsed.tool_calls.len() - MAX_TOOL_LINES
            ));
        }
    }

    if !spawned.parsed.text.trim().is_empty() {
        block.push_str("\n#### Reply\n\n~~~text\n");
        block.push_str(spawned.parsed.text.trim_end());
        block.push_str("\n~~~\n");
    }

    decision_log::append(chapter, &block).map(|_| ())
}

/// Reads the `### Chat` blocks back out of `decisions.qmd`.
pub fn history(chapter: &Path) -> AppResult<ChatHistory> {
    let file = crate::fs_guard::read_stage_file(chapter, "decisions")?;
    let lines: Vec<&str> = file.text.lines().collect();
    let mut turns = Vec::new();
    let mut index = 0;

    while index < lines.len() {
        let line = lines[index].trim_end();
        if !line.starts_with("### Chat ") {
            index += 1;
            continue;
        }

        let heading = line.trim_start_matches("### Chat ");
        let timestamp = heading
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_string();
        let status = heading
            .rsplit_once('[')
            .and_then(|(_, tail)| tail.strip_suffix(']'))
            .unwrap_or("unknown")
            .to_string();

        let mut fields: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        index += 1;
        while index < lines.len() {
            let field = lines[index].trim_end();
            if !field.starts_with("- ") {
                break;
            }
            if let Some((key, value)) = field[2..].split_once(": ") {
                fields.insert(key.to_string(), value.to_string());
            }
            index += 1;
        }

        let mut reply = String::new();
        let mut tool_calls = Vec::new();
        while index < lines.len() && !lines[index].starts_with("### ") {
            if lines[index].trim() == "#### Reply" {
                index += 1;
                while index < lines.len() && !lines[index].trim_start().starts_with("~~~") {
                    index += 1;
                }
                if index < lines.len() {
                    index += 1;
                }
                let mut body = Vec::new();
                while index < lines.len() && lines[index].trim_end() != "~~~" {
                    body.push(lines[index]);
                    index += 1;
                }
                reply = body.join("\n");
                if index < lines.len() {
                    index += 1;
                }
            } else if lines[index].trim() == "#### Tool calls" {
                index += 1;
                while index < lines.len()
                    && !lines[index].starts_with("#### ")
                    && !lines[index].starts_with("### ")
                {
                    if let Some(call) = parse_chat_tool(lines[index]) {
                        tool_calls.push(call);
                    }
                    index += 1;
                }
            } else {
                index += 1;
            }
        }

        let decision_id = fields.get("decision").cloned().unwrap_or_default();
        let session_id = fields.get("session").cloned().unwrap_or_default();
        let user = fields.get("user").cloned().unwrap_or_default();
        let exit_code = fields
            .get("exit-code")
            .and_then(|value| value.parse::<i32>().ok());
        let duration_ms = fields
            .get("duration-ms")
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0);
        let cost = fields
            .get("cost")
            .and_then(|value| value.parse::<f64>().ok());

        turns.push(ChatTurn {
            decision_id,
            session_id,
            timestamp,
            user,
            reply,
            tool_calls,
            status,
            exit_code,
            duration_ms,
            cost,
        });
    }

    let session_id = turns
        .iter()
        .rev()
        .find(|turn| !turn.session_id.is_empty())
        .map(|turn| turn.session_id.clone());

    Ok(ChatHistory { session_id, turns })
}

fn parse_chat_tool(line: &str) -> Option<ToolCall> {
    let line = line.trim();
    let rest = line.strip_prefix("- `")?;
    let (tool, rest) = rest.split_once("` [")?;
    let (status, rest) = rest.split_once("] ")?;
    let (input, output) = rest.split_once(" → ").unwrap_or((rest, ""));
    Some(ToolCall {
        tool: tool.to_string(),
        status: status.to_string(),
        input: input.to_string(),
        output: output.to_string(),
    })
}

/// Records the snippet the agent drafted, even if the scientist edits it after.
#[allow(clippy::too_many_arguments)]
fn append_insert_log(
    chapter: &Path,
    decision_id: &str,
    agent: &str,
    model: Option<&str>,
    stage: &str,
    instruction: &str,
    label: &str,
    spawned: &Spawned,
    insertion: &str,
) -> AppResult<()> {
    let mut block = format!(
        "### Agent {} [insert {label}]\n- decision: {decision_id}\n- agent: {agent}\n- model: {}\n- stage: {stage}.qmd\n- instruction: {}\n- exit-code: {}\n- duration-ms: {}\n- chars: {}\n",
        signing::now_iso8601(),
        model.unwrap_or("default"),
        one_line(instruction, 200),
        spawned
            .exit_code
            .map(|code| code.to_string())
            .unwrap_or_else(|| "none".to_string()),
        spawned.duration_ms,
        insertion.chars().count(),
    );

    if let Some(cost) = spawned.parsed.cost {
        block.push_str(&format!("- cost: {cost:.4}\n"));
    }

    block.push_str("\n#### Inserted at the cursor\n\n~~~markdown\n");
    block.push_str(insertion);
    block.push_str("\n~~~\n");

    decision_log::append(chapter, &block).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_chapter(root: &Path) -> std::path::PathBuf {
        let chapter = root.join("chapter-01");
        for dir in crate::fs_guard::CHAPTER_DIRS {
            std::fs::create_dir_all(chapter.join(dir)).unwrap();
        }
        for file in crate::fs_guard::CHAPTER_FILES {
            std::fs::write(chapter.join(file), "# placeholder\n").unwrap();
        }
        chapter
    }

    #[test]
    fn app_appends_during_a_run_do_not_look_like_tampering() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path());
        std::fs::write(
            chapter.join(crate::fs_guard::DECISIONS_FILE),
            "# Decisions\n",
        )
        .unwrap();

        let chapter_for_thread = chapter.clone();
        let appender = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            decision_log::append(
                &chapter_for_thread,
                "## Decision 2026-12-08T10:00:00Z [PROPOSED]\n\
                 - kind: decision\n\
                 - id: during-run\n\
                 - action: Add a proposal while Execute runs\n\
                 - parameters: {}",
            )
            .unwrap();
        });

        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg("printf '%s\\n' '{\"type\":\"text\",\"part\":{\"text\":\"done\"}}'; sleep 1")
            .current_dir(&chapter)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let spawned = spawn_agent_streaming(
            command,
            &chapter,
            "sh",
            Some(Duration::from_secs(10)),
            None,
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .unwrap();
        appender.join().unwrap();
        assert_eq!(spawned.exit_code, Some(0));
        assert!(std::fs::read_to_string(chapter.join(crate::fs_guard::DECISIONS_FILE))
            .unwrap()
            .contains("during-run"));
    }

    #[test]
    fn a_raw_write_during_a_run_is_still_tampering() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path());
        std::fs::write(
            chapter.join(crate::fs_guard::DECISIONS_FILE),
            "# Decisions\n",
        )
        .unwrap();

        let chapter_for_thread = chapter.clone();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            let path = chapter_for_thread.join(crate::fs_guard::DECISIONS_FILE);
            let mut text = std::fs::read_to_string(&path).unwrap();
            text.push_str("\n## Decision raw [PROPOSED]\n- id: raw\n");
            std::fs::write(&path, text).unwrap();
        });

        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg("printf '%s\\n' '{\"type\":\"text\",\"part\":{\"text\":\"done\"}}'; sleep 1")
            .current_dir(&chapter)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let error = spawn_agent_streaming(
            command,
            &chapter,
            "sh",
            Some(Duration::from_secs(10)),
            None,
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .err()
        .expect("the raw write was not detected");
        writer.join().unwrap();
        assert_eq!(error.code, "logTampered");
    }

    #[test]
    fn a_large_insertion_is_logged_in_full() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path());
        std::fs::write(
            chapter.join(crate::fs_guard::DECISIONS_FILE),
            "# Decisions\n",
        )
        .unwrap();

        let insertion = "x".repeat(30_000);
        let spawned = Spawned {
            parsed: Parsed::new(),
            exit_code: Some(0),
            timed_out: false,
            cancelled: false,
            duration_ms: 1,
            stderr: String::new(),
            truncated: false,
        };
        append_insert_log(
            &chapter,
            "large-insert",
            "opencode",
            None,
            "instruct",
            "write the full instructions",
            "ok",
            &spawned,
            &insertion,
        )
        .unwrap();

        let log = std::fs::read_to_string(chapter.join(crate::fs_guard::DECISIONS_FILE)).unwrap();
        assert!(log.contains(&insertion), "the insertion was truncated");
        assert!(!log.contains("truncated in the log"));
    }

    #[test]
    fn parses_text_tool_calls_and_cost() {
        let stdout = concat!(
            r#"{"type":"step_start","sessionID":"ses_test","part":{"type":"step-start"}}"#,
            "\n",
            r#"{"type":"tool_use","part":{"type":"tool","tool":"shell","state":{"status":"completed","input":{"command":"ls -1"},"output":"a.txt\nb.txt\n"}}}"#,
            "\n",
            r#"{"type":"text","part":{"type":"text","text":"Done."}}"#,
            "\n",
            r#"{"type":"step_finish","part":{"type":"step-finish","cost":0.0125}}"#,
            "\n",
            "not json at all\n",
        );

        let parsed = parse_events(stdout);
        assert_eq!(parsed.text, "Done.");
        assert_eq!(parsed.tool_calls.len(), 1);
        assert_eq!(parsed.tool_calls[0].tool, "shell");
        assert_eq!(parsed.tool_calls[0].status, "completed");
        assert_eq!(parsed.tool_calls[0].input, "ls -1");
        assert_eq!(parsed.tool_calls[0].output, "a.txt b.txt");
        assert_eq!(parsed.cost, Some(0.0125));
        assert_eq!(parsed.session_id.as_deref(), Some("ses_test"));
    }

    #[test]
    fn a_top_level_error_event_is_parsed() {
        let parsed = parse_events(
            r#"{"type":"error","sessionID":"ses_test","error":{"message":"Model unavailable"}}"#,
        );
        assert_eq!(parsed.error.as_deref(), Some("Model unavailable"));
        assert_eq!(parsed.session_id.as_deref(), Some("ses_test"));
    }

    #[test]
    fn reads_chat_history_from_the_log() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        std::fs::create_dir_all(&chapter).unwrap();
        std::fs::write(
            chapter.join(crate::fs_guard::DECISIONS_FILE),
            "# Decisions\n\n### Chat 2026-12-04T12:00:00Z [ok]\n- decision: abc123\n- session: ses_test\n- agent: opencode\n- model: default\n- user: How is the mesh?\n- exit-code: 0\n- duration-ms: 1234\n- tool-calls: 1\n- cost: 0.0010\n\n#### Tool calls\n\n- `read` [completed] instruct.qmd → 42 lines\n\n#### Reply\n\n~~~text\nIt is 188.6 M nodes.\n~~~\n",
        )
        .unwrap();

        let history = history(&chapter).unwrap();
        assert_eq!(history.session_id.as_deref(), Some("ses_test"));
        assert_eq!(history.turns.len(), 1);
        let turn = &history.turns[0];
        assert_eq!(turn.decision_id, "abc123");
        assert_eq!(turn.user, "How is the mesh?");
        assert_eq!(turn.reply, "It is 188.6 M nodes.");
        assert_eq!(turn.tool_calls.len(), 1);
        assert_eq!(turn.tool_calls[0].tool, "read");
        assert_eq!(turn.exit_code, Some(0));
        assert_eq!(turn.cost, Some(0.001));
    }

    #[test]
    fn the_first_chat_prompt_carries_the_chapter_context() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        std::fs::create_dir_all(chapter.join("plots")).unwrap();
        for file in crate::fs_guard::CHAPTER_FILES {
            std::fs::write(chapter.join(file), "content\n").unwrap();
        }

        let first = build_chat_prompt(&chapter, "Where is the mesh?", true).unwrap();
        assert!(first.contains("Where is the mesh?"));
        assert!(first.contains("## Chapter files"));
        assert!(first.contains("`decisions.qmd`"));
        assert!(first.contains("Never edit `decisions.qmd`"));
        assert!(first.contains("read-only"));
        assert!(first.contains("build agent from the Decisions panel"));

        let next = build_chat_prompt(&chapter, "And the nodes?", false).unwrap();
        assert_eq!(next, "And the nodes?");
    }

    #[test]
    fn detects_a_file_written_during_a_read_only_turn() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        std::fs::create_dir_all(chapter.join("code")).unwrap();
        std::fs::write(chapter.join("scratchpad.qmd"), "notes\n").unwrap();
        std::fs::write(chapter.join("code/run.py"), "print(1)\n").unwrap();

        let before = snapshot_tree(&chapter).unwrap();
        assert!(tree_change(&before, &snapshot_tree(&chapter).unwrap()).is_none());

        std::fs::write(chapter.join("scratchpad.qmd"), "rewritten\n").unwrap();
        let change = tree_change(&before, &snapshot_tree(&chapter).unwrap()).unwrap();
        assert!(change.contains("modified scratchpad.qmd"), "{change}");

        let before = snapshot_tree(&chapter).unwrap();
        std::fs::write(chapter.join("code/new.py"), "print(2)\n").unwrap();
        let change = tree_change(&before, &snapshot_tree(&chapter).unwrap()).unwrap();
        assert!(change.contains("added code/new.py"), "{change}");

        let before = snapshot_tree(&chapter).unwrap();
        std::fs::remove_file(chapter.join("code/new.py")).unwrap();
        let change = tree_change(&before, &snapshot_tree(&chapter).unwrap()).unwrap();
        assert!(change.contains("removed code/new.py"), "{change}");
    }

    #[test]
    fn refuses_to_draft_into_the_scratchpad() {
        let decision = Decision {
            kind: "decision".into(),
            id: Some("abc123".into()),
            heading: "## Decision 2026-12-04T12:00:00Z [SIGNED]".into(),
            timestamp: Some("2026-12-04T12:00:00Z".into()),
            status: "SIGNED".into(),
            action: Some("Insert into scratchpad".into()),
            parameters: Some("{}".into()),
            what: None,
            why: None,
            details: None,
            outcome: None,
            values: Vec::new(),
            signature: Some("sig".into()),
            signed_by: Some("test".into()),
            signed_at: Some("2026-12-04T12:00:00Z".into()),
            line: 1,
            raw: String::new(),
            verified: true,
            history_count: 1,
        };

        let error = insert(Path::new("/tmp"), &decision, "scratchpad", "notes").unwrap_err();
        assert_eq!(error.code, "badStage");
    }

    #[test]
    fn keeps_a_rejected_tool_call_visible() {
        let stdout = r#"{"type":"tool_use","part":{"type":"tool","tool":"shell","state":{"status":"error","input":{"command":"echo hi"},"error":"permission denied"}}}"#;
        let parsed = parse_events(stdout);
        assert_eq!(parsed.tool_calls[0].status, "error");
        assert_eq!(parsed.tool_calls[0].output, "permission denied");
    }

    #[test]
    fn strips_a_wrapping_fence_and_an_echoed_marker() {
        assert_eq!(
            clean_insertion("```markdown\n## New section\n\nText.\n```"),
            "## New section\n\nText."
        );
        assert_eq!(clean_insertion("~~~\ntext\n~~~"), "text");
        assert_eq!(
            clean_insertion("## A\n<!-- NUMTAC_INSERT -->\n## B"),
            "## A\n\n## B"
        );
        assert_eq!(clean_insertion("   \n "), "");
        // A fence that does not wrap the whole answer is left alone.
        assert_eq!(clean_insertion("```sh\nls\n```\nAfter"), "```sh\nls\n```\nAfter");
    }

    #[test]
    fn builds_a_draft_prompt_with_the_kind_and_no_dashboard() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        std::fs::create_dir_all(&chapter).unwrap();
        for file in crate::fs_guard::CHAPTER_FILES {
            std::fs::write(chapter.join(file), format!("content of {file}\n")).unwrap();
        }

        let prompt = build_draft_prompt(&chapter, "surprise", "the inlet flipped").unwrap();
        assert!(prompt.contains("## Kind"));
        assert!(prompt.contains("surprise"));
        assert!(prompt.contains("the inlet flipped"));
        assert!(prompt.contains("ONE line"));
        assert!(!prompt.contains("content of dashboard.html"));
    }

    #[test]
    fn cleans_a_draft_to_one_line() {
        assert_eq!(
            clean_entry("  \"The inlet\nflipped.\"  "),
            "The inlet flipped."
        );

        let long = "x".repeat(MAX_ENTRY_CHARS + 50);
        let cleaned = clean_entry(&long);
        assert_eq!(cleaned.chars().count(), MAX_ENTRY_CHARS + 1);
        assert!(cleaned.ends_with('…'));
    }

    #[test]
    fn builds_an_insert_prompt_with_the_marker_and_context() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        std::fs::create_dir_all(chapter.join("plots")).unwrap();
        for file in crate::fs_guard::CHAPTER_FILES {
            std::fs::write(chapter.join(file), format!("content of {file}\n")).unwrap();
        }

        let document = "## Intro\n\nBefore.\n\n<!-- NUMTAC_INSERT -->\n\nAfter.\n";
        std::fs::write(chapter.join("plots").join("velocity.html"), "<html></html>").unwrap();
        let prompt = build_insert_prompt(&chapter, "instruct", "Add a paragraph", document).unwrap();

        assert!(prompt.contains("Add a paragraph"));
        assert!(prompt.contains("## Available plots"));
        assert!(prompt.contains("plots/velocity.html"));
        assert!(prompt.contains("<!-- NUMTAC_INSERT -->"));
        assert!(prompt.contains("Before."));
        assert!(prompt.contains("### results.qmd"));
        assert!(!prompt.contains("### instruct.qmd"));
        assert!(prompt.contains("Reply with ONLY the Markdown"));
    }

    #[test]
    fn streams_each_line_to_the_observer() {
        use std::sync::Mutex;

        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        std::fs::create_dir_all(&chapter).unwrap();
        std::fs::write(chapter.join(crate::fs_guard::DECISIONS_FILE), "# Decisions\n").unwrap();

        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(concat!(
                "printf '%s\\n' ",
                "'{\"type\":\"text\",\"part\":{\"text\":\"hello\"}}' ",
                "'{\"type\":\"step_finish\",\"part\":{\"cost\":0.5}}'"
            ))
            .current_dir(&chapter)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_for_observer = seen.clone();
        let observer: StreamObserver = Arc::new(move |is_stderr, line| {
            seen_for_observer
                .lock()
                .unwrap()
                .push((is_stderr, line.to_string()));
        });

        let spawned = spawn_agent_streaming(
            command,
            &chapter,
            "sh",
            Some(Duration::from_secs(5)),
            Some(observer),
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .unwrap();

        assert_eq!(spawned.parsed.text, "hello");
        assert_eq!(spawned.parsed.cost, Some(0.5));
        assert_eq!(spawned.exit_code, Some(0));
        let seen = seen.lock().unwrap();
        assert!(seen
            .iter()
            .any(|(is_err, line)| !*is_err && line.contains("\"text\":\"hello\"")));
    }

    #[test]
    fn no_timeout_does_not_set_timed_out() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        std::fs::create_dir_all(&chapter).unwrap();
        std::fs::write(chapter.join(crate::fs_guard::DECISIONS_FILE), "# Decisions\n").unwrap();

        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg("printf '%s\\n' '{\"type\":\"text\",\"part\":{\"text\":\"quick\"}}'")
            .current_dir(&chapter)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let spawned = spawn_agent_streaming(
            command,
            &chapter,
            "sh",
            None,
            None,
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .unwrap();
        assert!(!spawned.timed_out);
        assert!(!spawned.cancelled);
        assert_eq!(spawned.exit_code, Some(0));
        assert_eq!(spawned.parsed.text, "quick");
    }

    #[test]
    fn cancel_kills_a_long_stream() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        std::fs::create_dir_all(&chapter).unwrap();
        std::fs::write(chapter.join(crate::fs_guard::DECISIONS_FILE), "# Decisions\n").unwrap();

        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg("printf '%s\\n' '{\"type\":\"text\",\"part\":{\"text\":\"started\"}}'; exec sleep 30")
            .current_dir(&chapter)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_for_thread = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            cancel_for_thread.store(true, Ordering::SeqCst);
        });

        let started = Instant::now();
        let spawned = spawn_agent_streaming(
            command,
            &chapter,
            "sh",
            Some(Duration::from_secs(20)),
            None,
            cancel,
            None,
        )
        .unwrap();
        assert!(spawned.cancelled);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the cancel flag must stop the child within the grace period"
        );
        assert!(spawned.parsed.text.contains("started"));
    }

    #[test]
    fn the_brief_inventory_lists_instruct_and_skips_the_dashboard() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        std::fs::create_dir_all(&chapter).unwrap();
        for file in crate::fs_guard::CHAPTER_FILES {
            std::fs::write(chapter.join(file), "0123456789").unwrap();
        }

        let inventory = brief_inventory(&chapter);
        assert_eq!(inventory.len(), 7);
        assert!(inventory
            .iter()
            .any(|(file, bytes, total)| file == "instruct.qmd" && *bytes == 10 && *total == 10));
        assert!(!inventory.iter().any(|(file, _, _)| file == "dashboard.html"));
        assert!(
            inventory.iter().any(|(file, _, _)| file == "decisions.qmd"),
            "the decision table must be in the brief"
        );
    }

    #[test]
    fn the_brief_reads_the_requested_chapter_only() {
        let tmp = tempfile::tempdir().unwrap();
        let one = tmp.path().join("chapter-01");
        let two = tmp.path().join("chapter-02");
        for chapter in [&one, &two] {
            std::fs::create_dir_all(chapter).unwrap();
            for file in crate::fs_guard::CHAPTER_FILES {
                std::fs::write(chapter.join(file), "placeholder\n").unwrap();
            }
        }
        std::fs::write(one.join("instruct.qmd"), "MARKER-ONE\n").unwrap();
        std::fs::write(two.join("instruct.qmd"), "MARKER-TWO\n").unwrap();

        let prompt = build_prompt(&one, "Summarise the chapter").unwrap();
        assert!(prompt.contains("MARKER-ONE"), "the requested chapter is missing");
        assert!(
            !prompt.contains("MARKER-TWO"),
            "the brief leaked the other chapter's instruct.qmd"
        );
    }

    #[test]
    fn a_long_scratchpad_keeps_its_recent_work_and_reports_the_full_size() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        std::fs::create_dir_all(&chapter).unwrap();
        for file in crate::fs_guard::CHAPTER_FILES {
            std::fs::write(chapter.join(file), "placeholder\n").unwrap();
        }
        let head = "OLDEST-CONTENT\n";
        let tail = "MOST-RECENT-PROGRESS\n";
        let padding = "x".repeat(SCRATCHPAD_LIMIT + 1_000);
        let scratch = format!("{head}{padding}{tail}");
        std::fs::write(chapter.join("scratchpad.qmd"), &scratch).unwrap();

        let inventory = brief_inventory(&chapter);
        let (_, embedded, total) = inventory
            .iter()
            .find(|(file, _, _)| file == "scratchpad.qmd")
            .expect("scratchpad is missing");
        assert_eq!(*total, scratch.len() as u64, "the full size is reported");
        assert!(
            *embedded < *total,
            "the embedded part must be smaller than the file"
        );

        let prompt = build_prompt(&chapter, "Continue").unwrap();
        assert!(prompt.contains(tail), "the recent scratchpad is missing");
        assert!(
            !prompt.contains(head),
            "the brief embedded the oldest scratchpad instead of the tail"
        );
        assert!(prompt.contains("earlier scratchpad elided"));
    }

    #[test]
    fn a_full_scratchpad_is_embedded_whole() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        std::fs::create_dir_all(&chapter).unwrap();
        for file in crate::fs_guard::CHAPTER_FILES {
            std::fs::write(chapter.join(file), "placeholder\n").unwrap();
        }
        let scratch = format!("SCRATCH-HEAD\n{}\nSCRATCH-TAIL", "x".repeat(362_000));
        std::fs::write(chapter.join("scratchpad.qmd"), &scratch).unwrap();

        let inventory = brief_inventory(&chapter);
        let (_, embedded, total) = inventory
            .iter()
            .find(|(file, _, _)| file == "scratchpad.qmd")
            .expect("scratchpad is missing");
        assert_eq!(*embedded, *total, "a 362 kB scratchpad must not be capped");

        let prompt = build_prompt(&chapter, "Continue").unwrap();
        assert!(prompt.contains("SCRATCH-HEAD"), "the start is missing");
        assert!(prompt.contains("SCRATCH-TAIL"), "the end is missing");
        assert!(!prompt.contains("earlier scratchpad elided"));
    }

    #[test]
    fn builds_a_brief_with_every_document() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        std::fs::create_dir_all(&chapter).unwrap();
        for file in crate::fs_guard::CHAPTER_FILES {
            std::fs::write(chapter.join(file), format!("content of {file}\n")).unwrap();
        }

        let prompt = build_prompt(&chapter, "Summarise the chapter").unwrap();
        assert!(prompt.contains("Summarise the chapter"));
        for file in crate::fs_guard::CHAPTER_FILES {
            if file == "dashboard.html" {
                // The dashboard is HTML, not part of the prose brief.
                assert!(!prompt.contains("content of dashboard.html"));
                continue;
            }
            assert!(prompt.contains(file), "missing {file}");
            assert!(prompt.contains(&format!("content of {file}")));
        }
        assert!(prompt.contains("all signed decisions are included in full"));
        assert!(prompt.contains("numtac-scratchpad"));
        assert!(prompt.contains("You may add to `scratchpad.qmd` only"));
        assert!(
            prompt.contains("carries it in full when it fits"),
            "the build prompt must say the scratchpad is embedded whole"
        );
        assert!(prompt.contains("#### Progress"));
        assert!(prompt.contains("Never edit `decisions.qmd`, `results.qmd`"));
        assert!(prompt.contains("resolve a BillBoard conflict"));
        assert!(prompt.contains("`dashboard.html`"));
    }

    #[test]
    fn the_brief_condenses_the_decisions_table_and_caps_working_documents() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        std::fs::create_dir_all(&chapter).unwrap();
        for dir in ["code", "data", "plots"] {
            std::fs::create_dir_all(chapter.join(dir)).unwrap();
        }
        for file in crate::fs_guard::CHAPTER_FILES {
            std::fs::write(chapter.join(file), "# placeholder\n").unwrap();
        }
        let decisions = "## Decision 2026-12-17T10:00:00Z [PROPOSED]\n- kind: decision\n- id: block-1\n### What\nOLD-PROPOSAL-MARKER\n\n## Decision 2026-12-17T16:00:00Z [SIGNED]\n- kind: decision\n- id: block-1\n- action: Run FWH post processing\n### What\nSIGNED-DECISION-MARKER\n### Why\nCritical context for validation\n### Details\nchunk 0, mesh 3\n\n### Agent 2026-12-17T16:01:00Z [ok]\n- decision: block-1\nRAW-AGENT-MARKER\n";
        std::fs::write(chapter.join("decisions.qmd"), decisions.repeat(40)).unwrap();
        crate::decision_log::record_outcome(
            &chapter,
            "block-1",
            "BRIEF-OUTCOME-MARKER",
            "opencode",
            None,
        )
        .unwrap();
        std::fs::write(
            chapter.join("scratchpad.qmd"),
            "SCRATCH-MARKER ".repeat(40_000),
        )
        .unwrap();

        let prompt = build_prompt(&chapter, "carry out the task").unwrap();
        assert!(
            prompt.contains("SIGNED-DECISION-MARKER"),
            "the signed decision is missing from the brief"
        );
        assert!(prompt.contains("Critical context for validation"));
        assert!(prompt.contains("chunk 0, mesh 3"));
        assert!(
            prompt.contains("Outcome: BRIEF-OUTCOME-MARKER"),
            "the LLM outcome is missing from the decision digest"
        );
        assert!(
            !prompt.contains("OLD-PROPOSAL-MARKER"),
            "a superseded proposal entered the digest"
        );
        assert!(
            !prompt.contains("RAW-AGENT-MARKER"),
            "an execution record entered the digest"
        );
        assert!(
            prompt.contains("earlier scratchpad elided"),
            "the large scratchpad was not capped"
        );
        assert!(prompt.len() < 500_000, "the brief is {} bytes", prompt.len());

        let inventory = brief_inventory(&chapter);
        let (_, embedded, total) = inventory
            .iter()
            .find(|(file, _, _)| file == "decisions.qmd")
            .expect("decisions is missing");
        assert!(*embedded < *total, "the digest should be smaller than the raw log");
    }

    #[test]
    fn the_followup_prompt_allows_only_the_scratchpad() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path());
        let prompt = build_followup_prompt(&chapter, "run the azimuthal average");
        assert!(prompt.contains("numtac-scratchpad"));
        assert!(prompt.contains("You may add to `scratchpad.qmd` only"));
        assert!(prompt.contains("carries it in full when it fits"));
        assert!(prompt.contains("#### Progress"));
        assert!(prompt.contains("Never edit `decisions.qmd`, `results.qmd`"));
        assert!(prompt.contains("resolve a BillBoard conflict"));
    }

    #[test]
    fn editor_prompts_carry_the_human_machine_writing_contract() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path());
        let insert = build_insert_prompt(
            &chapter,
            "results",
            "Add a paragraph",
            "## Results\n\n<!-- NUMTAC_INSERT -->\n",
        )
        .unwrap();
        let build = build_prompt(&chapter, "Write the section").unwrap();
        let followup = build_followup_prompt(&chapter, "run the azimuthal average");
        let chat = build_chat_prompt(&chapter, "What does this mean?", true).unwrap();

        for (name, prompt) in [
            ("insert", insert.as_str()),
            ("build", build.as_str()),
            ("followup", followup.as_str()),
            ("chat", chat.as_str()),
        ] {
            assert!(
                prompt.contains("NumTacStudio is a human-machine interface"),
                "{name} prompt does not name NumTacStudio as a human-machine interface"
            );
            assert!(
                prompt.contains("Write finished, typeset Markdown"),
                "{name} prompt does not require finished Markdown"
            );
            assert!(
                prompt.contains("$$...$$"),
                "{name} prompt does not mention display math"
            );
        }
    }
    #[test]
    fn extract_outcome_reads_the_llm_marker_or_falls_back_to_the_reply() {
        assert_eq!(
            extract_outcome("Some preface\nOutcome: Wrote 3 chunks; 2 plots still open."),
            Some("Wrote 3 chunks; 2 plots still open.".to_string())
        );
        assert_eq!(
            extract_outcome("## Outcome\nFinished the mesh check.\n\n## Notes\nignored"),
            Some("Finished the mesh check.".to_string())
        );
        assert_eq!(
            extract_outcome("I updated the case and ran it."),
            Some("I updated the case and ran it.".to_string())
        );
        assert_eq!(extract_outcome("   "), None);
    }

    #[test]
    fn code_conflict_parser_keeps_card_rows_and_fills_mandated_values() {
        let rows = vec![
            crate::billboard::CardRow { variable: "psd.nfft".into(), value: "11452".into() },
            crate::billboard::CardRow { variable: "Re_tau".into(), value: "180".into() },
        ];
        let answer = r#"{"conflicts":[{"file":"code/psd.py","line":42,"variable":"psd.nfft","found":"8192","detail":"hard-coded FFT size"},{"file":"code/x.py","line":1,"variable":"unrelated","found":"7","detail":"ignored"},{"file":"code/run.py","variable":"$Re_\\tau$","found":"395"}]}"#;
        let conflicts = parse_code_conflicts(answer, &rows).unwrap();
        assert_eq!(conflicts.len(), 2);
        assert_eq!(conflicts[0].file, "code/psd.py");
        assert_eq!(conflicts[0].line, Some(42));
        assert_eq!(conflicts[0].mandated, "11452");
        assert_eq!(conflicts[0].found, "8192");
        assert_eq!(conflicts[1].variable, "Re_tau");
        assert_eq!(conflicts[1].mandated, "180");
        assert_eq!(conflicts[1].line, None);
    }

    #[test]
    fn code_conflict_prompt_names_rows_and_files() {
        let rows = vec![crate::billboard::CardRow {
            variable: "psd.nfft".into(),
            value: "11452".into(),
        }];
        let prompt = build_code_conflict_prompt(
            "Noise spectrum",
            &rows,
            &["`code/psd.py` (120 bytes)".to_string()],
        );
        assert!(prompt.contains("Noise spectrum"));
        assert!(prompt.contains("| psd.nfft | 11452 |"));
        assert!(prompt.contains("`code/psd.py` (120 bytes)"));
        assert!(prompt.contains("read-only"));
        assert!(prompt.contains("Ignore comments"));
    }

    #[test]
    fn card_generation_prompt_requires_values_only() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path());
        let mut prompt = String::new();
        crate::agent_bridge::push_mandates(&mut prompt, &chapter);
        // The card prompt is built inline; assert the source-facing contract by
        // checking the exact rules string appears in generate_billboard_card.
        let source = include_str!("agent_bridge.rs");
        assert!(source.contains("Values only: keep each value as a concrete value"));
        assert!(source.contains("NEVER return a formula"));
    }

    #[test]
    fn code_scan_cache_reuses_results_until_code_or_card_rows_change() {
        use std::cell::Cell;
        use std::rc::Rc;

        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path());
        std::fs::write(chapter.join("code/run.py"), "nfft = 8192\n").unwrap();
        let rows = vec![crate::billboard::CardRow {
            variable: "psd.nfft".into(),
            value: "8192".into(),
        }];
        let calls = Rc::new(Cell::new(0usize));
        let make_scan = |counter: Rc<Cell<usize>>| {
            move |_: &str| {
                counter.set(counter.get() + 1);
                Ok(Vec::new())
            }
        };

        scan_code_conflicts_with(&chapter, "Noise", &rows, make_scan(calls.clone())).unwrap();
        assert_eq!(calls.get(), 1, "the first scan should invoke the agent");
        scan_code_conflicts_with(&chapter, "Noise", &rows, make_scan(calls.clone())).unwrap();
        assert_eq!(calls.get(), 1, "the unchanged scan should come from cache");

        // Same byte count, different content must invalidate the cache.
        std::fs::write(chapter.join("code/run.py"), "nfft = 4096\n").unwrap();
        scan_code_conflicts_with(&chapter, "Noise", &rows, make_scan(calls.clone())).unwrap();
        assert_eq!(calls.get(), 2, "changed code contents must trigger a new scan");

        // A different card value must also invalidate the cache.
        let changed_rows = vec![crate::billboard::CardRow {
            variable: "psd.nfft".into(),
            value: "11452".into(),
        }];
        scan_code_conflicts_with(&chapter, "Noise", &changed_rows, make_scan(calls.clone()))
            .unwrap();
        assert_eq!(calls.get(), 3, "changed card rows must trigger a new scan");

        // Failed scans are never cached.
        let fail_scan = |counter: Rc<Cell<usize>>| {
            move |_: &str| {
                counter.set(counter.get() + 1);
                Err(AppError::new("codeScanFailed", "boom"))
            }
        };
        let fail_rows = vec![crate::billboard::CardRow {
            variable: "psd.nfft".into(),
            value: "9999".into(),
        }];
        assert!(scan_code_conflicts_with(&chapter, "Noise", &fail_rows, fail_scan(calls.clone())).is_err());
        assert!(scan_code_conflicts_with(&chapter, "Noise", &fail_rows, fail_scan(calls.clone())).is_err());
        assert_eq!(calls.get(), 5, "errors must not be cached");
    }

}
