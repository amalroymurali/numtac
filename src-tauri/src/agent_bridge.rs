//! `agent_bridge` — hand a signed decision to a local coding agent.
//!
//! Instruction Set §2/§6: agents run as restricted subprocesses, gated by a
//! signed decision, with every tool call and result appended to
//! `decisions.qmd`.
//!
//! The agent is `opencode run` in non-interactive JSON mode. It receives the chapter's
//! chapter documents as an attachment, runs with the chapter as its working
//! directory, and its event stream is parsed into tool-call records.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent_runner::{read_capped, tool_path};
use crate::error::{AppError, AppResult};
use crate::fs_guard::{CHAPTER_FILES, DECISIONS_FILE};
use crate::signing;
use crate::decision_log::{self, Decision};

/// Local coding agents this bridge may start.
pub const ALLOWED_AGENTS: [&str; 2] = ["opencode", "claude"];

const DEFAULT_TIMEOUT_SECONDS: u64 = 900;
/// Insertion only drafts text, so it is bounded much tighter.
const INSERT_TIMEOUT_SECONDS: u64 = 300;
const MAX_TOOL_LINES: usize = 40;
const MAX_INSERT_LOG_CHARS: usize = 8000;
/// A cursor insertion is a paragraph or two, not a chapter.
const MAX_INSERT_CHARS: usize = 20_000;
/// A decisions/surprises entry is a line, not a paragraph.
const MAX_ENTRY_CHARS: usize = 240;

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
    let (id, parameters) = authorise(decision)?;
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

    Ok(AgentRun {
        decision_id: id,
        agent,
        model: parameters.model,
        task,
        exit_code: spawned.exit_code,
        timed_out: spawned.timed_out,
        duration_ms: spawned.duration_ms,
        tool_calls: spawned.parsed.tool_calls,
        output: spawned.parsed.text,
        stderr: spawned.stderr,
        cost: spawned.parsed.cost,
        truncated: spawned.truncated,
    })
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
    let (id, parameters) = authorise(decision)?;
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
    )?;

    let insertion = clean_insertion(&spawned.parsed.text);
    if insertion.chars().count() > MAX_INSERT_CHARS {
        return Err(AppError::new(
            "insertionTooLarge",
            format!(
                "the agent drafted {} characters; the limit for a cursor insertion is {MAX_INSERT_CHARS}",
                insertion.chars().count()
            ),
        ));
    }
    if insertion.is_empty() {
        return Err(AppError::new(
            "emptyInsertion",
            format!(
                "the agent returned no text to insert (exit {:?}); nothing was added",
                spawned.exit_code
            ),
        ));
    }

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
    let (id, parameters) = authorise(decision)?;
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

fn authorise(decision: &Decision) -> AppResult<(String, AgentParameters)> {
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

fn outcome_label(spawned: &Spawned) -> String {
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
    duration_ms: u64,
    stderr: String,
    truncated: bool,
}

/// Runs one agent process, snapshots the log around it, and parses the events.
#[allow(clippy::too_many_arguments)]
fn execute(
    chapter: &Path,
    agent: &str,
    model: Option<&str>,
    prompt: &str,
    prompt_name: &str,
    auto_tools: bool,
    timeout_seconds: u64,
) -> AppResult<Spawned> {
    let prompt_path = std::env::temp_dir().join(prompt_name);
    std::fs::write(&prompt_path, prompt)
        .map_err(|err| AppError::new("io", format!("cannot write the prompt file: {err}")))?;

    let mut command = Command::new(agent);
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

    command
        .arg(if auto_tools {
            "Work through the attached NumTacStudio brief and carry out its task."
        } else {
            "Answer the attached NumTacStudio insertion request with the Markdown to insert."
        })
        .current_dir(chapter)
        .env_clear()
        .env("PATH", tool_path())
        .env("HOME", std::env::var("HOME").unwrap_or_default())
        .env("NUMTAC_CHAPTER", chapter)
        .env("NUMTAC_WRITE_ROOTS", "code:data:plots")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    // The agent must never touch the audit log. Snapshot it before the run so a
    // rewrite cannot hide behind our own append: `decision_log::append` would
    // happily treat the agent's bytes as the new prefix.
    let log_path = chapter.join(DECISIONS_FILE);
    let log_before = std::fs::read(&log_path).map_err(|err| {
        AppError::new("io", format!("cannot read {}: {err}", log_path.display()))
    })?;

    let started = Instant::now();
    let mut child = command.spawn().map_err(|err| {
        AppError::new(
            "spawn",
            format!("cannot start {agent}: {err} (is it on PATH?)"),
        )
    })?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let out_handle = std::thread::spawn(move || read_capped(stdout_pipe));
    let err_handle = std::thread::spawn(move || read_capped(stderr_pipe));

    let timeout = Duration::from_secs(timeout_seconds);
    let mut timed_out = false;

    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if started.elapsed() > timeout {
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

    let (stdout, out_truncated) = out_handle.join().unwrap_or_default();
    let (stderr, err_truncated) = err_handle.join().unwrap_or_default();
    let _ = std::fs::remove_file(&prompt_path);

    let log_after = std::fs::read(&log_path).unwrap_or_default();
    if log_after != log_before {
        return Err(AppError::new(
            "logTampered",
            format!(
                "the agent modified {} during the run; refusing to append. Restore the log from version control before running again.",
                DECISIONS_FILE
            ),
        ));
    }

    Ok(Spawned {
        parsed: parse_events(&stdout),
        exit_code: status.and_then(|status| status.code()),
        timed_out,
        duration_ms: started.elapsed().as_millis() as u64,
        stderr,
        truncated: out_truncated || err_truncated,
    })
}

/// The brief handed to the agent: the task, the prose documents, the rules.
fn build_prompt(chapter: &Path, task: &str) -> AppResult<String> {
    let mut prompt = String::new();
    prompt.push_str("# NumTacStudio chapter brief\n\n## Task\n\n");
    prompt.push_str(task.trim());
    prompt.push_str("\n\n## Chapter documents\n\n");

    for file in CHAPTER_FILES {
        if file == "dashboard.html" {
            continue;
        }
        let path = chapter.join(file);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|_| "(unreadable)".to_string());
        prompt.push_str(&format!("### {file}\n\n~~~markdown\n{}\n~~~\n\n", text.trim_end()));
    }

    append_plot_inventory(&mut prompt, chapter);

    prompt.push_str(
        "## Rules\n\n\
         - The working directory is this chapter. You may write inside `code/`, `data/`, `plots/` and to the chapter's `dashboard.html`.\n\
         - To insert a figure, use `![caption](plots/<file>){#fig-<id>}` with a file from the plot list.\n\
         - Never edit `decisions.qmd` or the other stage `.qmd` files: the scientist owns them and `decisions.qmd` is append-only.\n\
         - Do not modify anything outside the chapter directory.\n\
         - When you are finished, reply with a short summary of what you changed and why.\n",
    );

    Ok(prompt)
}

/// The brief for an insertion: the target document with a marker at the cursor.
fn build_insert_prompt(
    chapter: &Path,
    stage: &str,
    instruction: &str,
    document: &str,
) -> AppResult<String> {
    let mut prompt = String::new();
    prompt.push_str("# NumTacStudio insertion request\n\n## Stage\n\n");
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

    Ok(prompt)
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
    prompt.push_str("# NumTacStudio entry draft\n\n## Kind\n\n");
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

/// Removes a fence that wraps the whole answer and any echoed marker.
fn clean_insertion(text: &str) -> String {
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

struct Parsed {
    text: String,
    tool_calls: Vec<ToolCall>,
    cost: Option<f64>,
}

#[derive(Deserialize)]
struct Event {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    part: Option<Part>,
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
fn parse_events(stdout: &str) -> Parsed {
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    let mut cost: Option<f64> = None;

    for line in stdout.lines() {
        let line = line.trim();
        if !line.starts_with('{') {
            continue;
        }
        let Ok(event) = serde_json::from_str::<Event>(line) else {
            continue;
        };

        match event.kind.as_str() {
            "text" => {
                if let Some(chunk) = event.part.and_then(|part| part.text) {
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(&chunk);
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
                    tool_calls.push(ToolCall {
                        tool: part.tool.unwrap_or_else(|| "tool".to_string()),
                        status: state.status.unwrap_or_else(|| "unknown".to_string()),
                        input: summarise_input(state.input.as_ref()),
                        output: summarise_output(state.output, state.error),
                    });
                }
            }
            "step_finish" => {
                if let Some(value) = event.part.and_then(|part| part.cost) {
                    cost = Some(cost.unwrap_or(0.0) + value);
                }
            }
            _ => {}
        }
    }

    Parsed {
        text,
        tool_calls,
        cost,
    }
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

    decision_log::append(chapter, &block).map(|_| ())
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
    if insertion.chars().count() > MAX_INSERT_LOG_CHARS {
        block.push_str(&insertion.chars().take(MAX_INSERT_LOG_CHARS).collect::<String>());
        block.push_str("\n… truncated in the log\n");
    } else {
        block.push_str(insertion);
    }
    block.push_str("\n~~~\n");

    decision_log::append(chapter, &block).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_text_tool_calls_and_cost() {
        let stdout = concat!(
            r#"{"type":"step_start","part":{"type":"step-start"}}"#,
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
        assert!(prompt.contains("Never edit `decisions.qmd`"));
        assert!(prompt.contains("`dashboard.html`"));
    }
}
