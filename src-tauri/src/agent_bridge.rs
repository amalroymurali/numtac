//! `agent_bridge` — hand a signed decision to a local coding agent.
//!
//! Instruction Set §2/§6: agents run as restricted subprocesses, gated by a
//! signed decision, with every tool call and result appended to
//! `workbench.qmd`.
//!
//! The agent is `opencode run` in non-interactive JSON mode. It receives the six
//! chapter documents as an attachment, runs with the chapter as its working
//! directory, and its event stream is parsed into tool-call records.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent_runner::{read_capped, tool_path};
use crate::error::{AppError, AppResult};
use crate::fs_guard::{CHAPTER_FILES, WORKBENCH_FILE};
use crate::signing;
use crate::workbench_log::{self, Decision};

/// Local coding agents this bridge may start.
pub const ALLOWED_AGENTS: [&str; 2] = ["opencode", "claude"];

const DEFAULT_TIMEOUT_SECONDS: u64 = 900;
const MAX_TOOL_LINES: usize = 40;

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
    if !workbench_log::verify(decision) {
        return Err(AppError::new(
            "badSignature",
            format!("the signature on decision {id} does not verify"),
        ));
    }

    let parameters: AgentParameters =
        serde_json::from_str(decision.parameters.as_deref().unwrap_or("{}")).unwrap_or_default();

    let agent = parameters.agent.unwrap_or_else(|| "opencode".to_string());
    if !ALLOWED_AGENTS.contains(&agent.as_str()) {
        return Err(AppError::new(
            "agentNotAllowed",
            format!("{agent:?} is not one of the allowed agents ({})", ALLOWED_AGENTS.join(", ")),
        ));
    }

    let task = task_override
        .map(|task| task.trim().to_string())
        .filter(|task| !task.is_empty())
        .or(parameters.task)
        .unwrap_or_else(|| decision.action.clone().unwrap_or_default());

    if task.is_empty() {
        return Err(AppError::new(
            "emptyTask",
            "the decision has no task; add one in its parameters or in the agent box",
        ));
    }

    let chapter = chapter.canonicalize().map_err(|err| {
        AppError::new("io", format!("cannot resolve {}: {err}", chapter.display()))
    })?;

    let prompt = build_prompt(&chapter, &task)?;
    let prompt_path = std::env::temp_dir().join(format!("numtac-agent-{id}.md"));
    std::fs::write(&prompt_path, &prompt)
        .map_err(|err| AppError::new("io", format!("cannot write the prompt file: {err}")))?;

    let mut command = Command::new(&agent);
    command
        .arg("run")
        .arg("--auto")
        .arg("--archived")
        .arg("--format")
        .arg("json")
        .arg("--file")
        .arg(&prompt_path);

    if let Some(model) = &parameters.model {
        command.arg("--model").arg(model);
    }

    command
        .arg("Work through the attached NumTacStudio brief and carry out its task.")
        .current_dir(&chapter)
        .env_clear()
        .env("PATH", tool_path())
        .env("HOME", std::env::var("HOME").unwrap_or_default())
        .env("NUMTAC_CHAPTER", &chapter)
        .env("NUMTAC_WRITE_ROOTS", "code:data:plots")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    // The agent must never touch the audit log. Snapshot it before the run so a
    // rewrite cannot hide behind our own append: `workbench_log::append` would
    // happily treat the agent's bytes as the new prefix.
    let log_path = chapter.join(WORKBENCH_FILE);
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

    let timeout = Duration::from_secs(parameters.timeout_seconds.unwrap_or(DEFAULT_TIMEOUT_SECONDS));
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
                WORKBENCH_FILE
            ),
        ));
    }

    let parsed = parse_events(&stdout);
    let exit_code = status.and_then(|status| status.code());
    let duration_ms = started.elapsed().as_millis() as u64;

    let label = match (timed_out, exit_code) {
        (true, _) => "timeout".to_string(),
        (false, Some(0)) => "ok".to_string(),
        (false, Some(code)) => format!("exit {code}"),
        (false, None) => "killed".to_string(),
    };

    append_log(
        &chapter,
        &id,
        &agent,
        parameters.model.as_deref(),
        &task,
        &label,
        exit_code,
        duration_ms,
        &parsed,
    )?;

    Ok(AgentRun {
        decision_id: id,
        agent,
        model: parameters.model,
        task,
        exit_code,
        timed_out,
        duration_ms,
        tool_calls: parsed.tool_calls,
        output: parsed.text,
        stderr,
        cost: parsed.cost,
        truncated: out_truncated || err_truncated,
    })
}

/// The brief handed to the agent: the task, the six documents, the rules.
fn build_prompt(chapter: &Path, task: &str) -> AppResult<String> {
    let mut prompt = String::new();
    prompt.push_str("# NumTacStudio chapter brief\n\n## Task\n\n");
    prompt.push_str(task.trim());
    prompt.push_str("\n\n## Chapter documents\n\n");

    for file in CHAPTER_FILES {
        let path = chapter.join(file);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|_| "(unreadable)".to_string());
        prompt.push_str(&format!("### {file}\n\n~~~markdown\n{}\n~~~\n\n", text.trim_end()));
    }

    prompt.push_str(
        "## Rules\n\n\
         - The working directory is this chapter. Work only inside `code/`, `data/` and `plots/`.\n\
         - Never edit `workbench.qmd`: it is an append-only audit log and the application is its only writer.\n\
         - Do not modify anything outside the chapter directory.\n\
         - When you are finished, reply with a short summary of what you changed and why.\n",
    );

    Ok(prompt)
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

#[allow(clippy::too_many_arguments)]
fn append_log(
    chapter: &Path,
    decision_id: &str,
    agent: &str,
    model: Option<&str>,
    task: &str,
    label: &str,
    exit_code: Option<i32>,
    duration_ms: u64,
    parsed: &Parsed,
) -> AppResult<()> {
    let mut block = format!(
        "### Agent {} [{label}]\n- decision: {decision_id}\n- agent: {agent}\n- model: {}\n- task: {}\n- exit-code: {}\n- duration-ms: {duration_ms}\n- tool-calls: {}\n",
        signing::now_iso8601(),
        model.unwrap_or("default"),
        one_line(task, 200),
        exit_code
            .map(|code| code.to_string())
            .unwrap_or_else(|| "none".to_string()),
        parsed.tool_calls.len(),
    );

    if let Some(cost) = parsed.cost {
        block.push_str(&format!("- cost: {cost:.4}\n"));
    }

    if !parsed.tool_calls.is_empty() {
        block.push_str("\n#### Tool calls\n\n");
        for call in parsed.tool_calls.iter().take(MAX_TOOL_LINES) {
            block.push_str(&format!(
                "- `{}` [{}] {} → {}\n",
                call.tool, call.status, call.input, call.output
            ));
        }
        if parsed.tool_calls.len() > MAX_TOOL_LINES {
            block.push_str(&format!(
                "- … {} more\n",
                parsed.tool_calls.len() - MAX_TOOL_LINES
            ));
        }
    }

    if !parsed.text.trim().is_empty() {
        block.push_str("\n#### Output\n\n~~~text\n");
        block.push_str(parsed.text.trim_end());
        block.push_str("\n~~~\n");
    }

    workbench_log::append(chapter, &block).map(|_| ())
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
            assert!(prompt.contains(file), "missing {file}");
            assert!(prompt.contains(&format!("content of {file}")));
        }
        assert!(prompt.contains("Never edit `workbench.qmd`"));
    }
}
