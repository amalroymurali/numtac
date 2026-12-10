//! Live Agent-at-cursor insertions over the OpenCode session API.
//!
//! The CLI path in `agent_bridge` returns only the final text, so the popover
//! shows "Drafting…" and nothing else. This module drives an OpenCode session
//! directly, the way `present_live` does for Present:
//!
//!   * create a read-only `plan` session at the chapter directory;
//!   * subscribe to `/api/event` before sending the prompt;
//!   * accumulate `session.reasoning.delta` and `session.text.delta`;
//!   * interrupt the session on cancel.
//!
//! The buffer is never touched here: the caller inserts the cleaned text in one
//! transaction when the run finishes, so a Stop leaves the document exactly as
//! it was.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{json, Value};

use crate::agent_bridge;
use crate::error::{AppError, AppResult};
use crate::opencode_web;

const RUN_TIMEOUT: Duration = Duration::from_secs(900);

/// A snapshot of the live insertion for one chapter.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InsertView {
    pub chapter_path: String,
    /// `idle`, `running`, `done`, `cancelled` or `failed`.
    pub status: String,
    /// `Idle`, `Thinking`, `Writing`, `Done`, `Cancelled`, `Failed`.
    pub phase: String,
    pub session_id: Option<String>,
    pub elapsed_ms: u64,
    pub reasoning: String,
    pub text: String,
    /// The text the popover will insert once the run is `done`.
    pub cleaned: Option<String>,
    pub chars: usize,
    pub error: Option<String>,
    pub can_cancel: bool,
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
    started: Instant,
    reasoning: String,
    text: String,
    cleaned: Option<String>,
    error: Option<String>,
    cancel_requested: bool,
    terminal: Option<Terminal>,
}

impl Run {
    fn new(chapter: &Path) -> Self {
        Self {
            chapter_path: chapter.display().to_string(),
            status: "running".to_string(),
            phase: "Thinking".to_string(),
            session_id: None,
            started: Instant::now(),
            reasoning: String::new(),
            text: String::new(),
            cleaned: None,
            error: None,
            cancel_requested: false,
            terminal: None,
        }
    }

    fn view(&self) -> InsertView {
        InsertView {
            chapter_path: self.chapter_path.clone(),
            status: self.status.clone(),
            phase: self.phase.clone(),
            session_id: self.session_id.clone(),
            elapsed_ms: self.started.elapsed().as_millis() as u64,
            reasoning: self.reasoning.clone(),
            text: self.text.clone(),
            cleaned: self.cleaned.clone(),
            chars: self.text.chars().count(),
            error: self.error.clone(),
            can_cancel: self.status == "running",
        }
    }

    fn finish(&mut self, status: &str, phase: &str) {
        self.status = status.to_string();
        self.phase = phase.to_string();
        if status == "done" {
            self.cleaned = Some(agent_bridge::clean_insertion(&self.text));
        }
    }
}

/// One live insertion per chapter, shared with the Tauri command surface.
#[derive(Default)]
pub struct InsertState {
    runs: Mutex<HashMap<String, Arc<Mutex<Run>>>>,
}

impl InsertState {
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

    /// The current run, or an idle view when the chapter has none.
    pub fn view(&self, chapter: &Path) -> InsertView {
        let Some(run) = self.get(chapter) else {
            return InsertView {
                chapter_path: chapter.display().to_string(),
                status: "idle".to_string(),
                phase: "Idle".to_string(),
                session_id: None,
                elapsed_ms: 0,
                reasoning: String::new(),
                text: String::new(),
                cleaned: None,
                chars: 0,
                error: None,
                can_cancel: false,
            };
        };
        run.lock()
            .map(|guard| guard.view())
            .unwrap_or_else(|_| InsertView {
                chapter_path: chapter.display().to_string(),
                status: "failed".to_string(),
                phase: "Failed".to_string(),
                session_id: None,
                elapsed_ms: 0,
                reasoning: String::new(),
                text: String::new(),
                cleaned: None,
                chars: 0,
                error: Some("the insertion state is poisoned".to_string()),
                can_cancel: false,
            })
    }

    /// Starts a run and returns immediately; the popover polls [`view`].
    pub fn start(&self, chapter: &Path, instruction: &str) -> AppResult<InsertView> {
        if instruction.trim().is_empty() {
            return Err(AppError::new(
                "emptyTask",
                "write an instruction for the agent first",
            ));
        }
        let chapter = chapter.canonicalize().map_err(|err| {
            AppError::new("io", format!("cannot resolve {}: {err}", chapter.display()))
        })?;

        let key = Self::key(&chapter);
        let run = Arc::new(Mutex::new(Run::new(&chapter)));
        {
            let mut runs = self
                .runs
                .lock()
                .map_err(|_| AppError::new("insertState", "the insertion map is poisoned"))?;
            runs.insert(key, run.clone());
        }

        let instruction = instruction.trim().to_string();
        let spawned = run.clone();
        tauri::async_runtime::spawn(async move {
            drive(spawned, chapter, instruction).await;
        });

        let view = run
            .lock()
            .map_err(|_| AppError::new("insertState", "the insertion run is poisoned"))?
            .view();
        Ok(view)
    }

    /// Interrupts the run and records the cancellation.
    pub async fn cancel(&self, chapter: &Path) -> AppResult<bool> {
        let Some(run) = self.get(chapter) else {
            return Ok(false);
        };
        let (session, running) = {
            let mut guard = run
                .lock()
                .map_err(|_| AppError::new("insertState", "the insertion run is poisoned"))?;
            if guard.status != "running" {
                return Ok(false);
            }
            guard.cancel_requested = true;
            (guard.session_id.clone(), true)
        };
        if let Some(session) = session {
            if let Ok(api) = Api::connect().await {
                let _ = api.interrupt(&session).await;
            }
        }
        Ok(running)
    }
}

async fn drive(run: Arc<Mutex<Run>>, chapter: std::path::PathBuf, instruction: String) {
    let result = drive_inner(&run, &chapter, &instruction).await;
    if let Ok(mut guard) = run.lock() {
        match result {
            Ok(()) => {
                if guard.terminal.is_none() {
                    guard.terminal = Some(Terminal::Succeeded);
                }
            }
            Err(err) => {
                guard.error = Some(err.message.clone());
                if guard.terminal.is_none() {
                    guard.terminal = Some(Terminal::Failed(err.message));
                }
            }
        }
        match guard.terminal.clone() {
            Some(Terminal::Succeeded) => guard.finish("done", "Done"),
            Some(Terminal::Interrupted) => guard.finish("cancelled", "Cancelled"),
            Some(Terminal::TimedOut) => {
                guard.error = Some("the insertion timed out".to_string());
                guard.finish("failed", "Failed");
            }
            Some(Terminal::Failed(message)) => {
                guard.error = Some(message);
                guard.finish("failed", "Failed");
            }
            None => guard.finish("failed", "Failed"),
        }
    }
}

async fn drive_inner(
    run: &Arc<Mutex<Run>>,
    chapter: &Path,
    instruction: &str,
) -> AppResult<()> {
    let api = Api::connect().await?;
    let session = api.create_session(chapter, "Agent at cursor").await?;
    if let Ok(mut guard) = run.lock() {
        guard.session_id = Some(session.clone());
    }

    let response = api.events().await?;
    let reader = tokio::spawn(read_events(response, session.clone(), run.clone()));

    if let Err(err) = api.prompt(&session, instruction).await {
        reader.abort();
        return Err(err);
    }

    let terminal = wait_terminal(run, RUN_TIMEOUT).await?;
    reader.abort();

    match terminal {
        Terminal::Succeeded => Ok(()),
        Terminal::Interrupted => Err(AppError::new("cancelled", "the insertion was cancelled")),
        Terminal::TimedOut => {
            let _ = api.interrupt(&session).await;
            Err(AppError::new("insertTimeout", "the insertion timed out"))
        }
        Terminal::Failed(message) => Err(AppError::new("insertRun", message)),
    }
}

async fn wait_terminal(run: &Arc<Mutex<Run>>, timeout: Duration) -> AppResult<Terminal> {
    let deadline = Instant::now() + timeout;
    loop {
        {
            let guard = run
                .lock()
                .map_err(|_| AppError::new("insertState", "the insertion run is poisoned"))?;
            if let Some(terminal) = guard.terminal.clone() {
                return Ok(terminal);
            }
            if guard.cancel_requested {
                return Ok(Terminal::Interrupted);
            }
        }
        if Instant::now() > deadline {
            return Ok(Terminal::TimedOut);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn read_events(mut response: reqwest::Response, session_id: String, run: Arc<Mutex<Run>>) {
    let deadline = Instant::now() + RUN_TIMEOUT;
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
                    }
                }
                return;
            }
            Ok(Err(_)) => {
                if let Ok(mut guard) = run.lock() {
                    if guard.terminal.is_none() {
                        guard.terminal = Some(Terminal::Failed(
                            "the event stream stopped before the run finished".to_string(),
                        ));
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
        "session.reasoning.started" => guard.phase = "Thinking".to_string(),
        "session.reasoning.delta" => {
            if let Some(delta) = data.get("delta").and_then(Value::as_str) {
                guard.reasoning.push_str(delta);
            }
        }
        "session.text.started" => guard.phase = "Writing".to_string(),
        "session.text.delta" => {
            if let Some(delta) = data.get("delta").and_then(Value::as_str) {
                guard.text.push_str(delta);
                guard.phase = "Writing".to_string();
            }
        }
        "session.idle" => {
            if guard.terminal.is_none() {
                guard.terminal = Some(Terminal::Succeeded);
            }
        }
        "session.error" => {
            let message = data
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("the model reported an error")
                .to_string();
            guard.terminal = Some(Terminal::Failed(message));
        }
        _ => {}
    }
}

struct Api {
    base: String,
    password: String,
    client: reqwest::Client,
    events: reqwest::Client,
}

impl Api {
    async fn connect() -> AppResult<Self> {
        let (base, password) = opencode_web::discover().await?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|err| {
                AppError::new("insertApi", format!("cannot build the HTTP client: {err}"))
            })?;
        let events = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|err| {
                AppError::new("insertApi", format!("cannot build the event client: {err}"))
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
            "permissions": insert_permissions(),
        });
        let value = self
            .request(reqwest::Method::POST, "/api/session")
            .json(&body)
            .send()
            .await
            .map_err(|err| AppError::new("insertApi", format!("cannot create a session: {err}")))?
            .error_for_status()
            .map_err(|err| {
                AppError::new("insertApi", format!("OpenCode refused the session: {err}"))
            })?
            .json::<Value>()
            .await
            .map_err(|err| AppError::new("insertApi", format!("cannot read the session: {err}")))?;
        value
            .get("data")
            .unwrap_or(&value)
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| AppError::new("insertApi", "OpenCode returned a session without an id"))
    }

    async fn events(&self) -> AppResult<reqwest::Response> {
        let request = self
            .events
            .get(format!("{}/api/event", self.base))
            .basic_auth("opencode", Some(&self.password));
        let response = tokio::time::timeout(Duration::from_secs(15), request.send())
            .await
            .map_err(|_| AppError::new("insertApi", "timed out subscribing to events"))?
            .map_err(|err| AppError::new("insertApi", format!("cannot subscribe: {err}")))?;
        if !response.status().is_success() {
            return Err(AppError::new(
                "insertApi",
                format!("OpenCode refused the event stream ({})", response.status()),
            ));
        }
        Ok(response)
    }

    async fn prompt(&self, id: &str, text: &str) -> AppResult<()> {
        let response = self
            .request(reqwest::Method::POST, &format!("/api/session/{id}/prompt"))
            .json(&json!({ "text": text }))
            .send()
            .await
            .map_err(|err| AppError::new("insertApi", format!("cannot send the prompt: {err}")))?;
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(AppError::new(
                "insertApi",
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
                AppError::new("insertApi", format!("cannot interrupt the session: {err}"))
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
}

/// Text only: the plan agent must not write files, run commands or delegate.
fn insert_permissions() -> Value {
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
        { "action": "browser", "resource": "*", "effect": "deny" }
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> Arc<Mutex<Run>> {
        Arc::new(Mutex::new(Run::new(Path::new("/tmp/chapter-01"))))
    }

    #[test]
    fn deltas_accumulate_for_the_matching_session_only() {
        let run = run();
        handle_sse_line(
            r#"data: {"type":"session.reasoning.delta","data":{"sessionID":"ses_1","delta":"think "}}"#,
            "ses_1",
            &run,
        );
        handle_sse_line(
            r#"data: {"type":"session.text.delta","data":{"sessionID":"ses_1","delta":"hello "}}"#,
            "ses_1",
            &run,
        );
        handle_sse_line(
            r#"data: {"type":"session.text.delta","data":{"sessionID":"ses_other","delta":"nope"}}"#,
            "ses_1",
            &run,
        );
        handle_sse_line(
            r#"data: {"type":"session.text.delta","data":{"sessionID":"ses_1","delta":"world"}}"#,
            "ses_1",
            &run,
        );

        let guard = run.lock().unwrap();
        assert_eq!(guard.reasoning, "think ");
        assert_eq!(guard.text, "hello world");
        assert_eq!(guard.phase, "Writing");
        assert!(guard.terminal.is_none());
    }

    #[test]
    fn idle_marks_the_run_succeeded() {
        let run = run();
        handle_sse_line(
            r#"data: {"type":"session.idle","data":{"sessionID":"ses_1"}}"#,
            "ses_1",
            &run,
        );
        let terminal = {
            let guard = run.lock().unwrap();
            guard.terminal.clone()
        };
        assert!(matches!(terminal, Some(Terminal::Succeeded)));
    }

    #[test]
    fn a_session_error_fails_the_run() {
        let run = run();
        handle_sse_line(
            r#"data: {"type":"session.error","data":{"sessionID":"ses_1","message":"boom"}}"#,
            "ses_1",
            &run,
        );
        let terminal = {
            let guard = run.lock().unwrap();
            guard.terminal.clone()
        };
        match terminal {
            Some(Terminal::Failed(message)) => assert_eq!(message, "boom"),
            other => panic!("expected a failure, got {other:?}"),
        }
    }

    #[test]
    fn finishing_cleans_the_text_and_reports_it() {
        let run = run();
        {
            let mut guard = run.lock().unwrap();
            guard.text = "```markdown\n# Title\nbody\n```".to_string();
            guard.finish("done", "Done");
        }
        let view = {
            let guard = run.lock().unwrap();
            guard.view()
        };
        assert_eq!(view.status, "done");
        assert_eq!(view.cleaned.as_deref(), Some("# Title\nbody"));
        assert_eq!(view.chars, 28);
        assert!(!view.can_cancel);
    }

    #[test]
    fn an_idle_chapter_has_an_idle_view() {
        let state = InsertState::default();
        let view = state.view(Path::new("/tmp/not-a-chapter"));
        assert_eq!(view.status, "idle");
        assert_eq!(view.phase, "Idle");
        assert_eq!(view.chars, 0);
    }

    #[test]
    fn start_refuses_an_empty_instruction() {
        let state = InsertState::default();
        let err = state.start(Path::new("/tmp"), "   ").unwrap_err();
        assert_eq!(err.code, "emptyTask");
    }
}
