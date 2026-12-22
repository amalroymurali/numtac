//! Live build-agent runs for the Decisions panel.
//!
//! The Execute button used to block on `agent_bridge::run`, so the scientist
//! only learned about a failure after the whole queue finished. This module
//! drives the same CLI run in a background thread, folds its JSON events into a
//! snapshot, and exposes it through a polling command. It also lets the
//! scientist continue the build conversation in the same OpenCode session.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;

use crate::agent_bridge::{self, StreamObserver, ToolCall};
use crate::decision_log::{self, Decision};
use crate::signing;
use crate::ssh_bridge;
use crate::error::{AppError, AppResult};

const MAX_EVENTS: usize = 800;
const MAX_REASONING_CHARS: usize = 400_000;
const MAX_TEXT_CHARS: usize = 400_000;
const MAX_STDERR_CHARS: usize = 120_000;
const MAX_DETAIL_CHARS: usize = 260;
const CANCEL_GRACE_MS: u64 = 3_000;

/// One row in the Execute console's activity stream.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentEvent {
    pub seq: u64,
    pub at_ms: u64,
    /// `status`, `phase`, `reasoning`, `text`, `tool`, `stderr` or `error`.
    pub kind: String,
    pub label: String,
    pub detail: String,
}

/// One user/assistant/system row in the console's conversation.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTurn {
    /// `user`, `assistant` or `system`.
    pub role: String,
    pub text: String,
    pub at_ms: u64,
    /// `queue`, `decision`, `result`, `chat`, `error` or `cancel`.
    pub kind: String,
    pub tool_calls: Vec<ToolCall>,
    pub duration_ms: u64,
    pub cost: Option<f64>,
}

/// One block in the single flowing stream the console shows: a thinking
/// paragraph, a piece of writing, a tool call, or a phase/status line.
///
/// Consecutive reasoning or text chunks are merged into one block, and a tool
/// call is updated in place, so the stream reads like the OpenCode web UI
/// instead of a list of deltas.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTimelineItem {
    /// `reasoning`, `text`, `tool`, `phase`, `status`, `stderr` or `error`.
    pub kind: String,
    pub at_ms: u64,
    /// The block's growing body for reasoning and text; the label for the rest.
    pub text: String,
    pub tool: Option<ToolCall>,
    /// Groups the updates of one tool call; not sent to the UI.
    #[serde(skip)]
    pub tool_id: Option<String>,
}

/// One signed decision in the Execute queue.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentQueueItem {
    pub id: String,
    pub task: String,
    /// `pending`, `running`, `done`, `failed` or `cancelled`.
    pub status: String,
    /// The decision time, for the human-readable queue line.
    pub timestamp: Option<String>,
}

/// One chapter document embedded in the build prompt.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentBriefItem {
    pub file: String,
    /// The part embedded in the prompt.
    pub bytes: u64,
    /// The whole file on disk, so the panel can show what was capped.
    pub total: u64,
}

/// A snapshot of the live build run for one chapter.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRunView {
    pub chapter_path: String,
    /// `idle`, `running`, `done`, `failed` or `cancelled`.
    pub status: String,
    pub phase: String,
    pub session_id: Option<String>,
    pub started_at_ms: u64,
    pub elapsed_ms: u64,
    /// The current decision's explicit timeout, if it set one. `None` means
    /// the run has no default time limit; Stop ends it.
    pub timeout_ms: Option<u64>,
    pub events: Vec<AgentEvent>,
    /// The flowing stream: thinking, tool calls and writing in one sequence.
    pub timeline: Vec<AgentTimelineItem>,
    pub reasoning: String,
    pub text: String,
    pub stderr: String,
    pub tool_calls: Vec<ToolCall>,
    pub turns: Vec<AgentTurn>,
    pub queue: Vec<AgentQueueItem>,
    /// The chapter documents embedded in the build prompt.
    pub brief: Vec<AgentBriefItem>,
    pub queue_total: usize,
    pub queue_done: usize,
    pub current_decision: Option<String>,
    pub current_task: Option<String>,
    pub model: Option<String>,
    pub cost: Option<f64>,
    pub error: Option<String>,
    pub warning: Option<String>,
    pub can_cancel: bool,
}

impl AgentRunView {
    fn idle(chapter_path: String) -> Self {
        Self {
            chapter_path,
            status: "idle".to_string(),
            phase: String::new(),
            session_id: None,
            started_at_ms: 0,
            elapsed_ms: 0,
            timeout_ms: None,
            events: Vec::new(),
            timeline: Vec::new(),
            reasoning: String::new(),
            text: String::new(),
            stderr: String::new(),
            tool_calls: Vec::new(),
            turns: Vec::new(),
            queue: Vec::new(),
            brief: Vec::new(),
            queue_total: 0,
            queue_done: 0,
            current_decision: None,
            current_task: None,
            model: None,
            cost: None,
            error: None,
            warning: None,
            can_cancel: false,
        }
    }
}

struct Run {
    chapter_path: String,
    status: String,
    phase: String,
    session_id: Option<String>,
    started_at_ms: u64,
    ended_at_ms: Option<u64>,
    timeout_ms: Option<u64>,
    events: Vec<AgentEvent>,
    timeline: Vec<AgentTimelineItem>,
    reasoning: String,
    text: String,
    stderr: String,
    tool_calls: Vec<ToolCall>,
    tool_ids: HashMap<String, usize>,
    turns: Vec<AgentTurn>,
    queue: Vec<AgentQueueItem>,
    brief: Vec<AgentBriefItem>,
    queue_total: usize,
    queue_done: usize,
    current_decision: Option<String>,
    current_task: Option<String>,
    model: Option<String>,
    cost: Option<f64>,
    error: Option<String>,
    warning: Option<String>,
    cancel_requested: bool,
    cancel: Arc<AtomicBool>,
    /// A Slurm job this decision submitted, detected from the agent's output.
    job: Option<(String, Option<String>)>,
    seq: u64,
}

impl Run {
    fn new(chapter_path: String) -> Self {
        Self {
            chapter_path,
            status: "idle".to_string(),
            phase: String::new(),
            session_id: None,
            started_at_ms: 0,
            ended_at_ms: None,
            timeout_ms: None,
            events: Vec::new(),
            timeline: Vec::new(),
            reasoning: String::new(),
            text: String::new(),
            stderr: String::new(),
            tool_calls: Vec::new(),
            tool_ids: HashMap::new(),
            turns: Vec::new(),
            queue: Vec::new(),
            brief: Vec::new(),
            queue_total: 0,
            queue_done: 0,
            current_decision: None,
            current_task: None,
            model: None,
            cost: None,
            error: None,
            warning: None,
            cancel_requested: false,
            cancel: Arc::new(AtomicBool::new(false)),
            job: None,
            seq: 0,
        }
    }

    /// Starts a new turn: the conversation is kept, the activity is cleared.
    fn begin(&mut self, phase: &str) {
        self.status = "running".to_string();
        self.phase = phase.to_string();
        self.started_at_ms = now_ms();
        self.ended_at_ms = None;
        self.timeout_ms = None;
        self.events.clear();
        self.timeline.clear();
        self.reasoning.clear();
        self.text.clear();
        self.stderr.clear();
        self.tool_calls.clear();
        self.tool_ids.clear();
        self.model = None;
        self.cost = None;
        self.error = None;
        self.warning = None;
        self.cancel_requested = false;
        self.cancel = Arc::new(AtomicBool::new(false));
    }

    fn elapsed_ms(&self) -> u64 {
        if self.started_at_ms == 0 {
            return 0;
        }
        self.ended_at_ms
            .unwrap_or_else(now_ms)
            .saturating_sub(self.started_at_ms)
    }

    fn view(&self) -> AgentRunView {
        AgentRunView {
            chapter_path: self.chapter_path.clone(),
            status: self.status.clone(),
            phase: self.phase.clone(),
            session_id: self.session_id.clone(),
            started_at_ms: self.started_at_ms,
            elapsed_ms: self.elapsed_ms(),
            timeout_ms: self.timeout_ms,
            events: self.events.clone(),
            timeline: self.timeline.clone(),
            reasoning: self.reasoning.clone(),
            text: self.text.clone(),
            stderr: self.stderr.clone(),
            tool_calls: self.tool_calls.clone(),
            turns: self.turns.clone(),
            queue: self.queue.clone(),
            brief: self.brief.clone(),
            queue_total: self.queue_total,
            queue_done: self.queue_done,
            current_decision: self.current_decision.clone(),
            current_task: self.current_task.clone(),
            model: self.model.clone(),
            cost: self.cost,
            error: self.error.clone(),
            warning: self.warning.clone(),
            can_cancel: self.status == "running",
        }
    }

    fn push(&mut self, kind: &str, label: impl Into<String>, detail: impl Into<String>) {
        self.seq += 1;
        let label = label.into();
        let detail = detail.into();
        self.events.push(AgentEvent {
            seq: self.seq,
            at_ms: now_ms(),
            kind: kind.to_string(),
            label: label.clone(),
            detail: detail.clone(),
        });
        if self.events.len() > MAX_EVENTS {
            self.events.remove(0);
        }
        // One-line markers (phase, status, error, stderr, stdout) also belong in
        // the flowing stream. Reasoning, text and tool calls are added by their
        // own handlers, which keep the full text.
        if !matches!(kind, "reasoning" | "text" | "tool") {
            let line = if detail.trim().is_empty() {
                label
            } else {
                format!("{label} · {detail}")
            };
            self.mark(kind, line);
        }
    }

    /// Appends to the flowing stream. Consecutive chunks of the same kind stay
    /// in one block: reasoning paragraphs are separated by a blank line and
    /// writing by a single newline, exactly like the parts the agent emits.
    fn stream(&mut self, kind: &str, text: &str) {
        let text = text.trim_end();
        if text.trim().is_empty() {
            return;
        }
        if let Some(last) = self.timeline.last_mut() {
            if last.kind == kind && last.tool.is_none() {
                if !last.text.is_empty() {
                    last.text.push_str(if kind == "text" { "\n" } else { "\n\n" });
                }
                last.text.push_str(text);
                let max = if kind == "reasoning" {
                    MAX_REASONING_CHARS
                } else {
                    MAX_TEXT_CHARS
                };
                cap(&mut last.text, max);
                return;
            }
        }
        self.timeline.push(AgentTimelineItem {
            kind: kind.to_string(),
            at_ms: now_ms(),
            text: text.to_string(),
            tool: None,
            tool_id: None,
        });
    }

    /// A one-line marker: a phase, a status change, an error, stderr.
    fn mark(&mut self, kind: &str, text: impl Into<String>) {
        self.timeline.push(AgentTimelineItem {
            kind: kind.to_string(),
            at_ms: now_ms(),
            text: text.into(),
            tool: None,
            tool_id: None,
        });
    }

    /// Records a tool call, or updates the block of the same call when the
    /// agent reports it again with a new status or output.
    fn tool_step(&mut self, id: &str, call: ToolCall) {
        if !id.is_empty() {
            if let Some(item) = self
                .timeline
                .iter_mut()
                .rev()
                .find(|item| item.tool_id.as_deref() == Some(id))
            {
                item.tool = Some(call);
                return;
            }
        }
        self.timeline.push(AgentTimelineItem {
            kind: "tool".to_string(),
            at_ms: now_ms(),
            text: String::new(),
            tool: Some(call),
            tool_id: (!id.is_empty()).then(|| id.to_string()),
        });
    }

    fn turn(&mut self, role: &str, kind: &str, text: impl Into<String>) {
        self.turns.push(AgentTurn {
            role: role.to_string(),
            text: text.into(),
            at_ms: now_ms(),
            kind: kind.to_string(),
            tool_calls: Vec::new(),
            duration_ms: self.elapsed_ms(),
            cost: self.cost,
        });
    }

    fn finish(&mut self, status: &str, phase: &str) {
        self.status = status.to_string();
        self.phase = phase.to_string();
        self.ended_at_ms = Some(now_ms());
    }
}

/// In-memory run state for every chapter the app has executed.
#[derive(Default, Clone)]
pub struct AgentLiveState {
    runs: Arc<Mutex<HashMap<String, Arc<Mutex<Run>>>>>,
}

impl AgentLiveState {
    fn key(chapter: &Path) -> String {
        chapter
            .canonicalize()
            .unwrap_or_else(|_| chapter.to_path_buf())
            .to_string_lossy()
            .into_owned()
    }

    fn get(&self, chapter: &Path) -> Option<Arc<Mutex<Run>>> {
        self.runs.lock().ok()?.get(&Self::key(chapter)).cloned()
    }

    fn begin_queue(
        &self,
        chapter: &Path,
        decisions: &[Decision],
    ) -> AppResult<Arc<Mutex<Run>>> {
        let key = Self::key(chapter);
        let mut runs = self
            .runs
            .lock()
            .map_err(|_| AppError::new("agentState", "the build run state is poisoned"))?;

        let run = if let Some(existing) = runs.get(&key) {
            existing.clone()
        } else {
            let run = Arc::new(Mutex::new(Run::new(key.clone())));
            runs.insert(key, run.clone());
            run
        };

        let mut guard = run
            .lock()
            .map_err(|_| AppError::new("agentState", "the build run is poisoned"))?;
        if guard.status == "running" {
            return Err(AppError::new(
                "agentBusy",
                "a build run is already active for this chapter",
            ));
        }
        guard.begin("Starting");
        guard.timeout_ms = decisions.first().and_then(timeout_of);
        guard.brief = agent_bridge::brief_inventory(chapter)
            .into_iter()
            .map(|(file, bytes, total)| AgentBriefItem { file, bytes, total })
            .collect();
        guard.queue.clear();
        guard.queue_total = decisions.len();
        guard.queue_done = 0;
        guard.current_decision = None;
        guard.current_task = None;
        for decision in decisions {
            guard.queue.push(AgentQueueItem {
                id: decision.id.clone().unwrap_or_default(),
                task: task_of(decision),
                status: "pending".to_string(),
                timestamp: decision.timestamp.clone(),
            });
        }
        guard.turn(
            "system",
            "queue",
            format!("Execute {} signed decision(s).", decisions.len()),
        );
        drop(guard);
        Ok(run)
    }

    fn begin_chat(
        &self,
        chapter: &Path,
        decision: &Decision,
        message: &str,
    ) -> AppResult<Arc<Mutex<Run>>> {
        let key = Self::key(chapter);
        let run = self
            .runs
            .lock()
            .ok()
            .and_then(|runs| runs.get(&key).cloned())
            .ok_or_else(|| {
                AppError::new(
                    "noAgentRun",
                    "run Execute first so the build agent has a session to continue",
                )
            })?;

        let mut guard = run
            .lock()
            .map_err(|_| AppError::new("agentState", "the build run is poisoned"))?;
        if guard.status == "running" {
            return Err(AppError::new(
                "agentBusy",
                "a build run is already active for this chapter",
            ));
        }
        if guard.session_id.is_none() {
            return Err(AppError::new(
                "noAgentSession",
                "the build agent has no session to continue; run Execute first",
            ));
        }
        guard.begin("Reading the chapter");
        guard.timeout_ms = timeout_of(decision);
        guard.current_decision = decision.id.clone();
        guard.current_task = Some(message.to_string());
        guard.turn("user", "chat", message);
        drop(guard);
        Ok(run)
    }

    /// The console's polling endpoint. An unknown chapter is simply idle.
    pub fn view(&self, chapter: &Path) -> AgentRunView {
        if let Some(run) = self.get(chapter) {
            if let Ok(run) = run.lock() {
                return run.view();
            }
        }
        AgentRunView::idle(Self::key(chapter))
    }

    /// The OpenCode session the build agent is using, if any.
    pub fn session_id(&self, chapter: &Path) -> Option<String> {
        self.get(chapter)
            .and_then(|run| run.lock().ok().and_then(|guard| guard.session_id.clone()))
    }

    /// Stops the active queue or chat. The CLI process is killed by the
    /// streaming reader's cancel flag within one polling tick.
    pub async fn cancel(&self, chapter: &Path) -> AppResult<bool> {
        let Some(run) = self.get(chapter) else {
            return Ok(false);
        };
        let running = {
            let mut guard = run
                .lock()
                .map_err(|_| AppError::new("agentState", "the build run is poisoned"))?;
            guard.cancel_requested = true;
            guard.cancel.store(true, Ordering::SeqCst);
            guard.status == "running"
        };
        if !running {
            return Ok(false);
        }

        for _ in 0..(CANCEL_GRACE_MS / 100) {
            if run
                .lock()
                .map(|guard| guard.status != "running")
                .unwrap_or(true)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        let mut guard = run
            .lock()
            .map_err(|_| AppError::new("agentState", "the build run is poisoned"))?;
        if guard.status == "running" {
            guard.push("status", "Cancelled", "the run was stopped");
            guard.finish("cancelled", "Cancelled");
        }
        Ok(true)
    }
}

/// Starts the Execute queue in a background thread and returns its first
/// snapshot immediately, so the console opens while the agent works.
pub fn start(
    state: &AgentLiveState,
    chapter: &Path,
    decisions: Vec<Decision>,
) -> AppResult<AgentRunView> {
    if decisions.is_empty() {
        return Err(AppError::new(
            "emptyQueue",
            "there is no signed decision to execute",
        ));
    }
    let chapter = canonical(chapter)?;
    for decision in &decisions {
        crate::mandates::validate_execution(&chapter, decision)?;
    }
    let run = state.begin_queue(&chapter, &decisions)?;
    let initial = run
        .lock()
        .map(|guard| guard.view())
        .map_err(|_| AppError::new("agentState", "the build run is poisoned"))?;

    let run_for_thread = run.clone();
    let chapter_for_thread = chapter.clone();
    std::thread::spawn(move || {
        let outcome = run_queue(&run_for_thread, &chapter_for_thread, &decisions);
        finish_run(&run_for_thread, outcome);
    });

    Ok(initial)
}

/// Starts a follow-up turn in the same build session.
pub fn start_chat(
    state: &AgentLiveState,
    chapter: &Path,
    decision: &Decision,
    message: &str,
) -> AppResult<AgentRunView> {
    let chapter = canonical(chapter)?;
    let run = state.begin_chat(&chapter, decision, message)?;
    let session = run
        .lock()
        .map_err(|_| AppError::new("agentState", "the build run is poisoned"))?
        .session_id
        .clone()
        .ok_or_else(|| {
            AppError::new(
                "noAgentSession",
                "the build agent has no session to continue; run Execute first",
            )
        })?;
    let initial = run
        .lock()
        .map(|guard| guard.view())
        .map_err(|_| AppError::new("agentState", "the build run is poisoned"))?;

    let run_for_thread = run.clone();
    let chapter_for_thread = chapter.clone();
    let decision = decision.clone();
    let message = message.to_string();
    std::thread::spawn(move || {
        let outcome = chat_run(
            &run_for_thread,
            &chapter_for_thread,
            &decision,
            &session,
            &message,
        );
        finish_chat(&run_for_thread, outcome);
    });

    Ok(initial)
}

/// A job this decision submitted that is still in Slurm's hands.
fn outstanding_job(chapter: &Path, id: &str) -> Option<decision_log::ExecutionEntry> {
    decision_log::list_executions(chapter)
        .ok()?
        .into_iter()
        .filter(|entry| {
            entry.kind == "job"
                && entry.decision_id == id
                && (entry.status == "pending" || entry.status == "running")
        })
        .last()
}

fn run_queue(
    run: &Arc<Mutex<Run>>,
    chapter: &Path,
    decisions: &[Decision],
) -> AppResult<()> {
    let mut failures: Vec<String> = Vec::new();

    for (index, decision) in decisions.iter().enumerate() {
        if cancel_requested(run) {
            return Err(cancelled("the execute queue was stopped"));
        }

        let id = decision.id.clone().unwrap_or_default();
        let task = task_of(decision);

        // A decision whose job is still queued or running is not run again:
        // Execute asks the cluster for its state and moves on.
        if let Some(job) = outstanding_job(chapter, &id) {
            let job_id = job.job_id.clone().unwrap_or_default();
            {
                let mut guard = lock(run)?;
                guard.phase = format!("Checking job {job_id}");
                guard.current_decision = Some(id.clone());
                guard.current_task = Some(format!("Check job {job_id}"));
                if let Some(item) = guard.queue.get_mut(index) {
                    item.status = "running".to_string();
                }
                guard.push(
                    "phase",
                    format!("Job {job_id}"),
                    "asking the cluster for its state".to_string(),
                );
            }

            let result = ssh_bridge::status(chapter, decision);
            let mut guard = lock(run)?;
            guard.queue_done += 1;
            match result {
                Ok(state) => {
                    if let Some(item) = guard.queue.get_mut(index) {
                        item.status = state.state.clone();
                    }
                    guard.push(
                        "status",
                        format!("Job {job_id}: {}", state.state),
                        String::new(),
                    );
                    guard.turn(
                        "assistant",
                        "job",
                        format!("Job {job_id} is {}.", state.state),
                    );
                }
                Err(err) => {
                    // A job with no host cannot be checked, but that is not a
                    // failed decision: it stays queued and the queue moves on.
                    let unknown_host = err.code == "noHost";
                    if unknown_host {
                        // Record the dead end so the decision leaves the queue
                        // and the row reads UNKNOWN; a manual Poke still works.
                        let block = format!(
                            "### Job {} [unknown]\n- decision: {id}\n- host: unknown\n- job-id: {job_id}\n- state: unknown",
                            signing::now_iso8601(),
                        );
                        let _ = decision_log::append(chapter, &block);
                    }
                    if let Some(item) = guard.queue.get_mut(index) {
                        item.status = if unknown_host {
                            "unknown".to_string()
                        } else {
                            "failed".to_string()
                        };
                    }
                    guard.push("error", "Job check failed", err.message.clone());
                    guard.turn("assistant", "error", err.message.clone());
                }
            }
            continue;
        }

        {
            let mut guard = lock(run)?;
            guard.phase = format!("Decision {} of {}", index + 1, decisions.len());
            guard.timeout_ms = timeout_of(decision);
            guard.current_decision = Some(id.clone());
            guard.current_task = Some(task.clone());
            // A previous decision's error must not mark this one as failed.
            guard.error = None;
            guard.job = None;
            if let Some(item) = guard.queue.get_mut(index) {
                item.status = "running".to_string();
            }
            guard.push(
                "phase",
                format!("Decision {} of {}", index + 1, decisions.len()),
                one_line(&task, 160),
            );
            guard.turn("system", "decision", format!("{id} — {task}"));
        }

        let stop = Arc::new(AtomicBool::new(false));
        let observer = observer(run.clone(), stop.clone());
        let cancel = lock(run)?.cancel.clone();
        let result =
            agent_bridge::run_live(chapter, decision, observer, cancel, Some(stop.clone()));

        let mut guard = lock(run)?;
        guard.queue_done += 1;

        match result {
            Ok(agent_run) => {
                // The agent submitted a Slurm job and the run was stopped on
                // purpose: the decision is done, so record the job (the row
                // then reads SQUEUED) and move to the next decision.
                if let Some((job_id, host)) = guard.job.clone() {
                    let block = format!(
                        "### Job {} [pending]\n- decision: {id}\n- host: {}\n- job-id: {job_id}\n- state: pending",
                        signing::now_iso8601(),
                        host.as_deref().unwrap_or("unknown"),
                    );
                    if let Err(err) = decision_log::append(chapter, &block) {
                        guard.push("error", "Job not recorded", err.message.clone());
                    }
                    if let Some(item) = guard.queue.get_mut(index) {
                        item.status = "queued".to_string();
                    }
                    guard.push(
                        "status",
                        "Decision queued",
                        format!("{id} submitted job {job_id}"),
                    );
                    guard.turn(
                        "assistant",
                        "queued",
                        format!("Decision {id} submitted job {job_id}; moving on."),
                    );
                    continue;
                }

                let failed = agent_run.timed_out
                    || agent_run.exit_code != Some(0)
                    || guard.error.is_some();
                if let Some(item) = guard.queue.get_mut(index) {
                    item.status = if failed {
                        "failed".to_string()
                    } else {
                        "done".to_string()
                    };
                }
                if let Some(model) = agent_run.model.clone() {
                    guard.model = Some(model);
                }
                if let Some(cost) = agent_run.cost {
                    guard.cost = Some(guard.cost.unwrap_or(0.0) + cost);
                }

                if failed {
                    let reason = if agent_run.timed_out {
                        "timed out".to_string()
                    } else {
                        format!(
                            "exit {}",
                            agent_run
                                .exit_code
                                .map(|code| code.to_string())
                                .unwrap_or_else(|| "none".to_string())
                        )
                    };
                    let detail = guard
                        .error
                        .clone()
                        .map(|error| format!(": {error}"))
                        .unwrap_or_default();
                    let message = format!("Decision {id} failed ({reason}){detail}.");
                    guard.error = Some(message.clone());
                    guard.push("error", "Execution failed", message.clone());
                    guard.turn("assistant", "error", message.clone());
                    failures.push(message);
                } else {
                    guard.push("status", "Decision executed", id.clone());
                    let summary = if agent_run.output.trim().is_empty() {
                        format!("Decision {id} finished cleanly.")
                    } else {
                        agent_run.output.clone()
                    };
                    guard.turn("assistant", "result", summary);
                }
            }
            Err(err) => {
                if let Some(item) = guard.queue.get_mut(index) {
                    item.status = if err.code == "cancelled" {
                        "cancelled".to_string()
                    } else {
                        "failed".to_string()
                    };
                }
                if err.code == "cancelled" || err.code == "logTampered" {
                    return Err(err);
                }
                let message = format!("Decision {id} failed: {}", err.message);
                guard.error = Some(message.clone());
                guard.push("error", "Execution failed", message.clone());
                guard.turn("assistant", "error", message.clone());
                failures.push(message);
            }
        }
    }

    if failures.is_empty() {
        return Ok(());
    }

    let summary = format!(
        "{} decision(s) failed; they are marked failed in the table and stay out of the queue until you retry them.",
        failures.len()
    );
    {
        let mut guard = lock(run)?;
        guard.error = Some(summary.clone());
        guard.push("status", "Queue finished with failures", summary.clone());
    }
    Err(AppError::new("agentFailed", summary))
}

fn chat_run(
    run: &Arc<Mutex<Run>>,
    chapter: &Path,
    decision: &Decision,
    session: &str,
    message: &str,
) -> AppResult<()> {
    let observer = observer(run.clone(), Arc::new(AtomicBool::new(false)));
    let cancel = lock(run)?.cancel.clone();
    let result = agent_bridge::chat_live(chapter, decision, session, message, observer, cancel);

    match result {
        Ok(agent_run) => {
            let mut guard = lock(run)?;
            let failed = agent_run.timed_out
                || agent_run.exit_code != Some(0)
                || guard.error.is_some();
            if let Some(model) = agent_run.model.clone() {
                guard.model = Some(model);
            }
            if let Some(cost) = agent_run.cost {
                guard.cost = Some(cost);
            }
            if failed {
                let reason = if agent_run.timed_out {
                    "timed out".to_string()
                } else {
                    format!(
                        "exit {}",
                        agent_run
                            .exit_code
                            .map(|code| code.to_string())
                            .unwrap_or_else(|| "none".to_string())
                    )
                };
                let detail = guard
                    .error
                    .clone()
                    .map(|error| format!(": {error}"))
                    .unwrap_or_default();
                let message = format!("The build chat failed ({reason}){detail}.");
                guard.error = Some(message.clone());
                guard.push("error", "Chat failed", message.clone());
                return Err(AppError::new("agentFailed", message));
            }

            let reply = if agent_run.output.trim().is_empty() {
                guard.text.trim().to_string()
            } else {
                agent_run.output.clone()
            };
            guard.push("status", "Reply ready", "");
            guard.turn("assistant", "chat", reply);
            Ok(())
        }
        Err(err) => {
            let mut guard = lock(run)?;
            if err.code == "cancelled" {
                return Err(err);
            }
            let message = format!("The build chat failed: {}", err.message);
            guard.error = Some(message.clone());
            guard.push("error", "Chat failed", message.clone());
            Err(AppError::new(err.code, message))
        }
    }
}

fn finish_run(run: &Arc<Mutex<Run>>, outcome: AppResult<()>) {
    let Ok(mut guard) = run.lock() else {
        return;
    };
    match outcome {
        Ok(()) => {
            let count = |status: &str| {
                guard
                    .queue
                    .iter()
                    .filter(|item| item.status == status)
                    .count()
            };
            let executed = count("done");
            let queued = count("queued");
            let failed = count("failed");
            let mut parts = Vec::new();
            if executed > 0 {
                parts.push(format!("{executed} executed"));
            }
            if queued > 0 {
                parts.push(format!("{queued} queued"));
            }
            if failed > 0 {
                parts.push(format!("{failed} failed"));
            }
            let summary = format!("{} decision(s): {}", guard.queue_done, parts.join(", "));
            guard.push("status", "Done", summary.clone());
            guard.turn("assistant", "result", summary);
            guard.finish("done", "Done");
        }
        Err(err) if err.code == "cancelled" => {
            guard.push("status", "Cancelled", err.message.clone());
            guard.turn("assistant", "cancel", err.message);
            guard.finish("cancelled", "Cancelled");
        }
        Err(err) => {
            if guard.error.is_none() {
                guard.error = Some(err.message.clone());
            }
            guard.push("error", "Execution failed", err.message.clone());
            guard.turn("assistant", "error", err.message);
            guard.finish("failed", "Failed");
        }
    }
}

fn finish_chat(run: &Arc<Mutex<Run>>, outcome: AppResult<()>) {
    let Ok(mut guard) = run.lock() else {
        return;
    };
    match outcome {
        Ok(()) => guard.finish("done", "Done"),
        Err(err) if err.code == "cancelled" => {
            guard.push("status", "Cancelled", err.message.clone());
            guard.turn("assistant", "cancel", err.message);
            guard.finish("cancelled", "Cancelled");
        }
        Err(err) => {
            if guard.error.is_none() {
                guard.error = Some(err.message.clone());
            }
            guard.push("error", "Chat failed", err.message.clone());
            guard.turn("assistant", "error", err.message);
            guard.finish("failed", "Failed");
        }
    }
}

/// Reads `Submitted batch job <id>` out of a tool result, and the ssh host out
/// of the command that produced it.
fn job_from_tool(state: &Value) -> Option<(String, Option<String>)> {
    // Only a tool that actually ran `sbatch` can submit a job. Without this a
    // `read` or `grep` whose output happens to quote an old submission line
    // would stop the wrong decision.
    let command = state
        .get("input")
        .and_then(|input| input.get("command").or_else(|| input.get("cmd")))
        .and_then(Value::as_str)?;
    if !command
        .split_whitespace()
        .any(|token| token == "sbatch" || token.ends_with("/sbatch"))
    {
        return None;
    }
    let output = state.get("output").and_then(Value::as_str)?;
    let job_id = submitted_job_id(output)?;
    Some((job_id, ssh_host(command)))
}

fn submitted_job_id(text: &str) -> Option<String> {
    let marker = "Submitted batch job ";
    let at = text.find(marker)? + marker.len();
    let id: String = text[at..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if id.is_empty() {
        None
    } else {
        Some(id)
    }
}

/// The first non-flag token after `ssh`, ignoring the options that take a value.
fn ssh_host(command: &str) -> Option<String> {
    let tokens: Vec<&str> = command.split_whitespace().collect();
    let at = tokens
        .iter()
        .position(|token| *token == "ssh" || token.ends_with("/ssh"))?;
    let mut index = at + 1;
    while index < tokens.len() {
        let token = tokens[index];
        if token.starts_with('-') {
            let takes_value = matches!(token, "-o" | "-p" | "-i" | "-l" | "-J" | "-F");
            index += if takes_value { 2 } else { 1 };
            continue;
        }
        return Some(token.trim_matches(|c| c == '"' || c == '\'').to_string());
    }
    None
}

fn observer(run: Arc<Mutex<Run>>, stop: Arc<AtomicBool>) -> StreamObserver {
    Arc::new(move |is_stderr, line| {
        handle_stream_line(line, is_stderr, &run);
        // A job submission ends this decision's run: the queue moves on.
        let submitted = run.lock().map(|guard| guard.job.is_some()).unwrap_or(false);
        if submitted {
            stop.store(true, Ordering::SeqCst);
        }
    })
}

fn handle_stream_line(line: &str, is_stderr: bool, run: &Arc<Mutex<Run>>) {
    let line = line.trim();
    if line.is_empty() {
        return;
    }
    let Ok(mut guard) = run.lock() else {
        return;
    };

    if is_stderr {
        if guard.stderr.len() < MAX_STDERR_CHARS {
            guard.stderr.push_str(line);
            guard.stderr.push('\n');
        }
        guard.push("stderr", "stderr", one_line(line, MAX_DETAIL_CHARS));
        return;
    }

    let Ok(event) = serde_json::from_str::<Value>(line) else {
        // `--format json` normally prints one object per line. Anything else
        // is still worth showing: it is often the only clue when the CLI
        // fails before it can emit a structured error.
        guard.push("stdout", "stdout", one_line(line, MAX_DETAIL_CHARS));
        return;
    };
    if let Some(id) = event
        .get("sessionID")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    {
        guard.session_id = Some(id.to_string());
    }

    let kind = event.get("type").and_then(Value::as_str).unwrap_or_default();
    let part = event.get("part").unwrap_or(&Value::Null);

    match kind {
        "step_start" => {
            guard.phase = "Thinking".to_string();
            guard.push("phase", "Step started", "");
        }
        "reasoning" => {
            if let Some(text) = part
                .get("text")
                .and_then(Value::as_str)
                .filter(|text| !text.trim().is_empty())
            {
                if !guard.reasoning.is_empty() {
                    guard.reasoning.push_str("\n\n");
                }
                guard.reasoning.push_str(text);
                cap(&mut guard.reasoning, MAX_REASONING_CHARS);
                guard.stream("reasoning", text);
                guard.push("reasoning", "Thinking", one_line(text, MAX_DETAIL_CHARS));
            }
            guard.phase = "Thinking".to_string();
        }
        "text" => {
            if let Some(text) = part
                .get("text")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
            {
                if !guard.text.is_empty() {
                    guard.text.push('\n');
                }
                guard.text.push_str(text);
                cap(&mut guard.text, MAX_TEXT_CHARS);
                guard.stream("text", text);
                guard.push("text", "Writing", one_line(text, MAX_DETAIL_CHARS));
            }
            guard.phase = "Writing".to_string();
        }
        "tool_use" => {
            let tool = part
                .get("tool")
                .and_then(Value::as_str)
                .unwrap_or("tool")
                .to_string();
            let state = part.get("state").unwrap_or(&Value::Null);
            if guard.job.is_none() {
                if let Some((job_id, host)) = job_from_tool(state) {
                    guard.job = Some((job_id.clone(), host.clone()));
                    guard.push(
                        "status",
                        "Job submitted",
                        format!(
                            "{job_id} on {}",
                            host.as_deref().unwrap_or("unknown host")
                        ),
                    );
                    // The observer stops this run once it sees the job.
                }
            }
            let status = state
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string();
            let input = summarise_input(state.get("input").unwrap_or(&Value::Null));
            let output = if let Some(error) = state.get("error").and_then(Value::as_str) {
                one_line(error, MAX_DETAIL_CHARS)
            } else if let Some(output) = state.get("output").and_then(Value::as_str) {
                one_line(output, MAX_DETAIL_CHARS)
            } else {
                String::new()
            };
            let call = ToolCall {
                tool: tool.clone(),
                status: status.clone(),
                input: input.clone(),
                output: output.clone(),
            };
            let id = part
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            guard.tool_step(&id, call.clone());
            if let Some(index) = guard.tool_ids.get(&id).copied() {
                if let Some(existing) = guard.tool_calls.get_mut(index) {
                    *existing = call;
                }
            } else {
                guard.tool_calls.push(call);
                if !id.is_empty() {
                    let index = guard.tool_calls.len() - 1;
                    guard.tool_ids.insert(id, index);
                }
            }
            guard.phase = format!("Calling {tool}");
            let kind = if status == "error" || status == "failed" {
                "error"
            } else {
                "tool"
            };
            let detail = if output.is_empty() {
                input
            } else {
                format!("{input} → {output}")
            };
            guard.push(kind, format!("{tool} [{status}]"), detail);
        }
        "step_finish" => {
            if let Some(cost) = part.get("cost").and_then(Value::as_f64) {
                guard.cost = Some(guard.cost.unwrap_or(0.0) + cost);
            }
            let reason = part
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("stop");
            guard.push("phase", format!("Step finished ({reason})"), "");
        }
        "error" => {
            let message = event
                .pointer("/error/message")
                .and_then(Value::as_str)
                .or_else(|| event.get("message").and_then(Value::as_str))
                .unwrap_or("the agent reported an error");
            guard.error = Some(message.to_string());
            guard.push("error", "Agent error", message);
        }
        _ => {}
    }
}

fn summarise_input(value: &Value) -> String {
    if let Some(command) = value.get("command").and_then(Value::as_str) {
        return one_line(command, 180);
    }
    for key in ["filePath", "path", "pattern", "query", "url", "description"] {
        if let Some(text) = value.get(key).and_then(Value::as_str) {
            return one_line(text, 180);
        }
    }
    let text = value.to_string();
    if text == "null" || text == "{}" {
        String::new()
    } else {
        one_line(&text, 180)
    }
}

/// The explicit time limit a decision asks for, if any. `None` means the
/// live run has no default deadline.
fn timeout_of(decision: &Decision) -> Option<u64> {
    decision
        .parameters
        .as_deref()
        .and_then(|parameters| serde_json::from_str::<Value>(parameters).ok())
        .and_then(|value| value.get("timeout_seconds").and_then(Value::as_u64))
        .map(|seconds| seconds.saturating_mul(1000))
}

fn task_of(decision: &Decision) -> String {
    decision
        .parameters
        .as_deref()
        .and_then(|parameters| serde_json::from_str::<Value>(parameters).ok())
        .and_then(|value| value.get("task").and_then(Value::as_str).map(str::to_string))
        .or_else(|| decision.action.clone())
        .unwrap_or_default()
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

fn cap(text: &mut String, max: usize) {
    // A cheap byte check avoids counting a large string on every chunk.
    if text.len() > max * 4 || text.chars().count() > max {
        let mut short: String = text.chars().take(max).collect();
        short.push_str("\n… (truncated)");
        *text = short;
    }
}

fn lock(run: &Arc<Mutex<Run>>) -> AppResult<std::sync::MutexGuard<'_, Run>> {
    run.lock()
        .map_err(|_| AppError::new("agentState", "the build run is poisoned"))
}

fn cancel_requested(run: &Arc<Mutex<Run>>) -> bool {
    run.lock()
        .map(|guard| guard.cancel_requested || guard.cancel.load(Ordering::SeqCst))
        .unwrap_or(true)
}

fn cancelled(message: &str) -> AppError {
    AppError::new("cancelled", message)
}

fn canonical(chapter: &Path) -> AppResult<std::path::PathBuf> {
    chapter.canonicalize().map_err(|err| {
        AppError::new(
            "io",
            format!("cannot resolve {}: {err}", chapter.display()),
        )
    })
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run() -> Arc<Mutex<Run>> {
        Arc::new(Mutex::new(Run::new("/tmp/chapter-01".to_string())))
    }

    fn decision(parameters: &str) -> Decision {
        Decision {
            kind: "decision".to_string(),
            id: Some("test-decision".to_string()),
            heading: String::new(),
            timestamp: None,
            status: "SIGNED".to_string(),
            action: Some("task".to_string()),
            parameters: Some(parameters.to_string()),
            what: None,
            why: None,
            details: None,
            outcome: None,
            values: Vec::new(),
            signature: None,
            signed_by: None,
            signed_at: None,
            line: 0,
            raw: String::new(),
            verified: true,
            history_count: 1,
        }
    }

    #[test]
    fn only_an_explicit_timeout_sets_a_deadline() {
        assert_eq!(timeout_of(&decision("{}")), None);
        assert_eq!(
            timeout_of(&decision(r#"{"timeout_seconds":900}"#)),
            Some(900_000)
        );
    }

    #[test]
    fn folds_reasoning_text_tools_and_session_into_the_view() {
        let run = run();
        handle_stream_line(
            &json!({
                "type": "step_start",
                "sessionID": "ses_test",
                "part": { "type": "step-start" }
            })
            .to_string(),
            false,
            &run,
        );
        handle_stream_line(
            &json!({
                "type": "reasoning",
                "sessionID": "ses_test",
                "part": { "text": "I should read results.qmd first." }
            })
            .to_string(),
            false,
            &run,
        );
        handle_stream_line(
            &json!({
                "type": "tool_use",
                "sessionID": "ses_test",
                "part": {
                    "id": "call-1",
                    "tool": "read",
                    "state": {
                        "status": "completed",
                        "input": { "filePath": "results.qmd" },
                        "output": "42 lines"
                    }
                }
            })
            .to_string(),
            false,
            &run,
        );
        handle_stream_line(
            &json!({
                "type": "text",
                "sessionID": "ses_test",
                "part": { "text": "I updated the draft." }
            })
            .to_string(),
            false,
            &run,
        );
        handle_stream_line(
            &json!({
                "type": "step_finish",
                "sessionID": "ses_test",
                "part": { "reason": "stop", "cost": 0.0125 }
            })
            .to_string(),
            false,
            &run,
        );

        let view = run.lock().unwrap().view();
        assert_eq!(view.session_id.as_deref(), Some("ses_test"));
        assert!(view.reasoning.contains("results.qmd"));
        assert!(view.text.contains("updated the draft"));
        assert_eq!(view.tool_calls.len(), 1);
        assert_eq!(view.tool_calls[0].tool, "read");
        assert_eq!(view.tool_calls[0].input, "results.qmd");
        assert_eq!(view.tool_calls[0].output, "42 lines");
        assert_eq!(view.cost, Some(0.0125));
        assert!(view.events.iter().any(|event| event.kind == "reasoning"));
        assert!(view.events.iter().any(|event| event.kind == "tool"));
    }

    #[test]
    fn the_timeline_keeps_thinking_tools_and_writing_in_order() {
        let run = run();
        for (kind, text) in [
            ("reasoning", "First thought."),
            ("reasoning", "Second thought."),
            ("text", "Reading the brief."),
        ] {
            handle_stream_line(
                &json!({ "type": kind, "part": { "text": text } }).to_string(),
                false,
                &run,
            );
        }
        handle_stream_line(
            &json!({
                "type": "tool_use",
                "part": {
                    "id": "call-9",
                    "tool": "read",
                    "state": { "status": "running", "input": { "filePath": "brief.qmd" } }
                }
            })
            .to_string(),
            false,
            &run,
        );
        handle_stream_line(
            &json!({
                "type": "tool_use",
                "part": {
                    "id": "call-9",
                    "tool": "read",
                    "state": {
                        "status": "completed",
                        "input": { "filePath": "brief.qmd" },
                        "output": "12 lines"
                    }
                }
            })
            .to_string(),
            false,
            &run,
        );
        handle_stream_line(
            &json!({ "type": "text", "part": { "text": "Done." } }).to_string(),
            false,
            &run,
        );

        let view = run.lock().unwrap().view();
        let kinds: Vec<&str> = view.timeline.iter().map(|item| item.kind.as_str()).collect();
        assert_eq!(kinds, vec!["reasoning", "text", "tool", "text"]);
        assert_eq!(
            view.timeline[0].text,
            "First thought.\n\nSecond thought.",
            "consecutive thinking must merge into one block"
        );
        assert_eq!(view.timeline[1].text, "Reading the brief.");
        let tool = view.timeline[2].tool.as_ref().expect("the tool block is missing");
        assert_eq!(tool.status, "completed", "the tool block was not updated in place");
        assert_eq!(tool.output, "12 lines");
        assert_eq!(view.timeline[3].text, "Done.");
    }

    #[test]
    fn a_repeated_tool_id_updates_the_same_row() {
        let run = run();
        for status in ["running", "completed"] {
            handle_stream_line(
                &json!({
                    "type": "tool_use",
                    "part": {
                        "id": "call-7",
                        "tool": "shell",
                        "state": {
                            "status": status,
                            "input": { "command": "ls" },
                            "output": "a.txt"
                        }
                    }
                })
                .to_string(),
                false,
                &run,
            );
        }
        let view = run.lock().unwrap().view();
        assert_eq!(view.tool_calls.len(), 1);
        assert_eq!(view.tool_calls[0].status, "completed");
    }

    #[test]
    fn plain_stdout_is_shown_as_an_event() {
        let run = run();
        handle_stream_line("warning: no model configured", false, &run);
        let view = run.lock().unwrap().view();
        assert!(view
            .events
            .iter()
            .any(|event| event.kind == "stdout" && event.detail.contains("no model")));
    }

    #[test]
    fn stderr_is_kept_and_shown_as_an_event() {
        let run = run();
        handle_stream_line("permission denied", true, &run);
        let view = run.lock().unwrap().view();
        assert!(view.stderr.contains("permission denied"));
        assert!(view.events.iter().any(|event| event.kind == "stderr"));
    }

    #[test]
    fn the_view_is_idle_before_any_run() {
        let state = AgentLiveState::default();
        let view = state.view(Path::new("/tmp/does-not-exist"));
        assert_eq!(view.status, "idle");
        assert!(view.queue.is_empty());
        assert!(!view.can_cancel);
    }

    #[test]
    fn finds_a_submitted_job_id() {
        assert_eq!(
            submitted_job_id("Submitted batch job 536915\n"),
            Some("536915".to_string())
        );
        assert_eq!(submitted_job_id("sbatch: error: invalid"), None);
        assert_eq!(submitted_job_id("Submitted batch job abc"), None);
    }

    #[test]
    fn reads_a_job_and_its_host_from_a_tool_result() {
        let state: Value = serde_json::from_str(
            r#"{"status":"completed","input":{"command":"ssh prod \"cd /scratch/case && sbatch run.sh\""},"output":"Submitted batch job 536915\n"}"#,
        )
        .unwrap();
        assert_eq!(
            job_from_tool(&state),
            Some(("536915".to_string(), Some("prod".to_string())))
        );

        let read: Value = serde_json::from_str(
            r#"{"status":"completed","input":{"command":"ls"},"output":"README.md\n"}"#,
        )
        .unwrap();
        assert_eq!(job_from_tool(&read), None);

        // A read whose output quotes an old submission must not count.
        let quoted: Value = serde_json::from_str(
            r#"{"status":"completed","input":{"path":"notes.md"},"output":"Submitted batch job 536834\n"}"#,
        )
        .unwrap();
        assert_eq!(job_from_tool(&quoted), None);

        let grep: Value = serde_json::from_str(
            r#"{"status":"completed","input":{"command":"grep -n submitted notes.md"},"output":"Submitted batch job 536834\n"}"#,
        )
        .unwrap();
        assert_eq!(job_from_tool(&grep), None);
    }

    #[test]
    fn finds_the_ssh_host_of_a_submission() {
        assert_eq!(
            ssh_host("ssh prod \"cd /scratch && sbatch run.sh\""),
            Some("prod".to_string())
        );
        assert_eq!(
            ssh_host("ssh -o BatchMode=yes -p 22 prod sbatch run.sh"),
            Some("prod".to_string())
        );
        assert_eq!(ssh_host("sbatch run.sh"), None);
    }

}
