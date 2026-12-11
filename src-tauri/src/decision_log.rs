//! `decision_log` — the append-only decisions and surprises log.
//!
//! `decisions.qmd` is an immutable audit log. Past entries may never be
//! rewritten or reordered; the only legal writes are an atomic append at the
//! end of the file, and the removal of an unsigned `PROPOSED` block that has no
//! signed transition and no execution record (`delete_unsigned`). This module
//! is the only writer.
//!
//! Two block kinds share the file:
//!
//! ```markdown
//! ## Decision 2026-12-04T10:00:00Z [SIGNED]
//! ## Surprise 2026-12-04T10:00:00Z [SIGNED]
//! ```
//!
//! Surprises are observations worth remembering; decisions are choices. A new
//! entry starts as an unsigned `PROPOSED` block; `transition` appends a signed
//! status block, and only signed blocks can reach an agent.

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use serde::Serialize;

use crate::agent_bridge::ToolCall;
use crate::error::{AppError, AppResult};
use crate::fs_guard::{self, DECISIONS_FILE};
use crate::signing;

/// The statuses a decision transition may carry.
pub const STATUSES: [&str; 4] = ["SIGNED", "REJECTED", "DEFERRED", "POSTPONED"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    /// `decision` or `surprise`.
    pub kind: String,
    pub id: Option<String>,
    /// The full heading line, e.g. `## Decision 2026-12-03T10:15:00Z [SIGNED]`.
    pub heading: String,
    pub timestamp: Option<String>,
    /// Status from the heading brackets; `UNMARKED` when absent.
    pub status: String,
    pub action: Option<String>,
    pub parameters: Option<String>,
    /// The `### What` section: the one line the panel lists.
    pub what: Option<String>,
    /// The `### Why` section: the reasoning behind the decision.
    pub why: Option<String>,
    /// The optional `### Details` section: numbers, paths, exact settings.
    pub details: Option<String>,
    pub signature: Option<String>,
    pub signed_by: Option<String>,
    pub signed_at: Option<String>,
    /// 1-based line of the heading, for jump-to-source in later phases.
    pub line: usize,
    pub raw: String,
    /// True when the block carries a signature that matches its own fields.
    pub verified: bool,
    /// How many blocks exist for this id (transitions are appended, not rewritten).
    pub history_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppendResult {
    pub bytes_appended: usize,
    pub total_bytes: u64,
    pub fingerprint: String,
    pub modified_at_ms: u64,
}

/// One post-execute record attached to a decision by `- decision: <id>`.
///
/// The heading kind is lower-case (`agent`, `run`, `chat`, `job`, …); the
/// status is the label in the heading brackets (`ok`, `timeout`, `exit 1`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionEntry {
    pub kind: String,
    pub timestamp: String,
    pub status: String,
    pub decision_id: String,
    /// 1-based line of the heading, for jump-to-source later.
    pub line: usize,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub task: Option<String>,
    pub command: Option<String>,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
    pub cost: Option<f64>,
    pub tool_calls: Vec<ToolCall>,
    pub output: String,
    pub stderr: String,
    /// `### Job` records: where the job runs and its Slurm id.
    pub host: Option<String>,
    pub remote_dir: Option<String>,
    pub script: Option<String>,
    pub job_id: Option<String>,
}

/// One append made by this process, keyed by the whole-log fingerprints before
/// and after it. The live Execute guard uses the chain to distinguish a
/// legitimate app append from a raw write by the agent.
#[derive(Clone)]
struct AppendRecord {
    chapter: PathBuf,
    before: String,
    after: String,
}

const APPEND_REGISTRY_CAP: usize = 8192;

fn append_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn append_registry() -> &'static Mutex<VecDeque<AppendRecord>> {
    static REGISTRY: OnceLock<Mutex<VecDeque<AppendRecord>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn record_append(chapter: &Path, before: &str, after: &str) {
    let Ok(mut registry) = append_registry().lock() else {
        return;
    };
    registry.push_back(AppendRecord {
        chapter: chapter.to_path_buf(),
        before: before.to_string(),
        after: after.to_string(),
    });
    while registry.len() > APPEND_REGISTRY_CAP {
        registry.pop_front();
    }
}

/// Reads the log under the same lock as [`append`], so a snapshot never sees a
/// half-written append.
pub fn read_log(chapter: &Path) -> AppResult<Vec<u8>> {
    let _guard = append_lock()
        .lock()
        .map_err(|_| AppError::new("io", "the decision log lock is poisoned"))?;
    let path = chapter.join(DECISIONS_FILE);
    fs::read(&path)
        .map_err(|err| AppError::new("io", format!("cannot read {}: {err}", path.display())))
}

/// True when `after` is reachable from `before` through appends this process
/// made. A raw write by the agent or an external editor is not in the
/// registry, so it still fails the Execute tamper check.
pub fn is_appended_chain(chapter: &Path, before: &str, after: &str) -> bool {
    if before == after {
        return true;
    }
    let chapter = chapter
        .canonicalize()
        .unwrap_or_else(|_| chapter.to_path_buf());
    let Ok(registry) = append_registry().lock() else {
        return false;
    };
    let mut current = before.to_string();
    let mut steps = 0;
    while current != after {
        let Some(record) = registry
            .iter()
            .rev()
            .find(|record| record.chapter == chapter && record.before == current)
        else {
            return false;
        };
        if record.after == current {
            return false;
        }
        current = record.after.clone();
        steps += 1;
        if steps > registry.len() {
            return false;
        }
    }
    true
}

/// Parses every `## Decision …` and `## Surprise …` block in the log.
///
/// Tolerant by design: unknown keys are ignored, missing keys stay `None`, and a
/// malformed block never hides the blocks around it.
pub fn parse_decisions(text: &str) -> Vec<Decision> {
    let lines: Vec<&str> = text.lines().collect();
    let mut decisions = Vec::new();
    let mut index = 0;

    while index < lines.len() {
        let (heading_kind, rest) = if let Some(rest) = lines[index].strip_prefix("## Decision ") {
            ("decision", rest)
        } else if let Some(rest) = lines[index].strip_prefix("## Surprise ") {
            ("surprise", rest)
        } else {
            index += 1;
            continue;
        };

        let (timestamp, status) = split_status(rest);
        let mut decision = Decision {
            kind: heading_kind.to_string(),
            id: None,
            heading: lines[index].trim().to_string(),
            timestamp,
            status,
            action: None,
            parameters: None,
            what: None,
            why: None,
            details: None,
            signature: None,
            signed_by: None,
            signed_at: None,
            line: index + 1,
            raw: String::new(),
            verified: false,
            history_count: 1,
        };

        let mut cursor = index + 1;
        while cursor < lines.len() {
            let Some(body) = lines[cursor].strip_prefix("- ") else {
                break;
            };
            if let Some((key, value)) = body.split_once(':') {
                let value = value.trim().to_string();
                match key.trim() {
                    "kind" => {
                        let kind = value.to_ascii_lowercase();
                        if kind == "decision" || kind == "surprise" {
                            decision.kind = kind;
                        }
                    }
                    "id" => decision.id = Some(value),
                    "action" => decision.action = Some(value),
                    "parameters" => decision.parameters = Some(value),
                    "signature" => decision.signature = Some(value),
                    "signed-by" => decision.signed_by = Some(value),
                    "signed-at" => decision.signed_at = Some(value),
                    _ => {}
                }
            }
            cursor += 1;
        }

        // The body runs to the next block: another `## Decision`/`## Surprise`
        // heading, a post-execute heading (`### Agent`, `### Run`, …), or EOF.
        let body_start = cursor;
        while cursor < lines.len() {
            let line = lines[cursor];
            if line.starts_with("## ") || is_run_heading(line) {
                break;
            }
            cursor += 1;
        }
        let body = lines[body_start..cursor].join("\n");
        decision.what = section_of(&body, "What");
        decision.why = section_of(&body, "Why");
        decision.details = section_of(&body, "Details");

        decision.raw = lines[index..cursor].join("\n").trim_end().to_string();
        decisions.push(decision);
        index = cursor;
    }

    decisions
}

/// True for the post-execute headings that end a decision block.
fn is_run_heading(line: &str) -> bool {
    ["### Agent ", "### Run ", "### Chat ", "### Job "]
        .iter()
        .any(|prefix| line.starts_with(prefix))
}

/// Reads one `### <name>` section of a block body.
fn section_of(body: &str, name: &str) -> Option<String> {
    let heading = format!("### {name}");
    let mut lines = body.lines();
    let mut inside = false;
    let mut out: Vec<&str> = Vec::new();
    for line in lines.by_ref() {
        if inside {
            if line.starts_with("### ") || line.starts_with("## ") {
                break;
            }
            out.push(line);
        } else if line.trim() == heading {
            inside = true;
        }
    }
    if !inside {
        return None;
    }
    let text = out.join("\n").trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Renders the What/Why/Details sections for a block. Details is optional and
/// omitted when empty, so a block written before it existed reads the same.
fn sections(what: &str, why: &str, details: &str) -> String {
    let mut out = String::new();
    let what = what.trim();
    let why = why.trim();
    let details = details.trim();
    if !what.is_empty() {
        out.push_str(&format!("\n\n### What\n\n{what}"));
    }
    if !why.is_empty() {
        out.push_str(&format!("\n\n### Why\n\n{why}"));
    }
    if !details.is_empty() {
        out.push_str(&format!("\n\n### Details\n\n{details}"));
    }
    out
}

fn split_status(rest: &str) -> (Option<String>, String) {
    let trimmed = rest.trim();
    if trimmed.ends_with(']') {
        if let Some(open) = trimmed.rfind('[') {
            let status = trimmed[open + 1..trimmed.len() - 1].trim().to_string();
            let timestamp = trimmed[..open].trim().to_string();
            return (
                if timestamp.is_empty() {
                    None
                } else {
                    Some(timestamp)
                },
                if status.is_empty() {
                    "UNMARKED".to_string()
                } else {
                    status
                },
            );
        }
    }
    (
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        },
        "UNMARKED".to_string(),
    )
}

/// Reads the decisions and surprises of a chapter, one row per id.
///
/// Transitions are appended, never rewritten, so a decision can have several
/// blocks; the last one wins and `history_count` records how many exist.
pub fn list_decisions(chapter: &Path) -> AppResult<Vec<Decision>> {
    let file = fs_guard::read_stage_file(chapter, "decisions")?;
    Ok(summarise(parse_decisions(&file.text)))
}

/// Every block of the log, in file order, with no collapsing.
///
/// The graph needs the transitions; `list_decisions` keeps only the latest
/// block per id.
pub fn list_blocks(chapter: &Path) -> AppResult<Vec<Decision>> {
    let file = fs_guard::read_stage_file(chapter, "decisions")?;
    Ok(parse_decisions(&file.text))
}

/// The statuses that are an answer, and therefore carry a decision time.
///
/// A proposal, a postponement and an unmarked block are not answers: their
/// block timestamp records when the line was written, not when the scientist
/// decided. Only Sign, Reject and Defer stamp a decision time.
fn is_decided(status: &str) -> bool {
    matches!(status, "SIGNED" | "REJECTED" | "DEFERRED")
}

/// Collapses the parsed blocks to the latest per id and verifies each one.
///
/// The result is chronological by **decision time**, because that is the order
/// the panel shows, and a decision time exists only once the decision is made.
/// Undecided entries — proposals and postponements — have none: they wait at
/// the end of the list until they are signed, rejected or deferred, and only
/// then take their place by the time of that decision. Without this, a
/// postponed entry stayed buried where it was proposed and vanished from view.
pub fn summarise(all: Vec<Decision>) -> Vec<Decision> {
    use std::collections::HashMap;

    let key = signing::load_key();
    let mut order: Vec<String> = Vec::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut latest: HashMap<String, Decision> = HashMap::new();

    for decision in all {
        let id = decision
            .id
            .clone()
            .unwrap_or_else(|| format!("line-{}", decision.line));
        if !latest.contains_key(&id) {
            order.push(id.clone());
        }
        *counts.entry(id.clone()).or_insert(0) += 1;
        latest.insert(id, decision);
    }

    let mut rows: Vec<(usize, Decision)> = order
        .into_iter()
        .enumerate()
        .filter_map(|(index, id)| {
            let mut decision = latest.remove(&id)?;
            decision.history_count = *counts.get(&id).unwrap_or(&1);
            decision.verified = key
                .as_deref()
                .map(|key| verify_with_key(key, &decision))
                .unwrap_or(false);
            if !is_decided(&decision.status) {
                // No answer yet, so no decision time yet.
                decision.timestamp = None;
            }
            Some((index, decision))
        })
        .collect();

    // Undecided entries last; everything else by decision time. The original
    // file order breaks ties, so equal timestamps never shuffle.
    rows.sort_by(|(left_index, left), (right_index, right)| {
        let undecided = (!is_decided(&left.status)).cmp(&(!is_decided(&right.status)));
        undecided
            .then_with(|| {
                left.timestamp
                    .as_deref()
                    .unwrap_or("")
                    .cmp(right.timestamp.as_deref().unwrap_or(""))
            })
            .then_with(|| left_index.cmp(right_index))
    });

    rows.into_iter().map(|(_, decision)| decision).collect()
}

/// Reads every post-execute record out of `decisions.qmd`.
pub fn list_executions(chapter: &Path) -> AppResult<Vec<ExecutionEntry>> {
    let file = fs_guard::read_stage_file(chapter, "decisions")?;
    Ok(parse_executions(&file.text))
}

/// Parses every `### …` block that carries a `- decision: <id>` line.
///
/// This covers agent runs (`### Agent`), shell runs (`### Run`), chat turns
/// (`### Chat`), job submissions (`### Job`) and any future block that follows
/// the same shape.
pub fn parse_executions(text: &str) -> Vec<ExecutionEntry> {
    let lines: Vec<&str> = text.lines().collect();
    let mut entries = Vec::new();
    let mut index = 0;

    while index < lines.len() {
        let Some(rest) = lines[index].strip_prefix("### ") else {
            index += 1;
            continue;
        };

        let (kind, timestamp, status) = split_execution_heading(rest);
        if kind.is_empty() {
            index += 1;
            continue;
        }

        let mut entry = ExecutionEntry {
            kind,
            timestamp,
            status,
            decision_id: String::new(),
            line: index + 1,
            agent: None,
            model: None,
            task: None,
            command: None,
            exit_code: None,
            duration_ms: None,
            cost: None,
            tool_calls: Vec::new(),
            output: String::new(),
            stderr: String::new(),
            host: None,
            remote_dir: None,
            script: None,
            job_id: None,
        };

        index += 1;
        while index < lines.len() {
            let line = lines[index].trim_end();
            let Some(body) = line.strip_prefix("- ") else {
                break;
            };
            if let Some((key, value)) = body.split_once(':') {
                let value = value.trim().to_string();
                match key.trim() {
                    "decision" => entry.decision_id = value,
                    "agent" => entry.agent = Some(value),
                    "model" => entry.model = Some(value),
                    "task" => entry.task = Some(value),
                    "user" if entry.task.is_none() => entry.task = Some(value),
                    "command" => entry.command = Some(value),
                    "host" => entry.host = Some(value),
                    "remote-dir" => entry.remote_dir = Some(value),
                    "script" => entry.script = Some(value),
                    "job-id" => entry.job_id = Some(value),
                    "exit-code" => {
                        entry.exit_code = value.parse::<i32>().ok();
                    }
                    "duration-ms" => {
                        entry.duration_ms = value.parse::<u64>().ok();
                    }
                    "cost" => {
                        entry.cost = value.parse::<f64>().ok();
                    }
                    _ => {}
                }
            }
            index += 1;
        }

        while index < lines.len()
            && !lines[index].starts_with("### ")
            && !lines[index].starts_with("## ")
        {
            let line = lines[index].trim_end();

            if let Some(section) = line.strip_prefix("#### ") {
                let section = section.trim().to_string();
                index += 1;

                if section.eq_ignore_ascii_case("Tool calls") {
                    while index < lines.len()
                        && !lines[index].starts_with("#### ")
                        && !lines[index].starts_with("### ")
                        && !lines[index].starts_with("## ")
                    {
                        if let Some(call) = parse_execution_tool(lines[index]) {
                            entry.tool_calls.push(call);
                        }
                        index += 1;
                    }
                } else {
                    while index < lines.len()
                        && !lines[index].trim_start().starts_with("~~~")
                        && !lines[index].starts_with("#### ")
                        && !lines[index].starts_with("### ")
                        && !lines[index].starts_with("## ")
                    {
                        index += 1;
                    }
                    if index < lines.len() && lines[index].trim_start().starts_with("~~~") {
                        let body = read_fence(&lines, &mut index);
                        assign_execution_body(&mut entry, &section, body);
                    }
                }
            } else if line.trim_start().starts_with("~~~") {
                let body = read_fence(&lines, &mut index);
                assign_execution_body(&mut entry, "", body);
            } else {
                index += 1;
            }
        }

        if !entry.decision_id.is_empty() {
            entries.push(entry);
        }
    }

    entries
}

fn split_execution_heading(rest: &str) -> (String, String, String) {
    let trimmed = rest.trim_end();
    let (without_status, status) = if trimmed.ends_with(']') {
        match trimmed.rfind('[') {
            Some(open) => (
                trimmed[..open].trim_end(),
                trimmed[open + 1..trimmed.len() - 1].trim().to_string(),
            ),
            None => (trimmed, "unknown".to_string()),
        }
    } else {
        (trimmed, "unknown".to_string())
    };

    let mut parts = without_status.split_whitespace();
    let kind = parts.next().unwrap_or("").to_ascii_lowercase();
    let timestamp = parts.next().unwrap_or("").to_string();
    (kind, timestamp, status)
}

fn read_fence(lines: &[&str], index: &mut usize) -> String {
    // The caller points at the opening `~~~`; skip it and collect to the close.
    *index += 1;
    let mut body = Vec::new();
    while *index < lines.len() {
        if lines[*index].trim() == "~~~" {
            *index += 1;
            break;
        }
        body.push(lines[*index]);
        *index += 1;
    }
    body.join("\n")
}

fn assign_execution_body(entry: &mut ExecutionEntry, section: &str, body: String) {
    let section = section.trim().to_ascii_lowercase();
    if section == "output" || section == "reply" || section == "inserted at the cursor" {
        entry.output = body;
    } else if entry.output.is_empty() {
        entry.output = body;
    } else if entry.stderr.is_empty() {
        entry.stderr = body;
    }
}

fn parse_execution_tool(line: &str) -> Option<ToolCall> {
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

/// True when the block's signature matches the fields it claims to cover.
pub fn verify(decision: &Decision) -> bool {
    signing::load_key()
        .map(|key| verify_with_key(&key, decision))
        .unwrap_or(false)
}

fn verify_with_key(key: &[u8], decision: &Decision) -> bool {
    let (Some(id), Some(signature), Some(signed_by), Some(signed_at)) = (
        &decision.id,
        &decision.signature,
        &decision.signed_by,
        &decision.signed_at,
    ) else {
        return false;
    };

    let action = decision.action.as_deref().unwrap_or("");
    let parameters = decision.parameters.as_deref().unwrap_or("");

    // Current blocks sign the What and Why sections too.
    let current = signing::canonical_v2(
        &decision.kind,
        id,
        action,
        parameters,
        decision.what.as_deref().unwrap_or(""),
        decision.why.as_deref().unwrap_or(""),
        decision.details.as_deref().unwrap_or(""),
        &decision.status,
        signed_by,
        signed_at,
    );
    if signing::verify_with(key, &current, signature) {
        return true;
    }

    let payload = signing::canonical_with_kind(
        &decision.kind,
        id,
        action,
        parameters,
        &decision.status,
        signed_by,
        signed_at,
    );
    if signing::verify_with(key, &payload, signature) {
        return true;
    }

    // Blocks written before `decisions.qmd` did not sign the kind.
    let legacy = signing::canonical(id, action, parameters, &decision.status, signed_by, signed_at);
    signing::verify_with(key, &legacy, signature)
}

/// Records a brand-new decision and signs it in one step.
///
/// This is what the agent composer uses: the scientist writes a task, presses
/// one button, and the block that authorises the run is signed and appended
/// before anything is spawned. The block is the approval.
pub fn sign_new(
    chapter: &Path,
    kind: &str,
    action: &str,
    parameters: &str,
) -> AppResult<Decision> {
    let decision = sign_unlogged(chapter, kind, action, parameters)?;
    append(chapter, &decision.raw)?;
    Ok(decision)
}

/// Signs a decision that authorises one agent run but is **not** appended to
/// `decisions.qmd`. Renders use this: they need a verified authorisation to
/// reach the agent, but pressing Render is not a decision the scientist made,
/// so it must not appear in the Decisions panel.
pub fn sign_unlogged(
    chapter: &Path,
    kind: &str,
    action: &str,
    parameters: &str,
) -> AppResult<Decision> {
    sign_unlogged_with(chapter, kind, action, parameters, "", "")
}

/// Like [`sign_unlogged`], but records the What and Why sections too.
pub fn sign_unlogged_with(
    _chapter: &Path,
    kind: &str,
    action: &str,
    parameters: &str,
    what: &str,
    why: &str,
) -> AppResult<Decision> {
    let kind = normalize_kind(kind)?;
    let action = one_line(action);
    let parameters = one_line(parameters);
    let what = what.trim().to_string();
    let why = why.trim().to_string();
    let details = String::new();
    if action.is_empty() && what.is_empty() {
        return Err(AppError::new(
            "emptyAction",
            "a decision needs an action or a What",
        ));
    }

    let id = signing::new_id();
    let status = "SIGNED".to_string();
    let signed_by = signing::current_user();
    let signed_at = signing::now_iso8601();

    let payload = signing::canonical_v2(
        &kind,
        &id,
        &action,
        &parameters,
        &what,
        &why,
        &details,
        &status,
        &signed_by,
        &signed_at,
    );
    let signature = signing::sign(&payload)?;

    let heading = format!("## {} {signed_at} [{status}]", kind_heading(&kind));
    let block = format!(
        "{heading}\n- kind: {kind}\n- id: {id}\n- action: {action}\n- parameters: {parameters}\n- signature: {signature}\n- signed-by: {signed_by}\n- signed-at: {signed_at}{}",
        sections(&what, &why, &details)
    );

    Ok(Decision {
        kind,
        id: Some(id),
        heading,
        timestamp: Some(signed_at.clone()),
        status,
        action: Some(action),
        parameters: Some(parameters),
        what: (!what.is_empty()).then_some(what),
        why: (!why.is_empty()).then_some(why),
        details: None,
        signature: Some(signature),
        signed_by: Some(signed_by),
        signed_at: Some(signed_at),
        line: 0,
        raw: block,
        verified: true,
        history_count: 1,
    })
}

/// Appends an unsigned proposal for a scientist to sign or reject.
///
/// The block carries an id and the action, but no signature: `transition` is
/// the only path that turns it into a signed decision. This is the normal
/// Decisions-panel flow — enter or draft, add the proposal, then sign it.
pub fn propose(
    chapter: &Path,
    kind: &str,
    action: &str,
    parameters: &str,
) -> AppResult<Decision> {
    propose_with(chapter, kind, action, parameters, "", "")
}

/// Like [`propose`], but records the What and Why sections too.
pub fn propose_with(
    chapter: &Path,
    kind: &str,
    action: &str,
    parameters: &str,
    what: &str,
    why: &str,
) -> AppResult<Decision> {
    propose_with_details(chapter, kind, action, parameters, what, why, "")
}

/// Like [`propose_with`], but records the optional Details section too.
pub fn propose_with_details(
    chapter: &Path,
    kind: &str,
    action: &str,
    parameters: &str,
    what: &str,
    why: &str,
    details: &str,
) -> AppResult<Decision> {
    let kind = normalize_kind(kind)?;
    let action = one_line(action);
    let parameters = one_line(parameters);
    let what = what.trim().to_string();
    let why = why.trim().to_string();
    let details = details.trim().to_string();
    if action.is_empty() && what.is_empty() {
        return Err(AppError::new(
            "emptyAction",
            "a decision needs an action or a What",
        ));
    }

    let id = signing::new_id();
    let timestamp = signing::now_iso8601();
    let status = "PROPOSED".to_string();
    let heading = format!("## {} {timestamp} [{status}]", kind_heading(&kind));
    let block = format!(
        "{heading}\n- kind: {kind}\n- id: {id}\n- action: {action}\n- parameters: {parameters}{}",
        sections(&what, &why, &details)
    );

    append(chapter, &block)?;

    Ok(Decision {
        kind,
        id: Some(id),
        heading,
        timestamp: Some(timestamp),
        status,
        action: Some(action),
        parameters: Some(parameters),
        what: (!what.is_empty()).then_some(what),
        why: (!why.is_empty()).then_some(why),
        details: (!details.is_empty()).then_some(details),
        signature: None,
        signed_by: None,
        signed_at: None,
        line: 0,
        raw: block,
        verified: false,
        history_count: 1,
    })
}

/// Appends a status transition for an existing decision.
///
/// The block is signed with HMAC-SHA256 over its own fields, and the previous
/// blocks stay untouched — the audit trail keeps every transition.
pub fn transition(chapter: &Path, id: &str, status: &str) -> AppResult<Decision> {
    let status = status.trim().to_ascii_uppercase();
    if !STATUSES.contains(&status.as_str()) {
        return Err(AppError::new(
            "unknownStatus",
            format!("unknown decision status: {status}"),
        ));
    }

    let file = fs_guard::read_stage_file(chapter, "decisions")?;
    let blocks = parse_decisions(&file.text);
    let current = blocks
        .iter()
        .rev()
        .find(|decision| decision.id.as_deref() == Some(id))
        .ok_or_else(|| {
            AppError::new("unknownDecision", format!("no decision with id {id}"))
        })?;

    let action = one_line(current.action.as_deref().unwrap_or(""));
    let parameters = one_line(current.parameters.as_deref().unwrap_or("{}"));
    let what = current.what.clone().unwrap_or_default();
    let why = current.why.clone().unwrap_or_default();
    let details = current.details.clone().unwrap_or_default();
    let kind = current.kind.clone();
    let signed_by = signing::current_user();
    let signed_at = signing::now_iso8601();

    let payload = signing::canonical_v2(
        &kind,
        id,
        &action,
        &parameters,
        &what,
        &why,
        &details,
        &status,
        &signed_by,
        &signed_at,
    );
    let signature = signing::sign(&payload)?;

    let heading = format!("## {} {signed_at} [{status}]", kind_heading(&kind));
    let block = format!(
        "{heading}\n- kind: {kind}\n- id: {id}\n- action: {action}\n- parameters: {parameters}\n- signature: {signature}\n- signed-by: {signed_by}\n- signed-at: {signed_at}{}",
        sections(&what, &why, &details)
    );

    append(chapter, &block)?;

    Ok(Decision {
        kind,
        id: Some(id.to_string()),
        heading,
        timestamp: Some(signed_at.clone()),
        status,
        action: Some(action),
        parameters: Some(parameters),
        what: (!what.is_empty()).then_some(what),
        why: (!why.is_empty()).then_some(why),
        details: (!details.is_empty()).then_some(details),
        signature: Some(signature),
        signed_by: Some(signed_by),
        signed_at: Some(signed_at),
        line: 0,
        raw: block,
        verified: true,
        history_count: current.history_count + 1,
    })
}

/// Deletes an unsigned proposal.
///
/// This is the one exception to the append-only rule, and it is deliberately
/// narrow: every block for `id` must be an unsigned `PROPOSED` (or unmarked)
/// block, and no post-execute record may reference it. A signed transition or
/// an execution record makes the entry part of the audit trail, so the call is
/// refused. The rest of the file is preserved byte for byte.
pub fn delete_unsigned(chapter: &Path, id: &str) -> AppResult<Decision> {
    if !chapter.is_dir() {
        return Err(AppError::new(
            "notADirectory",
            format!("chapter is not a folder: {}", chapter.display()),
        ));
    }

    let _guard = append_lock()
        .lock()
        .map_err(|_| AppError::new("io", "the decision log lock is poisoned"))?;

    let chapter = chapter.canonicalize().map_err(|err| {
        AppError::new("io", format!("cannot resolve {}: {err}", chapter.display()))
    })?;

    if let Err(violations) = fs_guard::validate_chapter_schema(&chapter) {
        return Err(AppError::new(
            "invalidChapter",
            format!(
                "refusing to write into a chapter that violates the closed schema ({} violation(s))",
                violations.len()
            ),
        ));
    }

    let path = chapter.join(DECISIONS_FILE);
    let before = fs::read(&path)
        .map_err(|err| AppError::new("notFound", format!("cannot read {}: {err}", path.display())))?;
    let text = std::str::from_utf8(&before)
        .map_err(|_| AppError::new("notUtf8", format!("{} is not valid UTF-8", path.display())))?;

    let blocks = parse_decisions(text);
    let matching: Vec<&Decision> = blocks
        .iter()
        .filter(|decision| decision.id.as_deref() == Some(id))
        .collect();
    if matching.is_empty() {
        return Err(AppError::new(
            "unknownDecision",
            format!("no decision with id {id}"),
        ));
    }

    for block in &matching {
        // A status transition always carries a signature; a proposal never
        // does. Stray `signed-by`/`signed-at` fields on a PROPOSED block are
        // legacy placeholders and do not make it signed.
        let signed = block.signature.is_some() || STATUSES.contains(&block.status.as_str());
        if signed {
            return Err(AppError::new(
                "signedDecision",
                format!("{id} has a signed transition; a signed entry cannot be deleted"),
            ));
        }
        if block.status != "PROPOSED" && block.status != "UNMARKED" {
            return Err(AppError::new(
                "signedDecision",
                format!("{id} is {}, not an unsigned proposal", block.status),
            ));
        }
    }

    if parse_executions(text)
        .iter()
        .any(|entry| entry.decision_id == id)
    {
        return Err(AppError::new(
            "executedDecision",
            format!("{id} has an execution record; an executed entry cannot be deleted"),
        ));
    }

    let after = remove_blocks(text, &matching);

    // The file may have changed while the proposal was being reviewed. Never
    // rewrite a log that is no longer the one the caller saw.
    let current = fs::read(&path)
        .map_err(|err| AppError::new("io", format!("cannot re-read {}: {err}", path.display())))?;
    if current != before {
        return Err(AppError::new(
            "logChanged",
            "the log changed while the proposal was being deleted; reload and try again",
        ));
    }

    write_atomic(&path, after.as_bytes())?;

    Ok(matching
        .last()
        .map(|decision| (**decision).clone())
        .expect("matching is not empty"))
}

/// Replaces a decision's text: its blocks are deleted and one fresh, unsigned
/// `PROPOSED` block with the same id is appended, in a single atomic write.
///
/// Execution is the only lock. A signed decision can still be edited, and the
/// edit drops the signature — the log never keeps a signature over text it no
/// longer covers — so the decision must be signed again.
pub fn edit_decision(
    chapter: &Path,
    id: &str,
    action: &str,
    parameters: &str,
    what: &str,
    why: &str,
) -> AppResult<Decision> {
    edit_decision_with_details(chapter, id, action, parameters, what, why, "")
}

/// Like [`edit_decision`], but rewrites the optional Details section too.
pub fn edit_decision_with_details(
    chapter: &Path,
    id: &str,
    action: &str,
    parameters: &str,
    what: &str,
    why: &str,
    details: &str,
) -> AppResult<Decision> {
    let action = one_line(action);
    if action.is_empty() {
        return Err(AppError::new("emptyAction", "a decision needs an action"));
    }
    let parameters = one_line(parameters);
    let what = what.trim().to_string();
    let why = why.trim().to_string();
    let details = details.trim().to_string();

    if !chapter.is_dir() {
        return Err(AppError::new(
            "notADirectory",
            format!("chapter is not a folder: {}", chapter.display()),
        ));
    }

    let _guard = append_lock()
        .lock()
        .map_err(|_| AppError::new("io", "the decision log lock is poisoned"))?;

    let chapter = chapter.canonicalize().map_err(|err| {
        AppError::new("io", format!("cannot resolve {}: {err}", chapter.display()))
    })?;

    if let Err(violations) = fs_guard::validate_chapter_schema(&chapter) {
        return Err(AppError::new(
            "invalidChapter",
            format!(
                "refusing to write into a chapter that violates the closed schema ({} violation(s))",
                violations.len()
            ),
        ));
    }

    let path = chapter.join(DECISIONS_FILE);
    let before = fs::read(&path)
        .map_err(|err| AppError::new("notFound", format!("cannot read {}: {err}", path.display())))?;
    let log = std::str::from_utf8(&before)
        .map_err(|_| AppError::new("notUtf8", format!("{} is not valid UTF-8", path.display())))?;

    let blocks = parse_decisions(log);
    let matching: Vec<&Decision> = blocks
        .iter()
        .filter(|decision| decision.id.as_deref() == Some(id))
        .collect();
    if matching.is_empty() {
        return Err(AppError::new(
            "unknownDecision",
            format!("no decision with id {id}"),
        ));
    }

    if parse_executions(log)
        .iter()
        .any(|entry| entry.decision_id == id)
    {
        return Err(AppError::new(
            "executedDecision",
            format!("{id} has an execution record; an executed decision cannot be edited"),
        ));
    }

    // Execution is the only lock: a rejected, postponed or deferred decision is
    // still a draft the scientist may change their mind about.
    let kind = matching
        .last()
        .map(|block| block.kind.clone())
        .unwrap_or_else(|| "decision".to_string());
    let timestamp = signing::now_iso8601();
    let status = "PROPOSED".to_string();
    let heading = format!("## {} {timestamp} [{status}]", kind_heading(&kind));
    let block = format!(
        "{heading}\n- kind: {kind}\n- id: {id}\n- action: {action}\n- parameters: {parameters}{}",
        sections(&what, &why, &details)
    );

    let mut after = remove_blocks(log, &matching);
    let separator = if after.is_empty() {
        ""
    } else if after.ends_with("\n\n") {
        ""
    } else if after.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    after.push_str(separator);
    after.push_str(&block);
    after.push('\n');

    // The log may have moved while the edit was being typed.
    let current = fs::read(&path)
        .map_err(|err| AppError::new("io", format!("cannot re-read {}: {err}", path.display())))?;
    if current != before {
        return Err(AppError::new(
            "logChanged",
            "the log changed while the decision was being edited; reload and try again",
        ));
    }

    write_atomic(&path, after.as_bytes())?;

    Ok(Decision {
        kind,
        id: Some(id.to_string()),
        heading,
        timestamp: Some(timestamp),
        status,
        action: Some(action),
        parameters: Some(parameters),
        what: (!what.is_empty()).then_some(what),
        why: (!why.is_empty()).then_some(why),
        details: (!details.is_empty()).then_some(details),
        signature: None,
        signed_by: None,
        signed_at: None,
        line: 0,
        raw: block,
        verified: false,
        history_count: 1,
    })
}

/// Removes the parsed blocks from the log text, keeping every other byte.
fn remove_blocks(text: &str, blocks: &[&Decision]) -> String {
    let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut ranges: Vec<(usize, usize)> = blocks
        .iter()
        .map(|block| {
            let start = block.line.saturating_sub(1);
            (start, start + block.raw.lines().count())
        })
        .collect();
    ranges.sort_by_key(|(start, _)| *start);

    // Merge adjacent or overlapping ranges before draining, so a multi-block
    // id is removed in one pass.
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in ranges {
        if let Some(last) = merged.last_mut() {
            if start <= last.1 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        merged.push((start, end));
    }

    for (start, mut end) in merged.into_iter().rev() {
        // Drop the blank line that separated the block from the next one.
        if end < lines.len() && lines[end].trim().is_empty() {
            end += 1;
        }
        if start < end {
            lines.drain(start..end);
        }
    }

    lines.concat()
}

/// Writes through a scratch file in `code/` and renames it over the log, so a
/// partial rewrite is never observable and the chapter root stays closed.
fn write_atomic(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let root = path.parent().ok_or_else(|| {
        AppError::new("io", format!("{} has no parent directory", path.display()))
    })?;
    let stamp = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let tmp = root.join("code").join(format!(
        ".decisions.qmd.tmp-{}-{stamp}",
        std::process::id()
    ));

    let result = (|| -> AppResult<()> {
        let mut handle = fs::File::create(&tmp).map_err(|err| {
            AppError::new("io", format!("cannot create {}: {err}", tmp.display()))
        })?;
        handle.write_all(bytes).map_err(|err| {
            AppError::new("io", format!("cannot write {}: {err}", tmp.display()))
        })?;
        handle.sync_all().map_err(|err| {
            AppError::new("io", format!("cannot flush {}: {err}", tmp.display()))
        })?;
        drop(handle);
        fs::rename(&tmp, path).map_err(|err| {
            AppError::new("io", format!("cannot replace {}: {err}", path.display()))
        })?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn normalize_kind(kind: &str) -> AppResult<String> {
    let kind = kind.trim().to_ascii_lowercase();
    if kind == "decision" || kind == "surprise" {
        Ok(kind)
    } else {
        Err(AppError::new(
            "unknownKind",
            format!("a block is a decision or a surprise, not {kind:?}"),
        ))
    }
}

fn kind_heading(kind: &str) -> &'static str {
    if kind == "surprise" {
        "Surprise"
    } else {
        "Decision"
    }
}

/// Decision fields live on a single `- key: value` line.
fn one_line(value: &str) -> String {
    value.replace(['\n', '\r'], " ").trim().to_string()
}

/// Appends one entry at the very end of `decisions.qmd`.
///
/// The file is opened in append mode, so the kernel cannot place the write
/// anywhere but the end. After the write, the whole file is read back and the
/// original prefix is compared byte for byte with what was there before: if a
/// single earlier byte moved, the append is reported as a failure.
pub fn append(chapter: &Path, markdown: &str) -> AppResult<AppendResult> {
    let body = markdown.trim();
    if body.is_empty() {
        return Err(AppError::new("emptyEntry", "nothing to append"));
    }

    let _guard = append_lock()
        .lock()
        .map_err(|_| AppError::new("io", "the decision log lock is poisoned"))?;

    if !chapter.is_dir() {
        return Err(AppError::new(
            "notADirectory",
            format!("chapter is not a folder: {}", chapter.display()),
        ));
    }

    let chapter = chapter.canonicalize().map_err(|err| {
        AppError::new("io", format!("cannot resolve {}: {err}", chapter.display()))
    })?;

    if let Err(violations) = fs_guard::validate_chapter_schema(&chapter) {
        return Err(AppError::new(
            "invalidChapter",
            format!(
                "refusing to write into a chapter that violates the closed schema ({} violation(s))",
                violations.len()
            ),
        ));
    }

    let path = chapter.join(DECISIONS_FILE);
    let before = fs::read(&path)
        .map_err(|err| AppError::new("notFound", format!("cannot read {}: {err}", path.display())))?;
    let before_text = std::str::from_utf8(&before).map_err(|_| {
        AppError::new("notUtf8", format!("{} is not valid UTF-8", path.display()))
    })?;

    let separator = if before_text.is_empty() {
        ""
    } else if before_text.ends_with("\n\n") {
        ""
    } else if before_text.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let payload = format!("{separator}{body}\n");

    let mut handle = OpenOptions::new().append(true).open(&path).map_err(|err| {
        AppError::new("io", format!("cannot open {} for append: {err}", path.display()))
    })?;
    handle.write_all(payload.as_bytes()).map_err(|err| {
        AppError::new("io", format!("cannot append to {}: {err}", path.display()))
    })?;
    handle.sync_all().map_err(|err| {
        AppError::new("io", format!("cannot flush {}: {err}", path.display()))
    })?;
    drop(handle);

    let after = fs::read(&path)
        .map_err(|err| AppError::new("io", format!("cannot read back {}: {err}", path.display())))?;

    if after.len() != before.len() + payload.len() || !after.starts_with(&before) {
        return Err(AppError::new(
            "appendOnly",
            "the append changed bytes before the previous end of file; the log is not append-only",
        ));
    }

    let before_fp = fs_guard::fingerprint(&before);
    let after_fp = fs_guard::fingerprint(&after);
    record_append(&chapter, &before_fp, &after_fp);

    Ok(AppendResult {
        bytes_appended: payload.len(),
        total_bytes: after.len() as u64,
        fingerprint: after_fp,
        modified_at_ms: fs::metadata(&path)
            .ok()
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|elapsed| elapsed.as_millis() as u64)
            .unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: &str = "## Decision 2026-12-03T10:15:00Z [SIGNED]\n\
- id: 4f6c1a2b\n\
- action: Run the convergence sweep\n\
- parameters: {\"meshes\": [1, 2, 3]}\n\
- signature: 9f2a7c\n\
- signed-by: roymurali\n\
- signed-at: 2026-12-03T10:16:12Z";

    fn chapter(root: &Path) -> std::path::PathBuf {
        let chapter = root.join("chapter-01");
        fs::create_dir_all(chapter.join("code")).unwrap();
        fs::create_dir_all(chapter.join("data")).unwrap();
        fs::create_dir_all(chapter.join("plots")).unwrap();
        for file in fs_guard::CHAPTER_FILES {
            fs::write(chapter.join(file), "# placeholder\n").unwrap();
        }
        chapter
    }

    fn with_test_key() {
        use std::sync::Once;
        static INIT: Once = Once::new();
        INIT.call_once(|| {
            let dir = std::env::temp_dir().join("numtac-test-signing");
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("key");
            if !path.exists() {
                std::fs::write(&path, b"numtac-test-key-0123456789abcdef").unwrap();
            }
            std::env::set_var("NUMTAC_SIGNING_KEY", &path);
        });
    }

    #[test]
    fn signs_a_new_decision_that_verifies() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        fs::write(chapter.join(DECISIONS_FILE), "# Workbench\n").unwrap();

        let decision = sign_new(
            &chapter,
            "decision",
            "Read results.qmd and summarise it",
            "{\"agent\":\"opencode\",\"task\":\"Read results.qmd\"}",
        )
        .unwrap();

        assert_eq!(decision.kind, "decision");
        assert_eq!(decision.status, "SIGNED");
        assert!(decision.verified);
        assert!(decision.id.as_deref().unwrap().len() >= 8);

        let listed = list_decisions(&chapter).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, decision.id);
        assert!(listed[0].verified);
        assert_eq!(listed[0].status, "SIGNED");
    }

    #[test]
    fn an_unlogged_signature_does_not_touch_the_decisions_log() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        fs::write(chapter.join(DECISIONS_FILE), "# Workbench\n").unwrap();

        let decision =
            sign_unlogged(&chapter, "decision", "Render the full Present deck", "{}").unwrap();

        assert_eq!(decision.status, "SIGNED");
        assert!(verify(&decision));
        assert_eq!(
            fs::read_to_string(chapter.join(DECISIONS_FILE)).unwrap(),
            "# Workbench\n",
            "an unlogged render must not appear in decisions.qmd"
        );
        assert!(list_decisions(&chapter).unwrap().is_empty());
    }

    #[test]
    fn refuses_a_new_decision_without_an_action() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        assert_eq!(
            sign_new(&chapter, "decision", "  ", "{}").unwrap_err().code,
            "emptyAction"
        );
        assert_eq!(
            sign_new(&chapter, "rumour", "x", "{}").unwrap_err().code,
            "unknownKind"
        );
    }

    #[test]
    fn proposes_an_unsigned_block_then_signs_it() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        fs::write(chapter.join(DECISIONS_FILE), "# Workbench\n").unwrap();

        let proposed = propose(&chapter, "decision", "Rerun the mesh at Re_tau = 395", "{}")
            .unwrap();
        assert_eq!(proposed.status, "PROPOSED");
        assert!(!proposed.verified);
        assert!(proposed.signature.is_none());

        let id = proposed.id.clone().unwrap();
        let listed = list_decisions(&chapter).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].status, "PROPOSED");
        assert!(!listed[0].verified);

        let signed = transition(&chapter, &id, "SIGNED").unwrap();
        assert_eq!(signed.status, "SIGNED");
        assert!(signed.verified);

        let listed = list_decisions(&chapter).unwrap();
        assert_eq!(listed[0].status, "SIGNED");
        assert!(listed[0].verified);
        assert_eq!(listed[0].history_count, 2);
        assert_eq!(
            listed[0].action.as_deref(),
            Some("Rerun the mesh at Re_tau = 395")
        );
    }

    #[test]
    fn details_are_signed_and_survive_a_transition() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        fs::write(chapter.join(DECISIONS_FILE), "# Workbench\n").unwrap();

        let proposal = propose_with_details(
            &chapter,
            "decision",
            "Rerun the sweep",
            "{}",
            "Rerun the sweep",
            "the mesh changed",
            "dx = 2 mm, y+ = 0.6, 4 nodes x 192 ranks",
        )
        .unwrap();
        let id = proposal.id.clone().unwrap();
        assert_eq!(
            proposal.details.as_deref(),
            Some("dx = 2 mm, y+ = 0.6, 4 nodes x 192 ranks")
        );

        let signed = transition(&chapter, &id, "SIGNED").unwrap();
        assert!(signed.verified, "a decision with Details must verify");
        assert_eq!(
            signed.details.as_deref(),
            Some("dx = 2 mm, y+ = 0.6, 4 nodes x 192 ranks"),
            "the transition must carry the Details section"
        );

        let listed = list_decisions(&chapter).unwrap();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].verified);
        assert!(listed[0].details.is_some());
    }

    #[test]
    fn removing_a_signed_details_section_breaks_the_signature() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        fs::write(chapter.join(DECISIONS_FILE), "# Workbench\n").unwrap();

        let proposal = propose_with_details(
            &chapter,
            "decision",
            "Rerun the sweep",
            "{}",
            "Rerun the sweep",
            "",
            "exact settings that were approved",
        )
        .unwrap();
        let id = proposal.id.clone().unwrap();
        transition(&chapter, &id, "SIGNED").unwrap();
        assert!(list_decisions(&chapter).unwrap()[0].verified);

        let path = chapter.join(DECISIONS_FILE);
        let text = fs::read_to_string(&path).unwrap();
        let stripped = text.replace("\n\n### Details\n\nexact settings that were approved", "");
        assert_ne!(text, stripped, "the Details section was not found to strip");
        fs::write(&path, stripped).unwrap();

        let listed = list_decisions(&chapter).unwrap();
        assert!(
            !listed[0].verified,
            "a signature that covered Details must fail once they are removed"
        );
    }

    #[test]
    fn deletes_only_an_unsigned_proposal() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        fs::write(chapter.join(DECISIONS_FILE), "# Workbench\n").unwrap();

        let first = propose(&chapter, "decision", "First proposal", "{}").unwrap();
        let second = propose(&chapter, "surprise", "Second proposal", "{}").unwrap();
        let signed = propose(&chapter, "decision", "Signed proposal", "{}").unwrap();
        transition(&chapter, signed.id.as_deref().unwrap(), "SIGNED").unwrap();

        let before = fs::read_to_string(chapter.join(DECISIONS_FILE)).unwrap();
        let removed = delete_unsigned(&chapter, first.id.as_deref().unwrap()).unwrap();
        assert_eq!(removed.id, first.id);

        let after = fs::read_to_string(chapter.join(DECISIONS_FILE)).unwrap();
        assert!(!after.contains("First proposal"));
        assert!(after.contains("Second proposal"));
        assert!(after.contains("Signed proposal"));
        assert!(after.starts_with("# Workbench\n"));
        let expected = before.replacen(&format!("{}\n\n", first.raw), "", 1);
        assert_eq!(after, expected, "the rest of the log changed");

        assert_eq!(
            delete_unsigned(&chapter, second.id.as_deref().unwrap())
                .unwrap()
                .id,
            second.id
        );
        let error = delete_unsigned(&chapter, signed.id.as_deref().unwrap()).unwrap_err();
        assert_eq!(error.code, "signedDecision");
        assert_eq!(
            delete_unsigned(&chapter, "no-such-id").unwrap_err().code,
            "unknownDecision"
        );
    }

    #[test]
    fn propose_with_records_the_what_and_why_sections() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());

        propose_with(
            &chapter,
            "decision",
            "Insert both end caps",
            "{}",
            "Both caps recorded in one run",
            "Only the curved surfaces were recorded before.",
        )
        .unwrap();

        let listed = list_decisions(&chapter).unwrap();
        let row = listed.first().unwrap();
        assert_eq!(row.what.as_deref(), Some("Both caps recorded in one run"));
        assert_eq!(
            row.why.as_deref(),
            Some("Only the curved surfaces were recorded before.")
        );
        let log = fs::read_to_string(chapter.join(DECISIONS_FILE)).unwrap();
        assert!(log.contains("### What"));
        assert!(log.contains("### Why"));
    }

    #[test]
    fn a_signed_decision_verifies_with_its_what_and_why() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());

        let decision = sign_unlogged_with(
            &chapter,
            "decision",
            "Insert both end caps",
            "{}",
            "Both caps recorded in one run",
            "Only the curved surfaces were recorded before.",
        )
        .unwrap();

        assert!(decision.verified, "a v2 signature did not verify");
        assert!(verify(&decision));
    }

    #[test]
    fn a_transition_keeps_the_what_and_why() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let proposal = propose_with(
            &chapter,
            "decision",
            "Insert both end caps",
            "{}",
            "Both caps recorded in one run",
            "Only the curved surfaces were recorded before.",
        )
        .unwrap();

        transition(&chapter, &proposal.id.clone().unwrap(), "SIGNED").unwrap();

        let row = list_decisions(&chapter).unwrap().into_iter().next().unwrap();
        assert_eq!(row.status, "SIGNED");
        assert!(row.verified, "the transition signature did not verify");
        assert_eq!(row.what.as_deref(), Some("Both caps recorded in one run"));
        assert_eq!(
            row.why.as_deref(),
            Some("Only the curved surfaces were recorded before.")
        );
    }

    #[test]
    fn editing_replaces_the_what_and_why() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let proposal = propose_with(&chapter, "decision", "Old", "{}", "Old what", "Old why")
            .unwrap();

        edit_decision(
            &chapter,
            &proposal.id.clone().unwrap(),
            "New action",
            "{}",
            "New what",
            "New why",
        )
        .unwrap();

        let row = list_decisions(&chapter).unwrap().into_iter().next().unwrap();
        assert_eq!(row.what.as_deref(), Some("New what"));
        assert_eq!(row.why.as_deref(), Some("New why"));
        assert_eq!(row.action.as_deref(), Some("New action"));
    }

    #[test]
    fn editing_an_unsigned_proposal_replaces_its_text() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let proposal = propose(&chapter, "decision", "Run the coarse sweep", "{}").unwrap();
        let id = proposal.id.clone().unwrap();

        let edited = edit_decision(&chapter, &id, "Run the fine sweep", "{\"dx\": 2}", "", "").unwrap();

        assert_eq!(edited.action.as_deref(), Some("Run the fine sweep"));
        assert_eq!(edited.status, "PROPOSED");
        let log = fs::read_to_string(chapter.join(DECISIONS_FILE)).unwrap();
        assert!(!log.contains("Run the coarse sweep"), "the old text survived");
        assert_eq!(log.matches(&format!("- id: {id}")).count(), 1, "the id appears twice");
    }

    #[test]
    fn editing_a_signed_decision_clears_its_signature() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let proposal = propose(&chapter, "decision", "Run the sweep", "{}").unwrap();
        let id = proposal.id.clone().unwrap();
        transition(&chapter, &id, "SIGNED").unwrap();

        let edited = edit_decision(&chapter, &id, "Run the sweep twice", "{}", "", "").unwrap();

        assert_eq!(edited.status, "PROPOSED");
        assert!(edited.signature.is_none(), "the signature survived the edit");
        let log = fs::read_to_string(chapter.join(DECISIONS_FILE)).unwrap();
        assert!(!log.contains("- signature:"), "a signature is still in the log");
        assert!(!log.contains("[SIGNED]"), "the signed transition survived");
    }

    #[test]
    fn editing_an_executed_decision_is_refused() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let proposal = propose(&chapter, "decision", "Run the sweep", "{}").unwrap();
        let id = proposal.id.clone().unwrap();
        append(
            &chapter,
            &format!("### Agent 2026-12-08T10:00:00Z [ok]\n- decision: {id}\n- agent: opencode\n"),
        )
        .unwrap();

        let error = edit_decision(&chapter, &id, "Something else", "{}", "", "").unwrap_err();
        assert_eq!(error.code, "executedDecision");
    }

    #[test]
    fn editing_a_decision_that_was_rejected_then_signed_again_is_allowed() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let proposal = propose(&chapter, "decision", "Run the sweep", "{}").unwrap();
        let id = proposal.id.clone().unwrap();
        transition(&chapter, &id, "REJECTED").unwrap();
        transition(&chapter, &id, "SIGNED").unwrap();

        // The history holds a rejection, but the current answer is SIGNED.
        let edited = edit_decision(&chapter, &id, "Run the sweep twice", "{}", "", "").unwrap();
        assert_eq!(edited.status, "PROPOSED");
    }

    #[test]
    fn editing_a_rejected_decision_is_allowed() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let proposal = propose(&chapter, "decision", "Run the sweep", "{}").unwrap();
        let id = proposal.id.clone().unwrap();
        transition(&chapter, &id, "REJECTED").unwrap();

        let edited = edit_decision(&chapter, &id, "Run the sweep after all", "{}", "", "").unwrap();
        assert_eq!(edited.status, "PROPOSED");
    }

    #[test]
    fn editing_a_postponed_decision_is_allowed() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let proposal = propose(&chapter, "decision", "Run the sweep", "{}").unwrap();
        let id = proposal.id.clone().unwrap();
        transition(&chapter, &id, "POSTPONED").unwrap();

        let edited = edit_decision(&chapter, &id, "Run the sweep next month", "{}", "", "").unwrap();
        assert_eq!(edited.status, "PROPOSED");
    }

    #[test]
    fn editing_keeps_every_other_block() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let first = propose(&chapter, "decision", "Run the coarse sweep", "{}").unwrap();
        let second = propose(&chapter, "decision", "Run the fine sweep", "{}").unwrap();

        edit_decision(&chapter, &first.id.clone().unwrap(), "Run the very coarse sweep", "{}", "", "")
            .unwrap();

        let log = fs::read_to_string(chapter.join(DECISIONS_FILE)).unwrap();
        assert!(log.contains("Run the fine sweep"));
        assert!(log.contains("Run the very coarse sweep"));
        assert!(log.contains(&format!("- id: {}", second.id.unwrap())));
    }

    #[test]
    fn refuses_to_delete_an_executed_proposal() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        fs::write(chapter.join(DECISIONS_FILE), "# Workbench\n").unwrap();

        let proposal = propose(&chapter, "decision", "Run the sweep", "{}").unwrap();
        let id = proposal.id.clone().unwrap();
        append(
            &chapter,
            &format!(
                "### Agent 2026-12-08T10:00:00Z [ok]\n\
                 - decision: {id}\n\
                 - agent: opencode\n\
                 - model: default\n\
                 - task: Run the sweep\n\
                 - exit-code: 0\n\
                 - duration-ms: 1\n"
            ),
        )
        .unwrap();

        let error = delete_unsigned(&chapter, &id).unwrap_err();
        assert_eq!(error.code, "executedDecision");
        assert!(
            fs::read_to_string(chapter.join(DECISIONS_FILE))
                .unwrap()
                .contains("Run the sweep"),
            "the executed proposal was removed"
        );
    }

    #[test]
    fn parses_post_execute_entries() {
        let text = "\
## Decision 2026-12-04T10:00:00Z [SIGNED]
- id: abc123
- action: Run the mesh study

### Agent 2026-12-04T10:05:00Z [ok]
- decision: abc123
- agent: opencode
- model: default
- task: Run the mesh study
- exit-code: 0
- duration-ms: 1234
- tool-calls: 1
- cost: 0.0010

#### Tool calls

- `read` [completed] results.qmd → 42 lines

#### Output

~~~text
The mesh is 188.6 M nodes.
~~~

### Run 2026-12-04T10:06:00Z [exit 1]
- decision: abc123
- command: bash code/run.sh
- exit-code: 1
- duration-ms: 42
- sandbox: none

~~~text
stdout line
~~~

~~~text
stderr line
~~~
";

        let entries = parse_executions(text);
        assert_eq!(entries.len(), 2);

        let agent = &entries[0];
        assert_eq!(agent.kind, "agent");
        assert_eq!(agent.decision_id, "abc123");
        assert_eq!(agent.status, "ok");
        assert_eq!(agent.agent.as_deref(), Some("opencode"));
        assert_eq!(agent.task.as_deref(), Some("Run the mesh study"));
        assert_eq!(agent.exit_code, Some(0));
        assert_eq!(agent.duration_ms, Some(1234));
        assert_eq!(agent.cost, Some(0.001));
        assert_eq!(agent.tool_calls.len(), 1);
        assert_eq!(agent.tool_calls[0].tool, "read");
        assert!(agent.output.contains("188.6 M nodes"));

        let run = &entries[1];
        assert_eq!(run.kind, "run");
        assert_eq!(run.status, "exit 1");
        assert_eq!(run.command.as_deref(), Some("bash code/run.sh"));
        assert_eq!(run.output, "stdout line");
        assert_eq!(run.stderr, "stderr line");
    }

    #[test]
    fn parses_a_signed_decision() {
        let decisions = parse_decisions(BLOCK);
        assert_eq!(decisions.len(), 1);
        let decision = &decisions[0];
        assert_eq!(decision.kind, "decision");
        assert_eq!(decision.status, "SIGNED");
        assert_eq!(decision.timestamp.as_deref(), Some("2026-12-03T10:15:00Z"));
        assert_eq!(decision.id.as_deref(), Some("4f6c1a2b"));
        assert_eq!(decision.action.as_deref(), Some("Run the convergence sweep"));
        assert_eq!(decision.parameters.as_deref(), Some("{\"meshes\": [1, 2, 3]}"));
        assert_eq!(decision.signature.as_deref(), Some("9f2a7c"));
        assert_eq!(decision.signed_by.as_deref(), Some("roymurali"));
        assert_eq!(decision.line, 1);
    }

    #[test]
    fn parses_several_blocks_and_tolerates_malformed_ones() {
        let text = format!(
            "# Workbench\n\n{BLOCK}\n\n## Decision 2026-12-04T09:00:00Z [REJECTED]\n- id: b\n\nSome prose.\n\n{BLOCK}\n"
        );
        let decisions = parse_decisions(&text);
        assert_eq!(decisions.len(), 3);
        assert_eq!(decisions[1].status, "REJECTED");
        assert_eq!(decisions[1].action, None);
        assert_eq!(decisions[2].line, 16);
    }

    #[test]
    fn parses_a_surprise_block() {
        let text = "## Surprise 2026-12-04T10:00:00Z [SIGNED]\n- kind: surprise\n- id: s1\n- action: The inlet profile was flipped\n";
        let decisions = parse_decisions(text);
        assert_eq!(decisions.len(), 1);
        assert_eq!(decisions[0].kind, "surprise");
        assert_eq!(decisions[0].status, "SIGNED");
        assert_eq!(decisions[0].id.as_deref(), Some("s1"));
    }

    #[test]
    fn unmarked_heading_gets_a_default_status() {
        let decisions = parse_decisions("## Decision 2026-12-05T00:00:00Z\n- id: x\n");
        assert_eq!(decisions[0].status, "UNMARKED");
    }

    #[test]
    fn appends_without_touching_the_prefix() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let original = "# Workbench\n\nfirst entry\n";
        fs::write(chapter.join(DECISIONS_FILE), original).unwrap();

        let result = append(&chapter, "## Note\nsecond entry").unwrap();
        assert!(result.bytes_appended > 0);

        let after = fs::read_to_string(chapter.join(DECISIONS_FILE)).unwrap();
        assert!(after.starts_with(original), "prefix changed: {after:?}");
        assert_eq!(after, format!("{original}\n## Note\nsecond entry\n"));
    }

    #[test]
    fn separator_depends_on_how_the_file_ends() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());

        fs::write(chapter.join(DECISIONS_FILE), "").unwrap();
        append(&chapter, "a").unwrap();
        assert_eq!(fs::read_to_string(chapter.join(DECISIONS_FILE)).unwrap(), "a\n");

        fs::write(chapter.join(DECISIONS_FILE), "x").unwrap();
        append(&chapter, "b").unwrap();
        assert_eq!(fs::read_to_string(chapter.join(DECISIONS_FILE)).unwrap(), "x\n\nb\n");

        fs::write(chapter.join(DECISIONS_FILE), "x\n").unwrap();
        append(&chapter, "c").unwrap();
        assert_eq!(fs::read_to_string(chapter.join(DECISIONS_FILE)).unwrap(), "x\n\nc\n");

        fs::write(chapter.join(DECISIONS_FILE), "x\n\n").unwrap();
        append(&chapter, "d").unwrap();
        assert_eq!(fs::read_to_string(chapter.join(DECISIONS_FILE)).unwrap(), "x\n\nd\n");
    }

    #[test]
    fn refuses_empty_entries_and_chapters_without_a_log() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        assert_eq!(append(&chapter, "   \n ").unwrap_err().code, "emptyEntry");

        // A chapter without its log is invalid, so the write is refused before
        // the file is even opened.
        fs::remove_file(chapter.join(DECISIONS_FILE)).unwrap();
        assert_eq!(append(&chapter, "note").unwrap_err().code, "invalidChapter");
    }

    #[test]
    fn appends_are_visible_to_the_parser() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        fs::write(chapter.join(DECISIONS_FILE), "# Workbench\n").unwrap();

        append(&chapter, BLOCK).unwrap();
        let decisions = list_decisions(&chapter).unwrap();
        assert_eq!(decisions.len(), 1);
        assert_eq!(decisions[0].status, "SIGNED");
    }

    #[test]
    fn list_blocks_keeps_every_block_in_file_order() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        fs::write(
            chapter.join(DECISIONS_FILE),
            "## Decision 2026-11-28T09:12:00Z [PROPOSED]\n- id: abc12345\n- action: first\n\n\
             ## Decision 2026-11-29T09:12:00Z [SIGNED]\n- id: abc12345\n- action: first\n\n\
             ## Decision 2026-11-30T09:12:00Z [EXECUTED]\n- id: abc12345\n- action: first\n",
        )
        .unwrap();

        let blocks = list_blocks(&chapter).unwrap();
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0].status, "PROPOSED");
        assert_eq!(blocks[2].status, "EXECUTED");
        assert_eq!(list_decisions(&chapter).unwrap().len(), 1);
    }

    #[test]
    fn a_postponed_decision_waits_at_the_end_with_no_time() {
        let log = "\
## Decision 2026-12-01T10:00:00Z [SIGNED]
- kind: decision
- id: a
- action: A

## Decision 2026-12-02T10:00:00Z [POSTPONED]
- kind: decision
- id: b
- action: B

## Decision 2026-12-03T10:00:00Z [SIGNED]
- kind: decision
- id: c
- action: C
";
        let listed = summarise(parse_decisions(log));
        let ids: Vec<&str> = listed
            .iter()
            .map(|item| item.id.as_deref().unwrap_or(""))
            .collect();
        assert_eq!(ids, vec!["a", "c", "b"], "a postponed entry must sort last");
        assert_eq!(listed[2].timestamp, None, "a postponed entry has no decision time");
        assert_eq!(listed[2].status, "POSTPONED");
        assert_eq!(listed[0].timestamp.as_deref(), Some("2026-12-01T10:00:00Z"));
    }

    #[test]
    fn an_unsigned_proposal_has_no_decision_time_either() {
        let log = "\
## Decision 2026-12-01T10:00:00Z [PROPOSED]
- kind: decision
- id: p
- action: P

## Decision 2026-12-02T10:00:00Z [SIGNED]
- kind: decision
- id: s
- action: S
";
        let listed = summarise(parse_decisions(log));
        let ids: Vec<&str> = listed
            .iter()
            .map(|item| item.id.as_deref().unwrap_or(""))
            .collect();
        assert_eq!(ids, vec!["s", "p"], "an undecided entry waits at the end");
        assert_eq!(listed[1].status, "PROPOSED");
        assert_eq!(listed[1].timestamp, None, "a proposal has no decision time");
        assert_eq!(listed[0].timestamp.as_deref(), Some("2026-12-02T10:00:00Z"));
    }

    #[test]
    fn signing_a_postponed_decision_puts_it_back_in_time_order() {
        let postponed = "\
## Decision 2026-12-01T10:00:00Z [SIGNED]
- kind: decision
- id: a
- action: A

## Decision 2026-12-02T10:00:00Z [POSTPONED]
- kind: decision
- id: b
- action: B

## Decision 2026-12-03T10:00:00Z [SIGNED]
- kind: decision
- id: c
- action: C
";
        let ids = |log: &str| {
            summarise(parse_decisions(log))
                .iter()
                .map(|item| item.id.clone().unwrap_or_default())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(postponed), vec!["a", "c", "b"]);

        // Signing appends a block with the time of that decision.
        let signed = format!(
            "{postponed}
## Decision 2026-12-02T12:00:00Z [SIGNED]
- kind: decision
- id: b
- action: B
"
        );
        assert_eq!(ids(&signed), vec!["a", "b", "c"]);
        let listed = summarise(parse_decisions(&signed));
        assert_eq!(listed[1].status, "SIGNED");
        assert_eq!(
            listed[1].timestamp.as_deref(),
            Some("2026-12-02T12:00:00Z"),
            "the signed decision must carry the signing time"
        );
    }
}
