//! Live Present builds over the OpenCode session API.
//!
//! The CLI path in `agent_bridge` only returns the final JSON. The console in
//! the Present panel needs the model's reasoning, tool calls and text as they
//! happen, and it needs a way to stop a run. This module drives an OpenCode
//! session directly:
//!
//!   * create a read-only session at the chapter directory;
//!   * subscribe to `/api/event` before sending the prompt;
//!   * stream `session.reasoning.delta`, `session.text.delta` and tool events
//!     into the app's in-memory run state;
//!   * interrupt the session with `/api/session/<id>/interrupt` on cancel.
//!
//! The model never writes files. It returns a JSON deck (or a corrected
//! master), and `present` validates and writes it exactly as before.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{json, Value};

use crate::agent_bridge::{self, AgentRun, ToolCall};
use crate::decision_log::{self, Decision};
use crate::error::{AppError, AppResult};
use crate::opencode_web;
use crate::present::{self, PresentDeck, PresentFull};

const MAX_EVENTS: usize = 600;
const MAX_REPLY_LOG_CHARS: usize = 20_000;
const MAX_TOOL_SUMMARY_CHARS: usize = 180;
const MAX_REFINE_CHARS: usize = 150_000;
const CANCEL_GRACE_MS: u64 = 3_000;

/// One row in the Present console's activity stream.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentEvent {
    pub seq: u64,
    pub at_ms: u64,
    /// `status`, `phase`, `reasoning`, `text`, `tool`, `error`.
    pub kind: String,
    pub label: String,
    pub detail: String,
}

/// One user/assistant/system row in the console's chat thread.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentTurn {
    /// `user`, `assistant` or `system`.
    pub role: String,
    pub text: String,
    pub at_ms: u64,
    /// `build`, `deck`, `chat`, `error`, `cancel`.
    pub kind: String,
    pub tool_calls: Vec<ToolCall>,
    pub duration_ms: u64,
    pub cost: Option<f64>,
}

/// A snapshot of the live Present run for one chapter.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentRunView {
    pub chapter_path: String,
    /// `idle`, `running`, `done`, `failed` or `cancelled`.
    pub status: String,
    pub phase: String,
    pub session_id: Option<String>,
    pub started_at_ms: u64,
    pub elapsed_ms: u64,
    pub events: Vec<PresentEvent>,
    pub reasoning: String,
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
    pub turns: Vec<PresentTurn>,
    pub deck: Option<PresentDeck>,
    pub error: Option<String>,
    pub warning: Option<String>,
    pub can_cancel: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentChat {
    pub decision: Decision,
    pub run: AgentRun,
    pub reply: String,
    pub deck: Option<PresentDeck>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone)]
enum Terminal {
    Succeeded,
    Failed(String),
    Interrupted,
    TimedOut,
}

struct Run {
    chapter_path: String,
    status: String,
    phase: String,
    session_id: Option<String>,
    started_at_ms: u64,
    ended_at_ms: Option<u64>,
    events: Vec<PresentEvent>,
    reasoning: String,
    text: String,
    tool_calls: Vec<ToolCall>,
    turns: Vec<PresentTurn>,
    deck: Option<PresentDeck>,
    error: Option<String>,
    warning: Option<String>,
    cancel_requested: bool,
    timed_out: bool,
    execution_started: bool,
    decision_id: Option<String>,
    model: Option<String>,
    cost: Option<f64>,
    seq: u64,
    terminal: Option<Terminal>,
    tool_names: HashMap<String, String>,
    tool_inputs: HashMap<String, String>,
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
            events: Vec::new(),
            reasoning: String::new(),
            text: String::new(),
            tool_calls: Vec::new(),
            turns: Vec::new(),
            deck: None,
            error: None,
            warning: None,
            cancel_requested: false,
            timed_out: false,
            execution_started: false,
            decision_id: None,
            model: None,
            cost: None,
            seq: 0,
            terminal: None,
            tool_names: HashMap::new(),
            tool_inputs: HashMap::new(),
        }
    }

    fn begin(&mut self, decision_id: &str, phase: &str) {
        self.status = "running".to_string();
        self.phase = phase.to_string();
        self.started_at_ms = now_ms();
        self.ended_at_ms = None;
        self.reasoning.clear();
        self.text.clear();
        self.tool_calls.clear();
        self.error = None;
        self.warning = None;
        self.cancel_requested = false;
        self.timed_out = false;
        self.execution_started = false;
        self.decision_id = Some(decision_id.to_string());
        self.model = None;
        self.cost = None;
        self.terminal = None;
        self.tool_names.clear();
        self.tool_inputs.clear();
    }

    fn elapsed_ms(&self) -> u64 {
        self.ended_at_ms
            .unwrap_or_else(now_ms)
            .saturating_sub(self.started_at_ms)
    }

    fn view(&self) -> PresentRunView {
        PresentRunView {
            chapter_path: self.chapter_path.clone(),
            status: self.status.clone(),
            phase: self.phase.clone(),
            session_id: self.session_id.clone(),
            started_at_ms: self.started_at_ms,
            elapsed_ms: self.elapsed_ms(),
            events: self.events.clone(),
            reasoning: self.reasoning.clone(),
            text: self.text.clone(),
            tool_calls: self.tool_calls.clone(),
            turns: self.turns.clone(),
            deck: self.deck.clone(),
            error: self.error.clone(),
            warning: self.warning.clone(),
            can_cancel: self.status == "running",
        }
    }

    fn push(&mut self, kind: &str, label: impl Into<String>, detail: impl Into<String>) {
        self.seq += 1;
        let event = PresentEvent {
            seq: self.seq,
            at_ms: now_ms(),
            kind: kind.to_string(),
            label: label.into(),
            detail: detail.into(),
        };
        self.events.push(event);
        if self.events.len() > MAX_EVENTS {
            self.events.remove(0);
        }
    }

    fn turn(&mut self, role: &str, kind: &str, text: impl Into<String>) {
        self.turns.push(PresentTurn {
            role: role.to_string(),
            text: text.into(),
            at_ms: now_ms(),
            kind: kind.to_string(),
            tool_calls: Vec::new(),
            duration_ms: 0,
            cost: None,
        });
    }

    fn finish(&mut self, status: &str, phase: &str) {
        self.status = status.to_string();
        self.phase = phase.to_string();
        self.ended_at_ms = Some(now_ms());
        // Keep `cancel_requested` set: a Quarto child may still be polling it
        // during the grace period. The next `begin` resets it.
    }
}

#[derive(Default)]
pub struct PresentLiveState {
    runs: Mutex<HashMap<String, Arc<Mutex<Run>>>>,
}

impl PresentLiveState {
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

    fn begin(
        &self,
        chapter: &Path,
        decision: &Decision,
        phase: &str,
    ) -> AppResult<Arc<Mutex<Run>>> {
        let key = Self::key(chapter);
        let mut runs = self
            .runs
            .lock()
            .map_err(|_| AppError::new("presentState", "the Present run state is poisoned"))?;

        if let Some(existing) = runs.get(&key) {
            let mut run = existing
                .lock()
                .map_err(|_| AppError::new("presentState", "the Present run is poisoned"))?;
            if run.status == "running" {
                return Err(AppError::new(
                    "presentBusy",
                    "a Present run is already active for this chapter",
                ));
            }
            run.begin(decision.id.as_deref().unwrap_or_default(), phase);
            return Ok(existing.clone());
        }

        let mut run = Run::new(key.clone());
        run.begin(decision.id.as_deref().unwrap_or_default(), phase);
        let run = Arc::new(Mutex::new(run));
        runs.insert(key, run.clone());
        Ok(run)
    }

    /// The console's polling endpoint. An unknown chapter is simply idle.
    pub fn view(&self, chapter: &Path) -> PresentRunView {
        if let Some(run) = self.get(chapter) {
            if let Ok(run) = run.lock() {
                return run.view();
            }
        }
        PresentRunView {
            chapter_path: Self::key(chapter),
            status: "idle".to_string(),
            phase: String::new(),
            session_id: None,
            started_at_ms: 0,
            elapsed_ms: 0,
            events: Vec::new(),
            reasoning: String::new(),
            text: String::new(),
            tool_calls: Vec::new(),
            turns: Vec::new(),
            deck: None,
            error: None,
            warning: None,
            can_cancel: false,
        }
    }

    /// Interrupts the OpenCode session (or Quarto) behind the active run.
    pub async fn cancel(&self, chapter: &Path) -> AppResult<bool> {
        let Some(run) = self.get(chapter) else {
            return Ok(false);
        };
        let (session_id, running) = {
            let mut guard = run
                .lock()
                .map_err(|_| AppError::new("presentState", "the Present run is poisoned"))?;
            guard.cancel_requested = true;
            (guard.session_id.clone(), guard.status == "running")
        };
        if !running {
            return Ok(false);
        }

        if let Some(session) = session_id {
            let api = Api::connect().await?;
            let _ = api.interrupt(&session).await?;

            // Give the event stream a moment to deliver the interrupted event.
            for _ in 0..(CANCEL_GRACE_MS / 100) {
                if run
                    .lock()
                    .map(|guard| guard.terminal.is_some())
                    .unwrap_or(true)
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }

        let mut guard = run
            .lock()
            .map_err(|_| AppError::new("presentState", "the Present run is poisoned"))?;
        if guard.terminal.is_none() {
            guard.terminal = Some(Terminal::Interrupted);
        }
        if guard.status == "running" {
            guard.push("status", "Cancelled", "the run was stopped");
            guard.finish("cancelled", "Cancelled");
        }
        Ok(true)
    }
}

struct Api {
    base: String,
    password: String,
    client: reqwest::Client,
    /// The SSE stream is long-lived: a total request timeout would kill it
    /// after 30 s, before a slow model finishes. The run's own deadline and
    /// the per-chunk timeout in `read_events` bound it instead.
    events: reqwest::Client,
}

impl Api {
    async fn connect() -> AppResult<Self> {
        let (base, password) = opencode_web::discover().await?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|err| {
                AppError::new("presentApi", format!("cannot build the HTTP client: {err}"))
            })?;
        let events = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|err| {
                AppError::new(
                    "presentApi",
                    format!("cannot build the event client: {err}"),
                )
            })?;
        Ok(Self {
            base,
            password,
            client,
            events,
        })
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.client
            .request(method, format!("{}{}", self.base, path))
            .basic_auth("opencode", Some(&self.password))
    }

    async fn create_session(&self, chapter: &Path, title: &str) -> AppResult<String> {
        let body = json!({
            "title": title,
            "agent": "plan",
            "location": { "directory": chapter },
            "permissions": present_permissions(),
        });
        let value = self
            .request(reqwest::Method::POST, "/api/session")
            .json(&body)
            .send()
            .await
            .map_err(|err| AppError::new("presentApi", format!("cannot create a session: {err}")))?
            .error_for_status()
            .map_err(|err| {
                AppError::new("presentApi", format!("OpenCode refused the session: {err}"))
            })?
            .json::<Value>()
            .await
            .map_err(|err| {
                AppError::new("presentApi", format!("cannot read the new session: {err}"))
            })?;

        let id = value
            .pointer("/data/id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| {
                AppError::new("presentApi", "OpenCode did not return a session id")
            })?;

        // Keep the build session out of the user's normal session list, like
        // `opencode run --archived`. An archived session still accepts prompts.
        let _ = self
            .request(reqwest::Method::PATCH, &format!("/api/session/{id}"))
            .json(&json!({ "archived": true }))
            .send()
            .await;

        Ok(id)
    }

    async fn session_exists(&self, id: &str) -> AppResult<bool> {
        let response = self
            .request(reqwest::Method::GET, &format!("/api/session/{id}"))
            .send()
            .await
            .map_err(|err| {
                AppError::new("presentApi", format!("cannot check the session: {err}"))
            })?;
        Ok(response.status().is_success())
    }

    async fn prompt(&self, id: &str, text: &str) -> AppResult<()> {
        let response = self
            .request(reqwest::Method::POST, &format!("/api/session/{id}/prompt"))
            .json(&json!({ "text": text }))
            .send()
            .await
            .map_err(|err| AppError::new("presentApi", format!("cannot send the prompt: {err}")))?;
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(AppError::new(
                "presentApi",
                format!("OpenCode refused the prompt ({status}): {body}"),
            ));
        }
        Ok(())
    }

    async fn interrupt(&self, id: &str) -> AppResult<bool> {
        let response = self
            .request(
                reqwest::Method::POST,
                &format!("/api/session/{id}/interrupt"),
            )
            .send()
            .await
            .map_err(|err| {
                AppError::new("presentApi", format!("cannot interrupt the session: {err}"))
            })?;
        if !response.status().is_success() {
            return Ok(false);
        }
        let value = response.json::<Value>().await.unwrap_or(Value::Null);
        Ok(value
            .get("interrupted")
            .and_then(Value::as_bool)
            .unwrap_or(false))
    }

    async fn messages(&self, id: &str) -> AppResult<Vec<Value>> {
        let value = self
            .request(
                reqwest::Method::GET,
                &format!("/api/session/{id}/message?order=asc&limit=200"),
            )
            .send()
            .await
            .map_err(|err| {
                AppError::new("presentApi", format!("cannot read the messages: {err}"))
            })?
            .error_for_status()
            .map_err(|err| {
                AppError::new("presentApi", format!("OpenCode refused the messages: {err}"))
            })?
            .json::<Value>()
            .await
            .map_err(|err| {
                AppError::new("presentApi", format!("cannot parse the messages: {err}"))
            })?;
        Ok(value
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }

    async fn events(&self) -> AppResult<reqwest::Response> {
        let request = self
            .events
            .get(format!("{}/api/event", self.base))
            .basic_auth("opencode", Some(&self.password));
        let response = tokio::time::timeout(Duration::from_secs(15), request.send())
            .await
            .map_err(|_| {
                AppError::new("presentApi", "timed out subscribing to the event stream")
            })?
            .map_err(|err| {
                AppError::new("presentApi", format!("cannot subscribe to events: {err}"))
            })?;
        if !response.status().is_success() {
            return Err(AppError::new(
                "presentApi",
                format!("OpenCode refused the event stream ({})", response.status()),
            ));
        }
        Ok(response)
    }
}

/// Builds a deck and streams the run into the console state.
pub async fn build(
    state: &PresentLiveState,
    chapter: &Path,
    decision: &Decision,
) -> AppResult<crate::present::PresentBuild> {
    let chapter = canonical(chapter)?;
    crate::mandates::validate_execution(&chapter, decision)?;
    let run = state.begin(&chapter, decision, "Reading present.qmd")?;
    run.lock()
        .map_err(|_| AppError::new("presentState", "the Present run is poisoned"))?
        .turn("system", "build", "Build the Present deck from present.qmd");

    let result = build_inner(&run, &chapter, decision).await;
    match result {
        Ok((agent_run, deck)) => {
            let mut guard = run
                .lock()
                .map_err(|_| AppError::new("presentState", "the Present run is poisoned"))?;
            guard.deck = Some(deck.clone());
            guard.push(
                "status",
                "Deck ready",
                format!("{} slide(s)", deck.slides.len()),
            );
            guard.turn(
                "assistant",
                "deck",
                format!("Deck built: {} slide(s).", deck.slides.len()),
            );
            guard.finish("done", "Done");
            Ok(crate::present::PresentBuild {
                decision: decision.clone(),
                run: agent_run,
                deck,
            })
        }
        Err(err) => {
            let mut guard = run
                .lock()
                .map_err(|_| AppError::new("presentState", "the Present run is poisoned"))?;
            guard.error = Some(err.message.clone());
            guard.push("error", "Build failed", err.message.clone());
            guard.turn("assistant", "error", err.message.clone());
            let status = if err.code == "cancelled" {
                "cancelled"
            } else {
                "failed"
            };
            let phase = if err.code == "cancelled" {
                "Cancelled"
            } else {
                "Failed"
            };
            guard.finish(status, phase);
            Err(err)
        }
    }
}

async fn build_inner(
    run: &Arc<Mutex<Run>>,
    chapter: &Path,
    decision: &Decision,
) -> AppResult<(AgentRun, PresentDeck)> {
    let api = Api::connect().await?;
    let session = session_for(&api, run, chapter, "Present build").await?;
    let prompt = agent_bridge::build_present_prompt(chapter)?;
    let timeout = decision_timeout(decision);
    let since = now_ms();
    let log_before = read_log(chapter);

    let response = api.events().await?;
    let reader = tokio::spawn(read_events(
        response,
        session.clone(),
        run.clone(),
        Instant::now() + timeout,
    ));

    if let Err(err) = api.prompt(&session, &prompt).await {
        reader.abort();
        return Err(err);
    }

    let terminal = wait_terminal(run, timeout).await?;
    reader.abort();
    check_log(chapter, &log_before)?;

    match terminal {
        Terminal::Succeeded => {}
        Terminal::Interrupted => {
            append_live_log(chapter, decision, "build", "cancelled", &session, None, "", run)?;
            return Err(cancelled("the Present build was cancelled"));
        }
        Terminal::TimedOut => {
            let _ = api.interrupt(&session).await;
            append_live_log(
                chapter,
                decision,
                "build",
                "failed",
                &session,
                None,
                "the build timed out",
                run,
            )?;
            return Err(AppError::new(
                "presentTimeout",
                "the Present build timed out",
            ));
        }
        Terminal::Failed(message) => {
            append_live_log(
                chapter,
                decision,
                "build",
                "failed",
                &session,
                None,
                &message,
                run,
            )?;
            return Err(AppError::new("presentRun", message));
        }
    }

    let message = final_message(&api, &session, since, run).await?;
    if run
        .lock()
        .map(|guard| guard.cancel_requested)
        .unwrap_or(false)
    {
        return Err(cancelled("the Present build was cancelled"));
    }
    let deck = match present::write_deck(chapter, &message.text) {
        Ok(deck) => deck,
        Err(err) => {
            append_live_log(
                chapter,
                decision,
                "build",
                "failed",
                &session,
                None,
                &message.text,
                run,
            )?;
            return Err(err);
        }
    };

    append_live_log(
        chapter,
        decision,
        "build",
        "ok",
        &session,
        None,
        &message.text,
        run,
    )?;

    let agent_run = agent_run(decision, "Build the Present deck", &message, run);

    // Build makes the deck viewable immediately: render the full deck and all
    // slide previews deterministically with Quarto (no extra model call).
    set_phase(run, "Rendering with Quarto");
    let run_for_render = run.clone();
    let run_for_cancel = run.clone();
    let chapter_for_render = chapter.to_path_buf();
    let render = tokio::task::spawn_blocking(move || {
        present::render_after_build(
            &chapter_for_render,
            &|message| set_phase(&run_for_render, message),
            &|| {
                run_for_cancel
                    .lock()
                    .map(|guard| guard.cancel_requested)
                    .unwrap_or(false)
            },
        )
    })
    .await
    .map_err(|err| {
        AppError::new(
            "presentRender",
            format!("the Quarto render task stopped: {err}"),
        )
    })?;
    let deck = match render {
        Ok(rendered) => rendered,
        Err(err) => {
            if err.code == "cancelled" {
                return Err(err);
            }
            if let Ok(mut guard) = run.lock() {
                guard.warning = Some(format!(
                    "the deck was built but the Quarto render failed: {}",
                    err.message
                ));
                guard.push("status", "Render warning", err.message.clone());
            }
            present::load(chapter)?.unwrap_or(deck)
        }
    };
    Ok((agent_run, deck))
}

/// Checks the master with the model, then renders the real deck with Quarto.
pub async fn render_full(
    state: &PresentLiveState,
    chapter: &Path,
    decision: &Decision,
) -> AppResult<PresentFull> {
    let chapter = canonical(chapter)?;
    crate::mandates::validate_execution(&chapter, decision)?;
    let run = state.begin(&chapter, decision, "Loading the generated deck")?;
    run.lock()
        .map_err(|_| AppError::new("presentState", "the Present run is poisoned"))?
        .turn("system", "build", "Render the full Present deck");

    let result = render_full_inner(&run, &chapter, decision).await;
    match result {
        Ok((checked, full)) => {
            let mut guard = run
                .lock()
                .map_err(|_| AppError::new("presentState", "the Present run is poisoned"))?;
            guard.deck = present::load(&chapter)?.or(guard.deck.clone());
            guard.push("status", "Full deck ready", "present-master.html");
            guard.turn("assistant", "deck", "Full Reveal.js deck rendered.");
            guard.finish("done", "Done");
            Ok(PresentFull {
                decision: decision.clone(),
                run: checked,
                url: full.url,
                built_at_ms: full.built_at_ms,
                warning: full.warning,
            })
        }
        Err(err) => {
            let mut guard = run
                .lock()
                .map_err(|_| AppError::new("presentState", "the Present run is poisoned"))?;
            guard.error = Some(err.message.clone());
            guard.push("error", "Render failed", err.message.clone());
            guard.turn("assistant", "error", err.message.clone());
            let status = if err.code == "cancelled" {
                "cancelled"
            } else {
                "failed"
            };
            let phase = if err.code == "cancelled" {
                "Cancelled"
            } else {
                "Failed"
            };
            guard.finish(status, phase);
            Err(err)
        }
    }
}

async fn render_full_inner(
    run: &Arc<Mutex<Run>>,
    chapter: &Path,
    decision: &Decision,
) -> AppResult<(Option<AgentRun>, PresentFull)> {
    let deck = present::load(chapter)?
        .ok_or_else(|| AppError::new("noPresent", "build the Present deck first"))?;
    let site = present::site_dir(chapter)?;
    let slides: Vec<(String, String)> = deck
        .slides
        .iter()
        .map(|slide| (slide.file.clone(), slide.title.clone()))
        .collect();
    let enabled: Vec<String> = deck
        .slides
        .iter()
        .filter(|slide| slide.render)
        .map(|slide| slide.file.clone())
        .collect();
    if enabled.is_empty() {
        return Err(AppError::new(
            "badPresent",
            "enable at least one slide before Render-Full",
        ));
    }

    let api = Api::connect().await?;
    let session = session_for(&api, run, chapter, "Present master check").await?;
    let prompt = agent_bridge::build_master_prompt(chapter, &deck.master, &slides);
    let timeout = decision_timeout(decision);
    let since = now_ms();
    let log_before = read_log(chapter);

    set_phase(run, "Checking the master");
    let response = api.events().await?;
    let reader = tokio::spawn(read_events(
        response,
        session.clone(),
        run.clone(),
        Instant::now() + timeout,
    ));
    if let Err(err) = api.prompt(&session, &prompt).await {
        reader.abort();
        return Err(err);
    }
    let terminal = wait_terminal(run, timeout).await?;
    reader.abort();
    check_log(chapter, &log_before)?;

    let mut checked = None;
    let mut warning = None;

    match terminal {
        Terminal::Succeeded => {
            let message = final_message(&api, &session, since, run).await?;
            if run
                .lock()
                .map(|guard| guard.cancel_requested)
                .unwrap_or(false)
            {
                return Err(cancelled("the master check was cancelled"));
            }
            match present::normalise_checked_master(&message.text, &deck.master, &site) {
                Ok(master) => {
                    std::fs::write(site.join(present::MASTER_FILE), master.as_bytes()).map_err(
                        |err| {
                            AppError::new(
                                "io",
                                format!("cannot write {}: {err}", present::MASTER_FILE),
                            )
                        },
                    )?;
                    present::sync_manifest_from_master(&site, &master, &deck.title)?;
                    checked = Some(agent_run(
                        decision,
                        "Check the Present master",
                        &message,
                        run,
                    ));
                }
                Err(err) => {
                    warning = Some(format!(
                        "the model's master was not usable ({}); the previous master was rendered",
                        err.message
                    ));
                    checked = Some(agent_run(
                        decision,
                        "Check the Present master",
                        &message,
                        run,
                    ));
                }
            }
        }
        Terminal::Interrupted => {
            return Err(cancelled("the master check was cancelled"));
        }
        Terminal::TimedOut => {
            let _ = api.interrupt(&session).await;
            warning = Some(
                "the master check timed out; the previous master was rendered".to_string(),
            );
        }
        Terminal::Failed(message) => {
            warning = Some(format!(
                "the master check failed ({}); the previous master was rendered",
                message
            ));
        }
    }

    set_phase(run, "Rendering with Quarto");
    let run_for_render = run.clone();
    let run_for_cancel = run.clone();
    let chapter_for_render = chapter.to_path_buf();
    let site_for_render = site.clone();
    let enabled_for_render = enabled.clone();
    let render = tokio::task::spawn_blocking(move || {
        present::run_quarto_with(
            &site_for_render,
            &chapter_for_render,
            &enabled_for_render,
            &|message| set_phase(&run_for_render, message),
            &|| {
                run_for_cancel
                    .lock()
                    .map(|guard| guard.cancel_requested)
                    .unwrap_or(false)
            },
        )
    })
    .await
    .map_err(|err| {
        AppError::new(
            "presentRender",
            format!("the Quarto render task stopped: {err}"),
        )
    })?;

    if let Err(err) = render {
        return Err(err);
    }

    let built_at_ms = present::file_ms(&site.join(present::MASTER_HTML));
    present::write_full_manifest(&site, &enabled, built_at_ms)?;
    let full = PresentFull {
        decision: decision.clone(),
        run: checked.clone(),
        url: present::present_url(chapter, present::MASTER_HTML),
        built_at_ms,
        warning: warning.clone(),
    };

    {
        let mut guard = run
            .lock()
            .map_err(|_| AppError::new("presentState", "the Present run is poisoned"))?;
        guard.warning = warning;
        if let Some(deck) = present::load(chapter)? {
            guard.deck = Some(deck);
        }
    }

    Ok((checked, full))
}

/// Sends a follow-up message to the same session. A JSON answer replaces the
/// deck; a prose answer is a normal chat reply.
pub async fn chat(
    state: &PresentLiveState,
    chapter: &Path,
    decision: &Decision,
    message: &str,
) -> AppResult<PresentChat> {
    let chapter = canonical(chapter)?;
    let message = message.trim();
    if message.is_empty() {
        return Err(AppError::new("emptyMessage", "write a message first"));
    }
    crate::mandates::validate_execution(&chapter, decision)?;
    let run = state.begin(&chapter, decision, "Reading the deck")?;
    {
        let mut guard = run
            .lock()
            .map_err(|_| AppError::new("presentState", "the Present run is poisoned"))?;
        guard.turn("user", "chat", message);
    }

    let result = chat_inner(&run, &chapter, decision, message).await;
    match result {
        Ok((agent_run, reply, deck, warning)) => {
            let mut guard = run
                .lock()
                .map_err(|_| AppError::new("presentState", "the Present run is poisoned"))?;
            if let Some(deck) = &deck {
                guard.deck = Some(deck.clone());
                guard.push(
                    "status",
                    "Deck updated",
                    format!("{} slide(s)", deck.slides.len()),
                );
                guard.turn("assistant", "deck", "Deck updated from the refinement.");
            } else {
                guard.push("status", "Reply ready", "");
                guard.turn("assistant", "chat", reply.clone());
            }
            guard.warning = warning.clone();
            guard.finish("done", "Done");
            Ok(PresentChat {
                decision: decision.clone(),
                run: agent_run,
                reply,
                deck,
                warning,
            })
        }
        Err(err) => {
            let mut guard = run
                .lock()
                .map_err(|_| AppError::new("presentState", "the Present run is poisoned"))?;
            guard.error = Some(err.message.clone());
            guard.push("error", "Chat failed", err.message.clone());
            guard.turn("assistant", "error", err.message.clone());
            let status = if err.code == "cancelled" {
                "cancelled"
            } else {
                "failed"
            };
            let phase = if err.code == "cancelled" {
                "Cancelled"
            } else {
                "Failed"
            };
            guard.finish(status, phase);
            Err(err)
        }
    }
}

async fn chat_inner(
    run: &Arc<Mutex<Run>>,
    chapter: &Path,
    decision: &Decision,
    message: &str,
) -> AppResult<(AgentRun, String, Option<PresentDeck>, Option<String>)> {
    let deck = present::load(chapter)?
        .or_else(|| {
            run.lock()
                .ok()
                .and_then(|guard| guard.deck.clone())
        })
        .ok_or_else(|| AppError::new("noPresent", "build the Present deck first"))?;

    let api = Api::connect().await?;
    let session = session_for(&api, run, chapter, "Present chat").await?;
    let prompt = build_refinement_prompt(chapter, &deck, message)?;
    let timeout = decision_timeout(decision);
    let since = now_ms();
    let log_before = read_log(chapter);

    let response = api.events().await?;
    let reader = tokio::spawn(read_events(
        response,
        session.clone(),
        run.clone(),
        Instant::now() + timeout,
    ));
    if let Err(err) = api.prompt(&session, &prompt).await {
        reader.abort();
        return Err(err);
    }
    let terminal = wait_terminal(run, timeout).await?;
    reader.abort();
    check_log(chapter, &log_before)?;

    match terminal {
        Terminal::Succeeded => {}
        Terminal::Interrupted => {
            append_chat_log(chapter, decision, "cancelled", &session, message, "", run)?;
            return Err(cancelled("the Present chat was cancelled"));
        }
        Terminal::TimedOut => {
            let _ = api.interrupt(&session).await;
            append_chat_log(
                chapter,
                decision,
                "failed",
                &session,
                message,
                "the chat timed out",
                run,
            )?;
            return Err(AppError::new(
                "presentTimeout",
                "the Present chat timed out",
            ));
        }
        Terminal::Failed(error) => {
            append_chat_log(
                chapter,
                decision,
                "failed",
                &session,
                message,
                &error,
                run,
            )?;
            return Err(AppError::new("presentRun", error));
        }
    }

    let final_message = final_message(&api, &session, since, run).await?;
    if run
        .lock()
        .map(|guard| guard.cancel_requested)
        .unwrap_or(false)
    {
        return Err(cancelled("the Present chat was cancelled"));
    }
    let mut warning = None;
    let mut updated = None;
    let reply = final_message.text.clone();

    if reply.trim_start().starts_with('{') {
        match present::write_deck(chapter, &reply) {
            Ok(deck) => updated = Some(deck),
            Err(err) => {
                warning = Some(format!(
                    "the model returned JSON that was not a usable deck: {}",
                    err.message
                ));
            }
        }
    }

    append_chat_log(
        chapter,
        decision,
        "ok",
        &session,
        message,
        &reply,
        run,
    )?;

    let agent_run = agent_run(decision, message, &final_message, run);
    Ok((agent_run, reply, updated, warning))
}

async fn session_for(
    api: &Api,
    run: &Arc<Mutex<Run>>,
    chapter: &Path,
    title: &str,
) -> AppResult<String> {
    let existing = run
        .lock()
        .ok()
        .and_then(|guard| guard.session_id.clone());
    if let Some(session) = existing {
        if api.session_exists(&session).await.unwrap_or(false) {
            return Ok(session);
        }
    }
    let name = chapter
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("chapter");
    let session = api
        .create_session(chapter, &format!("NumTacStudio Present — {name} — {title}"))
        .await?;
    if let Ok(mut guard) = run.lock() {
        guard.session_id = Some(session.clone());
    }
    Ok(session)
}

async fn read_events(
    mut response: reqwest::Response,
    session_id: String,
    run: Arc<Mutex<Run>>,
    deadline: Instant,
) {
    let mut buffer = String::new();
    loop {
        let done = run
            .lock()
            .map(|guard| guard.terminal.is_some())
            .unwrap_or(true);
        if done || Instant::now() > deadline {
            return;
        }

        let chunk = tokio::time::timeout(Duration::from_secs(1), response.chunk()).await;
        match chunk {
            Err(_) => continue,
            Ok(Ok(Some(bytes))) => {
                buffer.push_str(&String::from_utf8_lossy(&bytes));
                while let Some(position) = buffer.find('\n') {
                    let line: String = buffer.drain(..=position).collect();
                    handle_sse_line(line.trim_end(), &session_id, &run);
                }
            }
            Ok(Ok(None)) => {
                if let Ok(mut guard) = run.lock() {
                    if guard.terminal.is_none() {
                        guard.terminal = Some(Terminal::Failed(
                            "the event stream closed before the run finished".to_string(),
                        ));
                        guard.push("error", "Event stream closed", "");
                    }
                }
                return;
            }
            Ok(Err(err)) => {
                if let Ok(mut guard) = run.lock() {
                    guard.push("error", "Event stream stopped", err.to_string());
                    if guard.terminal.is_none() {
                        guard.terminal = Some(Terminal::Failed(format!(
                            "the event stream stopped: {err}"
                        )));
                    }
                }
                return;
            }
        }
    }
}

fn handle_sse_line(line: &str, session_id: &str, run: &Arc<Mutex<Run>>) {
    let Some(payload) = line.strip_prefix("data:") else {
        return;
    };
    let payload = payload.trim();
    if payload.is_empty() {
        return;
    }
    let Ok(event) = serde_json::from_str::<Value>(payload) else {
        return;
    };
    let kind = event.get("type").and_then(Value::as_str).unwrap_or_default();
    let data = event.get("data").unwrap_or(&Value::Null);
    if data.get("sessionID").and_then(Value::as_str) != Some(session_id) {
        return;
    }

    let Ok(mut guard) = run.lock() else {
        return;
    };

    match kind {
        "session.execution.started" => {
            guard.execution_started = true;
            guard.phase = "Thinking".to_string();
            guard.push("phase", "Execution started", "");
        }
        "session.step.started" => {
            let model = data
                .pointer("/model/providerID")
                .and_then(Value::as_str)
                .zip(data.pointer("/model/id").and_then(Value::as_str))
                .map(|(provider, id)| format!("{provider}/{id}"));
            if let Some(model) = model {
                guard.model = Some(model);
            }
            guard.phase = "Thinking".to_string();
            guard.push("phase", "Step started", "");
        }
        "session.reasoning.started" => {
            guard.phase = "Thinking".to_string();
            guard.push("reasoning", "Thinking…", "");
        }
        "session.reasoning.delta" => {
            if let Some(delta) = data.get("delta").and_then(Value::as_str) {
                guard.reasoning.push_str(delta);
            }
        }
        "session.text.started" => {
            guard.phase = "Writing".to_string();
            guard.push("text", "Writing…", "");
        }
        "session.text.delta" => {
            if let Some(delta) = data.get("delta").and_then(Value::as_str) {
                guard.text.push_str(delta);
            }
        }
        "session.tool.input.started" => {
            let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
            let name = data
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("tool")
                .to_string();
            guard.tool_names.insert(id.to_string(), name.clone());
            guard.phase = format!("Calling {name}");
            guard.push("tool", format!("Calling {name}"), "");
        }
        "session.tool.called" => {
            let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
            let name = guard
                .tool_names
                .get(id)
                .cloned()
                .unwrap_or_else(|| "tool".to_string());
            let input = summarize(data.get("input").unwrap_or(&Value::Null));
            guard.tool_inputs.insert(id.to_string(), input.clone());
            guard.push("tool", format!("{name} input"), input);
        }
        "session.tool.success" => {
            let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
            let name = guard
                .tool_names
                .get(id)
                .cloned()
                .unwrap_or_else(|| "tool".to_string());
            let input = guard.tool_inputs.get(id).cloned().unwrap_or_default();
            let output = tool_content(data.get("content"));
            guard.tool_calls.push(ToolCall {
                tool: name.clone(),
                status: "completed".to_string(),
                input: input.clone(),
                output: output.clone(),
            });
            guard.push("tool", format!("{name} ✓"), output);
        }
        "session.tool.failed" => {
            let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
            let name = guard
                .tool_names
                .get(id)
                .cloned()
                .unwrap_or_else(|| "tool".to_string());
            let input = guard.tool_inputs.get(id).cloned().unwrap_or_default();
            let output = data
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("tool failed")
                .to_string();
            guard.tool_calls.push(ToolCall {
                tool: name.clone(),
                status: "failed".to_string(),
                input,
                output: output.clone(),
            });
            guard.push("error", format!("{name} failed"), output);
        }
        "session.step.ended" => {
            if let Some(cost) = data.get("cost").and_then(Value::as_f64) {
                guard.cost = Some(guard.cost.unwrap_or(0.0) + cost);
            }
            let finish = data
                .get("finish")
                .and_then(Value::as_str)
                .unwrap_or("stop");
            let tokens = data
                .pointer("/tokens/reasoning")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            guard.push(
                "phase",
                format!("Step finished ({finish})"),
                format!("{tokens} reasoning token(s)"),
            );
        }
        "session.step.failed" => {
            let message = data
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("the model step failed");
            if guard.cancel_requested && message.to_ascii_lowercase().contains("interrupt") {
                guard.push("status", "Interrupted", message);
            } else {
                guard.push("error", "Model step failed", message);
            }
        }
        "session.execution.succeeded" => {
            guard.terminal = Some(Terminal::Succeeded);
            guard.phase = "Finishing".to_string();
            guard.push("phase", "Execution succeeded", "");
        }
        "session.execution.failed" => {
            let message = data
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("the agent execution failed")
                .to_string();
            guard.terminal = Some(Terminal::Failed(message.clone()));
            guard.push("error", "Execution failed", message);
        }
        "session.execution.interrupted" => {
            let reason = data
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("user");
            guard.terminal = Some(Terminal::Interrupted);
            guard.push("status", "Interrupted", reason);
        }
        "session.idle" => {
            if guard.execution_started && guard.terminal.is_none() {
                guard.terminal = Some(Terminal::Succeeded);
                guard.phase = "Finishing".to_string();
            }
        }
        "session.retry.scheduled" => {
            guard.push("status", "Retrying", "");
        }
        "session.compaction.started" => {
            guard.push("status", "Compacting context", "");
        }
        "session.compaction.ended" => {
            guard.push("status", "Context compacted", "");
        }
        _ => {}
    }
}

async fn wait_terminal(run: &Arc<Mutex<Run>>, timeout: Duration) -> AppResult<Terminal> {
    let deadline = Instant::now() + timeout;
    loop {
        {
            let guard = run
                .lock()
                .map_err(|_| AppError::new("presentState", "the Present run is poisoned"))?;
            if let Some(terminal) = guard.terminal.clone() {
                return Ok(terminal);
            }
            if guard.cancel_requested {
                // The interrupt command also sets `terminal`; this is the
                // fallback when the event stream is slow.
                if Instant::now() > deadline {
                    return Ok(Terminal::Interrupted);
                }
            }
        }
        if Instant::now() > deadline {
            let mut guard = run
                .lock()
                .map_err(|_| AppError::new("presentState", "the Present run is poisoned"))?;
            guard.timed_out = true;
            guard.terminal = Some(Terminal::TimedOut);
            guard.push("error", "Timed out", "the run exceeded its time limit");
            return Ok(Terminal::TimedOut);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

struct FinalMessage {
    text: String,
    model: Option<String>,
    cost: Option<f64>,
    tool_calls: Vec<ToolCall>,
}

async fn final_message(
    api: &Api,
    session: &str,
    since_ms: u64,
    run: &Arc<Mutex<Run>>,
) -> AppResult<FinalMessage> {
    let messages = api.messages(session).await?;
    let mut best: Option<&Value> = None;
    for message in messages.iter().rev() {
        if message.get("type").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let created = message
            .pointer("/time/created")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if created + 1_000 < since_ms {
            continue;
        }
        if !assistant_text(message).trim().is_empty() {
            best = Some(message);
            break;
        }
    }

    let fallback = run
        .lock()
        .ok()
        .map(|guard| (guard.text.clone(), guard.reasoning.clone()))
        .unwrap_or_default();

    let Some(message) = best else {
        if fallback.0.trim().is_empty() {
            return Err(AppError::new(
                "emptyPresent",
                "the model returned no text; nothing was written",
            ));
        }
        return Ok(FinalMessage {
            text: fallback.0,
            model: None,
            cost: None,
            tool_calls: Vec::new(),
        });
    };

    let text = assistant_text(message);
    let reasoning = assistant_reasoning(message);
    let model = message
        .pointer("/model/providerID")
        .and_then(Value::as_str)
        .zip(message.pointer("/model/id").and_then(Value::as_str))
        .map(|(provider, id)| format!("{provider}/{id}"))
        .or_else(|| {
            message
                .pointer("/model/id")
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    let cost = message.get("cost").and_then(Value::as_f64);
    let tool_calls = tool_calls_from_message(message);

    // The final message carries the full reasoning even when the event stream
    // started late; use it as a fallback for the console.
    if let Ok(mut guard) = run.lock() {
        if guard.reasoning.trim().is_empty() && !reasoning.trim().is_empty() {
            guard.reasoning = reasoning.clone();
        }
        if guard.text.len() < text.len() {
            guard.text = text.clone();
        }
    }

    Ok(FinalMessage {
        text,
        model,
        cost,
        tool_calls,
    })
}

fn agent_run(
    decision: &Decision,
    task: &str,
    message: &FinalMessage,
    run: &Arc<Mutex<Run>>,
) -> AgentRun {
    let (duration_ms, mut tool_calls, cost, model, timed_out) = run
        .lock()
        .map(|guard| {
            (
                guard.elapsed_ms(),
                guard.tool_calls.clone(),
                guard.cost.or(message.cost),
                guard.model.clone().or_else(|| message.model.clone()),
                guard.timed_out,
            )
        })
        .unwrap_or((0, Vec::new(), message.cost, message.model.clone(), false));
    if tool_calls.is_empty() {
        tool_calls = message.tool_calls.clone();
    }
    AgentRun {
        decision_id: decision.id.clone().unwrap_or_default(),
        agent: "opencode".to_string(),
        model,
        task: task.to_string(),
        exit_code: Some(0),
        timed_out,
        duration_ms,
        tool_calls,
        output: message.text.clone(),
        stderr: String::new(),
        cost,
        truncated: false,
    }
}

fn append_live_log(
    chapter: &Path,
    decision: &Decision,
    phase: &str,
    status: &str,
    session: &str,
    user: Option<&str>,
    answer: &str,
    run: &Arc<Mutex<Run>>,
) -> AppResult<()> {
    let (duration_ms, model, tool_calls, cost) = run
        .lock()
        .map(|guard| {
            (
                guard.elapsed_ms(),
                guard.model.clone(),
                guard.tool_calls.len(),
                guard.cost,
            )
        })
        .unwrap_or((0, None, 0, None));

    let mut block = format!(
        "### Agent {} [present {phase} {status}]\n- decision: {}\n- agent: opencode\n- model: {}\n- phase: {phase}\n- session: {session}\n- duration-ms: {duration_ms}\n- tool-calls: {tool_calls}\n",
        signing_now(),
        decision.id.as_deref().unwrap_or(""),
        model.as_deref().unwrap_or("default"),
    );
    if let Some(cost) = cost {
        block.push_str(&format!("- cost: {cost:.4}\n"));
    }
    if let Some(user) = user {
        block.push_str(&format!(
            "- user: {}\n",
            user.replace(['\n', '\r'], " ").chars().take(300).collect::<String>()
        ));
    }
    block.push_str("\n#### Reply\n\n~~~text\n");
    block.push_str(&truncate(answer, MAX_REPLY_LOG_CHARS));
    block.push_str("\n~~~\n");
    decision_log::append(chapter, &block).map(|_| ())
}

fn append_chat_log(
    chapter: &Path,
    decision: &Decision,
    status: &str,
    session: &str,
    message: &str,
    reply: &str,
    run: &Arc<Mutex<Run>>,
) -> AppResult<()> {
    append_live_log(
        chapter,
        decision,
        "chat",
        status,
        session,
        Some(message),
        reply,
        run,
    )
}

fn build_refinement_prompt(
    chapter: &Path,
    deck: &PresentDeck,
    message: &str,
) -> AppResult<String> {
    let present = std::fs::read_to_string(chapter.join("present.qmd")).unwrap_or_default();
    let mut prompt = String::new();
    prompt.push_str("# NumTacStudio presentation refinement\n\n");
    if let Ok(block) = crate::mandates::prompt_block(chapter) {
        if !block.trim().is_empty() {
            prompt.push_str(&block);
            prompt.push_str("\n\n");
        }
    }
    prompt.push_str("## The scientist's present.qmd\n\n~~~markdown\n");
    prompt.push_str(&truncate(present.trim_end(), MAX_REFINE_CHARS / 4));
    prompt.push_str("\n~~~\n\n## Current generated deck\n\n### present-master.qmd\n\n~~~markdown\n");
    let mut budget = MAX_REFINE_CHARS;
    let master = truncate(deck.master.trim_end(), MAX_REFINE_CHARS / 4);
    budget = budget.saturating_sub(master.chars().count());
    prompt.push_str(&master);
    prompt.push_str("\n~~~\n\n");
    for slide in &deck.slides {
        if budget == 0 {
            break;
        }
        // The complete slide repeats the master template; show only the body so
        // the prompt spends its budget on content.
        let qmd = truncate(
            present::slide_body(slide.qmd.trim_end()),
            (budget / 4).min(MAX_REFINE_CHARS / 8),
        );
        budget = budget.saturating_sub(qmd.chars().count());
        prompt.push_str(&format!("### {}\n\n~~~markdown\n{}\n~~~\n\n", slide.file, qmd));
    }
    prompt.push_str("## The scientist's message\n\n");
    prompt.push_str(message.trim());
    prompt.push_str(
        "\n\n## What to return\n\n\
         - If the message asks for a change to the deck, return ONE JSON object with the same schema as the build: `title`, `master`, `slides`. No code fence, no commentary.\n\
         - If the message is a question or a comment, answer in prose, briefly. Do not return JSON.\n\
         - Do not write any file. The app writes the files from your JSON.\n\
         - Preserve the scientist's wording, numbers and claims. Never invent a result, citation or value.\n\
         - Each slide `qmd` starts with `## <slide title>` and is only the body: the app writes the complete standalone document by copying the master frontmatter into every slide. The master must include every slide exactly once with `{{< include present-slides-N.qmd >}}`.\n",
    );
    Ok(prompt)
}

fn present_permissions() -> Value {
    json!([
        { "action": "*", "resource": "*", "effect": "allow" },
        { "action": "edit", "resource": "*", "effect": "deny" },
        { "action": "write", "resource": "*", "effect": "deny" },
        { "action": "shell", "resource": "*", "effect": "deny" },
        { "action": "bash", "resource": "*", "effect": "deny" },
        { "action": "execute", "resource": "*", "effect": "deny" },
        { "action": "terminal", "resource": "*", "effect": "deny" },
        { "action": "task", "resource": "*", "effect": "deny" },
        { "action": "subagent", "resource": "*", "effect": "deny" },
        { "action": "browser", "resource": "*", "effect": "deny" },
        { "action": "shell_run", "resource": "*", "effect": "deny" },
        { "action": "webfetch", "resource": "*", "effect": "deny" },
        { "action": "websearch", "resource": "*", "effect": "deny" }
    ])
}

fn assistant_text(message: &Value) -> String {
    message
        .get("content")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| {
                    if part.get("type").and_then(Value::as_str) == Some("text") {
                        part.get("text").and_then(Value::as_str)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
                .trim()
                .to_string()
        })
        .unwrap_or_default()
}

fn assistant_reasoning(message: &Value) -> String {
    message
        .get("content")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| {
                    if part.get("type").and_then(Value::as_str) == Some("reasoning") {
                        part.get("text").and_then(Value::as_str)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
                .trim()
                .to_string()
        })
        .unwrap_or_default()
}

fn tool_calls_from_message(message: &Value) -> Vec<ToolCall> {
    let Some(parts) = message.get("content").and_then(Value::as_array) else {
        return Vec::new();
    };
    parts
        .iter()
        .filter_map(|part| {
            if part.get("type").and_then(Value::as_str) != Some("tool") {
                return None;
            }
            let tool = part
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("tool")
                .to_string();
            let state = part.get("state").unwrap_or(&Value::Null);
            let status = state
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("completed")
                .to_string();
            let input = summarize(state.get("input").unwrap_or(&Value::Null));
            let output = tool_content(state.get("content"));
            Some(ToolCall {
                tool,
                status,
                input,
                output,
            })
        })
        .collect()
}

fn tool_content(content: Option<&Value>) -> String {
    let Some(Value::Array(parts)) = content else {
        return String::new();
    };
    let text = parts
        .iter()
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    truncate(&text.replace(['\n', '\r'], " "), MAX_TOOL_SUMMARY_CHARS)
}

fn summarize(value: &Value) -> String {
    let text = match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Object(map) => {
            for key in ["path", "file", "command", "id", "query"] {
                if let Some(value) = map.get(key).and_then(Value::as_str) {
                    return truncate(&value.replace(['\n', '\r'], " "), MAX_TOOL_SUMMARY_CHARS);
                }
            }
            value.to_string()
        }
        other => other.to_string(),
    };
    truncate(&text.replace(['\n', '\r'], " "), MAX_TOOL_SUMMARY_CHARS)
}

fn truncate(text: &str, limit: usize) -> String {
    let mut short: String = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        short.push('…');
    }
    short
}

fn decision_timeout(decision: &Decision) -> Duration {
    let seconds = decision
        .parameters
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|value| value.get("timeout_seconds").and_then(Value::as_u64))
        .unwrap_or(300);
    Duration::from_secs(seconds.clamp(30, 1_800))
}

fn set_phase(run: &Arc<Mutex<Run>>, phase: &str) {
    if let Ok(mut guard) = run.lock() {
        if guard.phase != phase {
            guard.phase = phase.to_string();
            guard.push("phase", phase, "");
        }
    }
}

fn read_log(chapter: &Path) -> Vec<u8> {
    std::fs::read(chapter.join("decisions.qmd")).unwrap_or_default()
}

fn check_log(chapter: &Path, before: &[u8]) -> AppResult<()> {
    let after = read_log(chapter);
    if after != before {
        return Err(AppError::new(
            "logTampered",
            "the agent modified decisions.qmd during the run; refusing to append. Restore the log from version control before running again.",
        ));
    }
    Ok(())
}

fn canonical(chapter: &Path) -> AppResult<std::path::PathBuf> {
    chapter.canonicalize().map_err(|err| {
        AppError::new(
            "io",
            format!("cannot resolve {}: {err}", chapter.display()),
        )
    })
}

fn cancelled(message: &str) -> AppError {
    AppError::new("cancelled", message)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn signing_now() -> String {
    crate::signing::now_iso8601()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::present::PresentSlide;
    use std::path::PathBuf;

    fn chapter() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let chapter = dir.path().join("chapter-01");
        std::fs::create_dir_all(chapter.join("plots")).unwrap();
        std::fs::write(chapter.join("present.qmd"), "# Deck\n\n- one\n- two\n").unwrap();
        std::fs::write(chapter.join("decisions.qmd"), "").unwrap();
        (dir, chapter)
    }

    #[test]
    fn present_permissions_block_every_write_path() {
        let permissions = present_permissions();
        let list = permissions.as_array().unwrap();
        for action in [
            "edit",
            "write",
            "shell",
            "bash",
            "execute",
            "terminal",
            "shell_run",
            "webfetch",
            "websearch",
        ] {
            assert!(
                list.iter().any(|rule| {
                    rule["action"] == action && rule["effect"] == "deny"
                }),
                "{action} must be denied"
            );
        }
    }

    #[test]
    fn a_reasoning_delta_is_accumulated_without_flooding_events() {
        let run = Arc::new(Mutex::new(Run::new("chapter".to_string())));
        handle_sse_line(
            r#"data: {"type":"session.reasoning.delta","data":{"sessionID":"ses_1","delta":"hello "}}"#,
            "ses_1",
            &run,
        );
        handle_sse_line(
            r#"data: {"type":"session.reasoning.delta","data":{"sessionID":"ses_1","delta":"world"}}"#,
            "ses_1",
            &run,
        );
        let guard = run.lock().unwrap();
        assert_eq!(guard.reasoning, "hello world");
        assert!(guard.events.is_empty());
    }

    #[test]
    fn events_from_another_session_are_ignored() {
        let run = Arc::new(Mutex::new(Run::new("chapter".to_string())));
        handle_sse_line(
            r#"data: {"type":"session.text.delta","data":{"sessionID":"ses_other","delta":"nope"}}"#,
            "ses_1",
            &run,
        );
        assert!(run.lock().unwrap().text.is_empty());
    }

    #[test]
    fn an_interrupt_finishes_the_run() {
        let run = Arc::new(Mutex::new(Run::new("chapter".to_string())));
        {
            let mut guard = run.lock().unwrap();
            guard.begin("decision", "Thinking");
            guard.execution_started = true;
        }
        handle_sse_line(
            r#"data: {"type":"session.execution.interrupted","data":{"sessionID":"ses_1","reason":"user"}}"#,
            "ses_1",
            &run,
        );
        assert!(matches!(
            run.lock().unwrap().terminal,
            Some(Terminal::Interrupted)
        ));
    }

    #[test]
    fn the_last_assistant_message_with_text_is_the_answer() {
        let message = json!({
            "type": "assistant",
            "content": [
                { "type": "reasoning", "text": "think" },
                { "type": "text", "text": "{\"slides\": []}" }
            ]
        });
        assert_eq!(assistant_text(&message), "{\"slides\": []}");
        assert_eq!(assistant_reasoning(&message), "think");
    }

    #[test]
    fn tool_parts_become_tool_calls() {
        let message = json!({
            "content": [
                {
                    "type": "tool",
                    "name": "read",
                    "state": {
                        "status": "completed",
                        "input": { "path": "instruct.qmd" },
                        "content": [{ "type": "text", "text": "hello" }]
                    }
                }
            ]
        });
        let calls = tool_calls_from_message(&message);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].tool, "read");
        assert_eq!(calls[0].input, "instruct.qmd");
        assert_eq!(calls[0].output, "hello");
    }

    #[test]
    fn the_refinement_prompt_contains_the_deck_and_the_message() {
        let (_dir, chapter) = chapter();
        let deck = PresentDeck {
            title: "Deck".to_string(),
            master: "---\nformat: revealjs\n---\n".to_string(),
            master_path: String::new(),
            slides: vec![PresentSlide {
                file: "present-slides-1.qmd".to_string(),
                title: "One".to_string(),
                qmd: "---\nformat: revealjs\nembed-resources: false\n---\n\n## One\n\nbody"
                    .to_string(),
                render: true,
                preview: None,
            }],
            built_at_ms: 0,
            full: None,
        };
        let prompt = build_refinement_prompt(&chapter, &deck, "make slide 1 shorter").unwrap();
        assert!(prompt.contains("present-master.qmd"));
        assert!(prompt.contains("present-slides-1.qmd"));
        assert!(prompt.contains("## One\n\nbody"));
        assert!(
            !prompt.contains("embed-resources: false"),
            "the refinement prompt repeats the template in every slide"
        );
        assert!(prompt.contains("make slide 1 shorter"));
        assert!(prompt.contains("Do not write any file"));
    }

    #[test]
    fn a_log_change_is_detected() {
        let (_dir, chapter) = chapter();
        let before = read_log(&chapter);
        std::fs::write(chapter.join("decisions.qmd"), "tampered").unwrap();
        assert_eq!(
            check_log(&chapter, &before).unwrap_err().code,
            "logTampered"
        );
    }
}
