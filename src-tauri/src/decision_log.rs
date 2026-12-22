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

use serde::{Deserialize, Serialize};

use crate::agent_bridge::ToolCall;
use crate::error::{AppError, AppResult};
use crate::fs_guard::{self, DECISIONS_FILE};
use crate::signing;

/// The statuses a decision transition may carry.
pub const STATUSES: [&str; 4] = ["SIGNED", "REJECTED", "DEFERRED", "POSTPONED"];

/// One `name = value` pair a decision chose: a quantity and its value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValuePair {
    /// Dotted parameter name, e.g. `mesh.dx`.
    pub name: String,
    /// The chosen value, as written, e.g. `1.6 mm`.
    pub value: String,
}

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
    /// The optional `### Outcome` section / latest `### Outcome` record: what
    /// the LLM wrote when it completed (or had something to record for) this
    /// decision. `None` until something is written.
    pub outcome: Option<String>,
    /// The optional `### Values` section: the quantities this decision set.
    pub values: Vec<ValuePair>,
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
            outcome: None,
            values: Vec::new(),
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
        decision.outcome = section_of(&body, "Outcome");
        decision.values = parse_values(&section_of(&body, "Values").unwrap_or_default());

        decision.raw = lines[index..cursor].join("\n").trim_end().to_string();
        decisions.push(decision);
        index = cursor;
    }

    decisions
}

/// True for the post-execute headings that end a decision block.
fn is_run_heading(line: &str) -> bool {
    [
        "### Agent ",
        "### Run ",
        "### Chat ",
        "### Job ",
        "### Completed ",
        "### Outcome ",
    ]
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

/// Trims a pair list and drops empty names or values, so a stray line cannot
/// become a parameter with no name.
fn normalise_values(values: &[ValuePair]) -> Vec<ValuePair> {
    values
        .iter()
        .map(|pair| ValuePair {
            name: pair.name.trim().to_string(),
            value: pair.value.trim().to_string(),
        })
        .filter(|pair| !pair.name.is_empty() && !pair.value.is_empty())
        .collect()
}

/// Reads `- name = value` lines. The first `=` splits, so a value may contain
/// one; a line without `=` or with an empty name is ignored.
fn parse_values(text: &str) -> Vec<ValuePair> {
    let mut values = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix('-') else {
            continue;
        };
        let Some((name, value)) = rest.split_once('=') else {
            continue;
        };
        let name = name.trim();
        let value = value.trim();
        if name.is_empty() || value.is_empty() {
            continue;
        }
        values.push(ValuePair {
            name: name.to_string(),
            value: value.to_string(),
        });
    }
    values
}

/// The canonical text of a Values section: one `- name = value` per line.
fn render_values(values: &[ValuePair]) -> String {
    values
        .iter()
        .map(|pair| format!("- {} = {}", pair.name, pair.value))
        .collect::<Vec<_>>()
        .join("\n")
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

/// Renders the optional Values section. Empty values add nothing.
fn values_section(values: &[ValuePair]) -> String {
    if values.is_empty() {
        return String::new();
    }
    format!("\n\n### Values\n\n{}", render_values(values))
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
    Ok(summarise_text(&file.text))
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
pub fn is_decided(status: &str) -> bool {
    matches!(status, "SIGNED" | "REJECTED" | "DEFERRED")
}

/// What an index agent inferred for one decision block.
///
/// The scientist never writes this: the agent reads the block's prose and
/// answers with the quantities it chose and, when the prose supports it, the
/// quantities the value depends on.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InferredBlock {
    #[serde(default)]
    pub values: Vec<ValuePair>,
    #[serde(default)]
    pub depends_on: Vec<String>,
}

/// One value a parameter has taken, with everything needed to audit it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParameterValue {
    pub value: String,
    /// The decision time, as written in the log.
    pub timestamp: Option<String>,
    /// Position of the block in the append-only log: the true sequence.
    pub order: usize,
    /// `SIGNED`, `PROPOSED`, `REJECTED`, …
    pub status: String,
    /// A value in force: the block is signed. A rejection, deferral or an
    /// unsigned proposal is history, not the value.
    pub settled: bool,
    /// True when the agent inferred the value; false when the block recorded
    /// it in a `### Values` section.
    pub inferred: bool,
    pub decision_id: String,
    pub what: Option<String>,
    pub why: Option<String>,
    pub details: Option<String>,
    /// The other parameters this same decision set, so the histories link.
    pub changed_with: Vec<String>,
    /// Parameters the agent judged this value depends on. Empty unless inferred.
    pub depends_on: Vec<String>,
}

/// Every value one parameter has taken.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParameterEntry {
    /// Dotted name, e.g. `mesh.dx`.
    pub name: String,
    /// The segment before the first dot.
    pub category: String,
    /// Newest first.
    pub values: Vec<ParameterValue>,
    /// The value in force: the latest settled entry.
    pub current: Option<ParameterValue>,
    /// Unsigned opinions newer than the current value.
    pub pending: Vec<ParameterValue>,
}

/// One block of the log, for the "as of" control.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderPoint {
    pub timestamp: Option<String>,
    pub what: Option<String>,
    pub status: String,
}

/// The parameter index of a decision table, plus the log order it indexes.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParameterIndex {
    pub parameters: Vec<ParameterEntry>,
    pub order: Vec<OrderPoint>,
}

/// Indexes every parameter of a table of decisions.
///
/// A parameter is a step function of the log: the value it holds between two
/// decisions. File position is the sequence, so equal or missing timestamps
/// never reorder the history. A value is only "in force" when its decision was
/// signed; a rejection, deferral or unsigned proposal is history, kept apart.
///
/// A block's own `### Values` section wins. Otherwise the block's entry in
/// `inferred` is used and marked as inferred, so an agent's reading is never
/// mistaken for a recorded fact.
pub fn parameter_index(
    blocks: &[Decision],
    inferred: &std::collections::BTreeMap<String, InferredBlock>,
) -> ParameterIndex {
    use std::collections::BTreeMap;

    let mut by_name: BTreeMap<String, Vec<ParameterValue>> = BTreeMap::new();

    for (order, block) in blocks.iter().enumerate() {
        let (pairs, meta): (&[ValuePair], Option<&InferredBlock>) = if !block.values.is_empty() {
            (&block.values, None)
        } else if let Some(found) = block.id.as_deref().and_then(|id| inferred.get(id)) {
            (&found.values, Some(found))
        } else {
            continue;
        };
        if pairs.is_empty() {
            continue;
        }
        let names: Vec<String> = pairs.iter().map(|pair| pair.name.clone()).collect();
        let status = block.status.clone();
        let settled = status == "SIGNED";
        let depends_on = meta.map(|found| found.depends_on.clone()).unwrap_or_default();
        for pair in pairs {
            let changed_with = names
                .iter()
                .filter(|name| **name != pair.name)
                .cloned()
                .collect();
            by_name
                .entry(pair.name.clone())
                .or_default()
                .push(ParameterValue {
                    value: pair.value.clone(),
                    timestamp: block.timestamp.clone(),
                    order,
                    status: status.clone(),
                    settled,
                    inferred: meta.is_some(),
                    decision_id: block.id.clone().unwrap_or_default(),
                    what: block.what.clone(),
                    why: block.why.clone(),
                    details: block.details.clone(),
                    changed_with,
                    depends_on: depends_on.clone(),
                });
        }
    }

    let mut parameters: Vec<ParameterEntry> = by_name
        .into_iter()
        .map(|(name, mut values)| {
            values.reverse(); // newest first
            let current = values.iter().find(|entry| entry.settled).cloned();
            let pending = match &current {
                Some(current) => values
                    .iter()
                    .filter(|entry| !entry.settled && entry.order > current.order)
                    .cloned()
                    .collect(),
                None => Vec::new(),
            };
            let category = name
                .split('.')
                .next()
                .unwrap_or(name.as_str())
                .to_string();
            ParameterEntry {
                name,
                category,
                values,
                current,
                pending,
            }
        })
        .collect();

    // Category first, then the parameter decided most recently.
    parameters.sort_by(|left, right| {
        left.category
            .cmp(&right.category)
            .then_with(|| {
                let left_order = left.values.first().map(|entry| entry.order).unwrap_or(0);
                let right_order = right.values.first().map(|entry| entry.order).unwrap_or(0);
                right_order.cmp(&left_order)
            })
            .then_with(|| left.name.cmp(&right.name))
    });

    let order = blocks
        .iter()
        .map(|block| OrderPoint {
            timestamp: block.timestamp.clone(),
            what: block.what.clone().or_else(|| block.action.clone()),
            status: block.status.clone(),
        })
        .collect();

    ParameterIndex { parameters, order }
}

/// The value a parameter held at a point in the log: the last settled entry at
/// or before `order`.
pub fn value_at(entry: &ParameterEntry, order: usize) -> Option<&ParameterValue> {
    entry
        .values
        .iter()
        .filter(|value| value.settled && value.order <= order)
        .max_by_key(|value| value.order)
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

/// Parses the log and returns one row per id (latest block), attaching the
/// latest `### Outcome ...` record for each decision. The `outcome` attribute
/// is filled by the LLM when it completes a decision or has anything to write
/// there; a `### Outcome` section inside a block also counts.
pub fn summarise_text(text: &str) -> Vec<Decision> {
    let mut rows = summarise(parse_decisions(text));
    let mut outcomes: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for entry in parse_executions(text) {
        if entry.kind != "outcome" {
            continue;
        }
        let outcome = entry.output.trim().to_string();
        if !outcome.is_empty() {
            outcomes.insert(entry.decision_id, outcome);
        }
    }
    for row in &mut rows {
        if let Some(id) = row.id.as_deref() {
            if let Some(outcome) = outcomes.get(id) {
                row.outcome = Some(outcome.clone());
            }
        }
    }
    rows
}

/// Appends an `### Outcome <time> [ok]` record tied to a decision. This is how
/// the LLM fills the decision's `outcome` attribute after completing the work
/// (the decision block itself stays immutable). Empty outcomes are ignored.
pub fn record_outcome(
    chapter: &Path,
    id: &str,
    outcome: &str,
    agent: &str,
    model: Option<&str>,
) -> AppResult<()> {
    let outcome = outcome.trim();
    if outcome.is_empty() {
        return Ok(());
    }
    let file = fs_guard::read_stage_file(chapter, "decisions")?;
    if !parse_decisions(&file.text)
        .iter()
        .any(|decision| decision.id.as_deref() == Some(id))
    {
        return Err(AppError::new(
            "unknownDecision",
            format!("no decision with id {id}"),
        ));
    }
    let at = signing::now_iso8601();
    let block = format!(
        "### Outcome {at} [ok]\n- decision: {id}\n- agent: {agent}\n- model: {}\n\n~~~text\n{outcome}\n~~~\n",
        model.unwrap_or("default")
    );
    append(chapter, &block).map(|_| ())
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
        &render_values(&decision.values),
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
    chapter: &Path,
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
    let values: Vec<ValuePair> = Vec::new();
    if action.is_empty() && what.is_empty() {
        return Err(AppError::new(
            "emptyAction",
            "a decision needs an action or a What",
        ));
    }
    crate::mandates::validate_sign_transition(chapter, &action, &parameters, &[]) ?;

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
        &render_values(&values),
        &status,
        &signed_by,
        &signed_at,
    );
    let signature = signing::sign(&payload)?;

    let heading = format!("## {} {signed_at} [{status}]", kind_heading(&kind));
    let block = format!(
        "{heading}\n- kind: {kind}\n- id: {id}\n- action: {action}\n- parameters: {parameters}\n- signature: {signature}\n- signed-by: {signed_by}\n- signed-at: {signed_at}{}{}",
        sections(&what, &why, &details),
        values_section(&values),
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
        outcome: None,
        values: Vec::new(),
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

/// Like [`propose_with`], but records the optional Details and Values too.
pub fn propose_with_details(
    chapter: &Path,
    kind: &str,
    action: &str,
    parameters: &str,
    what: &str,
    why: &str,
    details: &str,
) -> AppResult<Decision> {
    propose_full(chapter, kind, action, parameters, what, why, details, &[])
}

/// Proposes a decision that also chooses values for quantities.
pub fn propose_full(
    chapter: &Path,
    kind: &str,
    action: &str,
    parameters: &str,
    what: &str,
    why: &str,
    details: &str,
    values: &[ValuePair],
) -> AppResult<Decision> {
    let kind = normalize_kind(kind)?;
    let action = one_line(action);
    let parameters = one_line(parameters);
    let what = what.trim().to_string();
    let why = why.trim().to_string();
    let details = details.trim().to_string();
    let values = normalise_values(values);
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
        "{heading}\n- kind: {kind}\n- id: {id}\n- action: {action}\n- parameters: {parameters}{}{}",
        sections(&what, &why, &details),
        values_section(&values),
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
        outcome: None,
        values: values.clone(),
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
    let values = current.values.clone();
    let kind = current.kind.clone();
    let signed_by = signing::current_user();
    let signed_at = signing::now_iso8601();

    if status == "SIGNED" {
        crate::mandates::validate_sign_transition(chapter, &action, &parameters, &values)?;
    }

    let payload = signing::canonical_v2(
        &kind,
        id,
        &action,
        &parameters,
        &what,
        &why,
        &details,
        &render_values(&values),
        &status,
        &signed_by,
        &signed_at,
    );
    let signature = signing::sign(&payload)?;

    let heading = format!("## {} {signed_at} [{status}]", kind_heading(&kind));
    let block = format!(
        "{heading}\n- kind: {kind}\n- id: {id}\n- action: {action}\n- parameters: {parameters}\n- signature: {signature}\n- signed-by: {signed_by}\n- signed-at: {signed_at}{}{}",
        sections(&what, &why, &details),
        values_section(&values),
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
        outcome: None,
        values: values.clone(),
        signature: Some(signature),
        signed_by: Some(signed_by),
        signed_at: Some(signed_at),
        line: 0,
        raw: block,
        verified: true,
        history_count: current.history_count + 1,
    })
}

/// Records that a signed decision's work is done.
///
/// Completion is an execution fact, not a new authorisation: the decision keeps
/// its `SIGNED` status and signature, and the append-only log gains a
/// `### Completed <time> [ok]` block tied by `- decision: <id>`, read exactly
/// like `### Agent` / `### Job`. It is refused for a decision that is not
/// signed, and idempotent: a decision already completed is returned unchanged.
pub fn complete(chapter: &Path, id: &str, note: &str) -> AppResult<Decision> {
    let file = fs_guard::read_stage_file(chapter, "decisions")?;
    let blocks = parse_decisions(&file.text);
    let current = blocks
        .iter()
        .rev()
        .find(|decision| decision.id.as_deref() == Some(id))
        .ok_or_else(|| AppError::new("unknownDecision", format!("no decision with id {id}")))?;

    if current.status != "SIGNED" {
        return Err(AppError::new(
            "notSigned",
            format!(
                "decision {id} is {}; only a SIGNED decision can be completed",
                current.status
            ),
        ));
    }

    let already = parse_executions(&file.text)
        .iter()
        .any(|entry| entry.decision_id == id && entry.kind == "completed");
    if !already {
        let at = signing::now_iso8601();
        let by = signing::current_user();
        let mut block = format!("### Completed {at} [ok]\n- decision: {id}\n- by: {by}");
        let note = one_line(note);
        if !note.is_empty() {
            block.push_str(&format!("\n- note: {note}"));
        }
        append(chapter, &block)?;
    }

    let text = fs_guard::read_stage_file(chapter, "decisions")?.text;
    summarise_text(&text)
        .into_iter()
        .find(|decision| decision.id.as_deref() == Some(id))
        .ok_or_else(|| AppError::new("unknownDecision", format!("no decision with id {id}")))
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
    edit_decision_full(chapter, id, action, parameters, what, why, details, &[])
}

/// Rewrites a decision, including the values it chooses.
pub fn edit_decision_full(
    chapter: &Path,
    id: &str,
    action: &str,
    parameters: &str,
    what: &str,
    why: &str,
    details: &str,
    values: &[ValuePair],
) -> AppResult<Decision> {
    let action = one_line(action);
    if action.is_empty() {
        return Err(AppError::new("emptyAction", "a decision needs an action"));
    }
    let parameters = one_line(parameters);
    let what = what.trim().to_string();
    let why = why.trim().to_string();
    let details = details.trim().to_string();
    let values = normalise_values(values);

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

    if matching.iter().any(|block| {
        matches!(
            block.action.as_deref().map(str::trim),
            Some("sign_card") | Some("retire_card")
        )
    }) {
        return Err(AppError::new(
            "mandateDecisionLocked",
            "BillBoard sign_card and retire_card decisions are locked; propose a new one from BillBoard instead.",
        ));
    }
    crate::mandates::validate_edit(&chapter, &action, &parameters, &values)?;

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
        "{heading}\n- kind: {kind}\n- id: {id}\n- action: {action}\n- parameters: {parameters}{}{}",
        sections(&what, &why, &details),
        values_section(&values),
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
        outcome: None,
        values: values.clone(),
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
    fn values_are_parsed_rendered_and_signed() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        fs::write(chapter.join(DECISIONS_FILE), "# Workbench\n").unwrap();

        let proposal = propose_full(
            &chapter,
            "decision",
            "Set the mesh",
            "{}",
            "Set the mesh",
            "the gate needs a finer dx",
            "",
            &[
                ValuePair {
                    name: "mesh.dx".to_string(),
                    value: "1.6 mm".to_string(),
                },
                ValuePair {
                    name: "mesh.y_plus".to_string(),
                    value: "0.6".to_string(),
                },
            ],
        )
        .unwrap();
        let id = proposal.id.clone().unwrap();
        assert_eq!(proposal.values.len(), 2);
        assert!(proposal.raw.contains("### Values"));
        assert!(proposal.raw.contains("- mesh.dx = 1.6 mm"));

        let signed = transition(&chapter, &id, "SIGNED").unwrap();
        assert!(signed.verified, "a decision with values must verify");
        assert_eq!(signed.values, proposal.values);

        // Removing a signed value must break the signature.
        let path = chapter.join(DECISIONS_FILE);
        let text = fs::read_to_string(&path).unwrap();
        let stripped = text.replace("\n- mesh.y_plus = 0.6", "");
        assert_ne!(text, stripped);
        fs::write(&path, stripped).unwrap();
        assert!(!list_decisions(&chapter).unwrap()[0].verified);
    }

    #[test]
    fn the_index_answers_the_current_value_pending_opinions_and_history() {
        let log = "\
## Decision 2026-12-01T10:00:00Z [SIGNED]
- kind: decision
- id: a
- action: coarse

### Values
- mesh.dx = 3.2 mm
- mesh.y_plus = 0.9

## Decision 2026-12-02T10:00:00Z [PROPOSED]
- kind: decision
- id: b
- action: finer

### Values
- mesh.dx = 1.6 mm

## Decision 2026-12-03T10:00:00Z [SIGNED]
- kind: decision
- id: c
- action: finer still

### Values
- mesh.dx = 1.0 mm

## Decision 2026-12-04T10:00:00Z [PROPOSED]
- kind: decision
- id: d
- action: another opinion

### Values
- mesh.dx = 0.8 mm
";
        let blocks = parse_decisions(log);
        let index = parameter_index(&blocks, &std::collections::BTreeMap::new());
        assert_eq!(index.parameters.len(), 2, "one entry per parameter");
        assert_eq!(index.order.len(), 4);

        let dx = index
            .parameters
            .iter()
            .find(|entry| entry.name == "mesh.dx")
            .expect("mesh.dx is missing");
        assert_eq!(dx.category, "mesh");
        assert_eq!(dx.values.len(), 4, "every decision is in the history");
        assert_eq!(
            dx.current.as_ref().map(|value| value.value.as_str()),
            Some("1.0 mm"),
            "the current value is the latest signed one"
        );
        assert_eq!(
            dx.pending.len(),
            1,
            "only the unsigned opinion after the current value is pending"
        );
        assert_eq!(dx.pending[0].value, "0.8 mm");
        assert_eq!(
            dx.values[0].changed_with,
            Vec::<String>::new(),
            "a single-value decision links nothing"
        );
        assert_eq!(
            dx.values[1].changed_with,
            Vec::<String>::new(),
            "an unsigned opinion links nothing either"
        );
        assert_eq!(
            dx.values[3].changed_with,
            vec!["mesh.y_plus".to_string()],
            "the values one decision set together are linked"
        );

        // As of a point in the log.
        assert_eq!(
            value_at(dx, 1).map(|value| value.value.as_str()),
            Some("3.2 mm"),
            "before the finer decision the coarse value was in force"
        );
        assert_eq!(
            value_at(dx, 2).map(|value| value.value.as_str()),
            Some("1.0 mm"),
            "the second signed decision is in force from its position"
        );
        assert_eq!(
            value_at(dx, 3).map(|value| value.value.as_str()),
            Some("1.0 mm"),
            "a pending opinion does not change the value in force"
        );

        let y_plus = index
            .parameters
            .iter()
            .find(|entry| entry.name == "mesh.y_plus")
            .expect("mesh.y_plus is missing");
        assert_eq!(
            y_plus.values[0].changed_with,
            vec!["mesh.dx".to_string()],
            "the link is visible from the other side too"
        );
    }

    #[test]
    fn inferred_values_fill_a_block_and_a_rejection_is_not_the_value() {
        let log = "\
## Decision 2026-12-01T10:00:00Z [SIGNED]
- kind: decision
- id: a
- action: coarse

## Decision 2026-12-02T10:00:00Z [REJECTED]
- kind: decision
- id: b
- action: finer, rejected

## Decision 2026-12-03T10:00:00Z [SIGNED]
- kind: decision
- id: c
- action: explicit wins

### Values
- mesh.dx = 0.5 mm
";
        let blocks = parse_decisions(log);
        let mut inferred = std::collections::BTreeMap::new();
        inferred.insert(
            "a".to_string(),
            InferredBlock {
                values: vec![ValuePair {
                    name: "mesh.dx".to_string(),
                    value: "3.2 mm".to_string(),
                }],
                depends_on: vec!["mesh.n".to_string()],
            },
        );
        // The agent's answer for c must lose to the block's own Values.
        inferred.insert(
            "c".to_string(),
            InferredBlock {
                values: vec![ValuePair {
                    name: "mesh.dx".to_string(),
                    value: "9.9 mm".to_string(),
                }],
                depends_on: Vec::new(),
            },
        );
        inferred.insert(
            "b".to_string(),
            InferredBlock {
                values: vec![ValuePair {
                    name: "mesh.dx".to_string(),
                    value: "1.6 mm".to_string(),
                }],
                depends_on: Vec::new(),
            },
        );

        let index = parameter_index(&blocks, &inferred);
        let dx = index
            .parameters
            .iter()
            .find(|entry| entry.name == "mesh.dx")
            .expect("mesh.dx is missing");
        assert_eq!(
            dx.current.as_ref().map(|value| value.value.as_str()),
            Some("0.5 mm"),
            "only a signed value is in force, and the explicit one wins"
        );
        assert_eq!(dx.values.len(), 3, "the rejection is still history");

        let inferred_value = dx
            .values
            .iter()
            .find(|value| value.decision_id == "a")
            .unwrap();
        assert!(inferred_value.inferred, "an agent value must be marked inferred");
        assert_eq!(inferred_value.depends_on, vec!["mesh.n".to_string()]);

        let rejected = dx
            .values
            .iter()
            .find(|value| value.decision_id == "b")
            .unwrap();
        assert!(!rejected.settled, "a rejected value is not in force");
        assert_eq!(
            value_at(dx, 1).map(|value| value.value.as_str()),
            Some("3.2 mm"),
            "as of the rejection, the signed coarse value was still in force"
        );

        let explicit = dx
            .values
            .iter()
            .find(|value| value.decision_id == "c")
            .unwrap();
        assert!(!explicit.inferred, "a recorded value is never inferred");
        assert_eq!(explicit.value, "0.5 mm");
    }

    #[test]
    fn completion_is_an_execution_record_not_a_new_status() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        fs::write(chapter.join(DECISIONS_FILE), "# Workbench\n").unwrap();

        let proposal = propose(&chapter, "decision", "Run the gate", "{}").unwrap();
        let id = proposal.id.clone().unwrap();
        let signed = transition(&chapter, &id, "SIGNED").unwrap();
        assert!(signed.verified);

        let completed = complete(&chapter, &id, "the bot reported done").unwrap();
        assert_eq!(
            completed.status, "SIGNED",
            "completion must not change the authorisation status"
        );
        assert!(completed.verified, "the signature must still verify");

        let executions = list_executions(&chapter).unwrap();
        let done: Vec<_> = executions
            .iter()
            .filter(|entry| entry.decision_id == id && entry.kind == "completed")
            .collect();
        assert_eq!(done.len(), 1, "one completion record");
        assert_eq!(done[0].status, "ok");

        // Idempotent: a second call adds nothing.
        complete(&chapter, &id, "").unwrap();
        let executions = list_executions(&chapter).unwrap();
        assert_eq!(
            executions
                .iter()
                .filter(|entry| entry.decision_id == id && entry.kind == "completed")
                .count(),
            1,
            "completion must not be recorded twice"
        );

        // A proposal has no authorisation to complete.
        let draft = propose(&chapter, "decision", "Another", "{}").unwrap();
        let error = complete(&chapter, draft.id.as_deref().unwrap(), "").unwrap_err();
        assert_eq!(error.code, "notSigned");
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
    #[test]
    fn an_outcome_record_fills_the_decision_outcome_attribute() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        fs::write(chapter.join(DECISIONS_FILE), "# Workbench\n").unwrap();
        let decision = sign_new(&chapter, "decision", "Run the task", "{}").unwrap();
        let id = decision.id.clone().unwrap();
        assert!(decision.outcome.is_none());

        record_outcome(
            &chapter,
            &id,
            "FWH post-processing finished: 3 chunks written.\nStill open: the final plot.",
            "opencode",
            Some("demo"),
        )
        .unwrap();
        let listed = list_decisions(&chapter).unwrap();
        let row = listed
            .iter()
            .find(|item| item.id.as_deref() == Some(id.as_str()))
            .unwrap();
        assert_eq!(
            row.outcome.as_deref(),
            Some("FWH post-processing finished: 3 chunks written.\nStill open: the final plot.")
        );

        // The latest outcome record wins; an empty one is ignored.
        record_outcome(&chapter, &id, "Revised outcome.", "opencode", None).unwrap();
        record_outcome(&chapter, &id, "   ", "opencode", None).unwrap();
        let listed = list_decisions(&chapter).unwrap();
        let row = listed
            .iter()
            .find(|item| item.id.as_deref() == Some(id.as_str()))
            .unwrap();
        assert_eq!(row.outcome.as_deref(), Some("Revised outcome."));
    }

    #[test]
    fn an_outcome_section_in_a_block_is_parsed() {
        let log = "## Decision 2026-12-18T10:00:00Z [SIGNED]\n- kind: decision\n- id: x1\n- action: A\n### What\nDo it\n### Outcome\nDone: value = 42\n";
        let blocks = parse_decisions(log);
        assert_eq!(blocks[0].outcome.as_deref(), Some("Done: value = 42"));
        let listed = summarise_text(log);
        assert_eq!(listed[0].outcome.as_deref(), Some("Done: value = 42"));
    }

}
