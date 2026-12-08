//! Real OpenCode round-trip for the live Execute console.
//!
//! This test is ignored because it starts the real model and costs tokens.
//! Run it by hand after changing the streaming path:
//!
//!   cargo test --test agent_live -- --ignored --nocapture
//!
//! It builds a throw-away chapter under the system temp directory, signs a
//! build decision, waits for the live run, then sends one chat follow-up to the
//! same session. Nothing outside the temp directory is touched.

use std::path::{Path, PathBuf};
use std::sync::Once;
use std::time::{Duration, Instant};

use numtacstudio_lib::agent_live::AgentLiveState;
use numtacstudio_lib::decision_log;

fn with_test_key() {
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

fn chapter(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "numtac-agent-live-{}-{label}",
        std::process::id()
    ));
    let chapter = root.join("chapter-01");
    std::fs::create_dir_all(chapter.join("code")).unwrap();
    std::fs::create_dir_all(chapter.join("data")).unwrap();
    std::fs::create_dir_all(chapter.join("plots")).unwrap();
    for file in [
        "instruct.qmd",
        "decisions.qmd",
        "scratchpad.qmd",
        "results.qmd",
        "draft.qmd",
        "publish.qmd",
        "present.qmd",
    ] {
        std::fs::write(
            chapter.join(file),
            format!("# {file}\n\nThrow-away chapter for the live-agent test.\n"),
        )
        .unwrap();
    }
    std::fs::write(
        chapter.join("dashboard.html"),
        "<!doctype html><title>test</title>\n",
    )
    .unwrap();
    chapter
}

fn wait_for_terminal(state: &AgentLiveState, chapter: &Path) -> numtacstudio_lib::agent_live::AgentRunView {
    let deadline = Instant::now() + Duration::from_secs(300);
    loop {
        let view = state.view(chapter);
        if view.status != "running" {
            return view;
        }
        assert!(
            Instant::now() < deadline,
            "the live run did not finish within five minutes; last phase: {}",
            view.phase
        );
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[test]
#[ignore = "starts the real OpenCode model and costs tokens"]
fn the_live_prompt_carries_instruct_qmd() {
    with_test_key();
    let chapter = chapter("instruct");
    std::fs::write(
        chapter.join("instruct.qmd"),
        "# Instructions\n\nSecret marker: ORBITAL-FLAMINGO-42\n\nThis sentence exists only in instruct.qmd.\n",
    )
    .unwrap();

    let parameters = serde_json::json!({
        "agent": "opencode",
        "task": "What is the value after 'Secret marker:' in instruct.qmd? Reply with exactly that value and nothing else.",
        "timeout_seconds": 300,
    })
    .to_string();
    let decision =
        decision_log::sign_new(&chapter, "decision", "Live instruct.qmd test", &parameters)
            .unwrap();

    let state = AgentLiveState::default();
    numtacstudio_lib::agent_live::start(&state, &chapter, vec![decision]).unwrap();

    let view = wait_for_terminal(&state, &chapter);
    println!(
        "instruct: status={} text={:?} tools={}",
        view.status, view.text, view.tool_calls.len()
    );
    assert_eq!(view.status, "done", "error: {:?}", view.error);
    assert!(
        view.text.to_ascii_uppercase().contains("ORBITAL-FLAMINGO-42"),
        "the model did not receive instruct.qmd: {:?}",
        view.text
    );
    assert!(
        view.brief
            .iter()
            .any(|item| item.file == "instruct.qmd" && item.bytes > 0),
        "the console's brief inventory does not list instruct.qmd"
    );
}

#[test]
#[ignore = "starts the real OpenCode CLI"]
fn continues_the_queue_after_a_failed_decision() {
    with_test_key();
    let chapter = chapter("continue");
    let bad_parameters = serde_json::json!({
        "agent": "opencode",
        "model": "no-such-provider/no-such-model",
        "task": "Say hello.",
    })
    .to_string();
    let bad =
        decision_log::sign_new(&chapter, "decision", "Queue failure test", &bad_parameters)
            .unwrap();
    let good_parameters = serde_json::json!({
        "agent": "opencode",
        "task": "Reply with exactly: second-ok. Do not write any file.",
    })
    .to_string();
    let good =
        decision_log::sign_new(&chapter, "decision", "Queue success test", &good_parameters)
            .unwrap();

    let state = AgentLiveState::default();
    numtacstudio_lib::agent_live::start(&state, &chapter, vec![bad, good]).unwrap();

    let view = wait_for_terminal(&state, &chapter);
    println!(
        "continue: status={} done={}/{} queue={:?} text={:?} error={:?}",
        view.status,
        view.queue_done,
        view.queue_total,
        view.queue
            .iter()
            .map(|item| (item.id.clone(), item.status.clone()))
            .collect::<Vec<_>>(),
        view.text,
        view.error
    );
    assert_eq!(view.status, "failed");
    assert_eq!(view.queue_done, 2);
    assert_eq!(view.queue_total, 2);
    assert_eq!(view.queue[0].status, "failed");
    assert_eq!(view.queue[1].status, "done");
    assert!(
        view.error
            .as_deref()
            .unwrap_or_default()
            .contains("1 decision(s) failed"),
        "the summary is missing: {:?}",
        view.error
    );
    assert!(
        view.text.to_ascii_uppercase().contains("SECOND-OK"),
        "the second decision did not run: {:?}",
        view.text
    );
}

#[test]
#[ignore = "starts the real OpenCode CLI"]
fn surfaces_a_model_error_to_the_console() {
    with_test_key();
    let chapter = chapter("failure");
    let parameters = serde_json::json!({
        "agent": "opencode",
        "model": "no-such-provider/no-such-model",
        "task": "Say hello.",
        "timeout_seconds": 60,
    })
    .to_string();
    let decision =
        decision_log::sign_new(&chapter, "decision", "Live execute failure test", &parameters)
            .unwrap();

    let state = AgentLiveState::default();
    let first = numtacstudio_lib::agent_live::start(
        &state,
        &chapter,
        vec![decision],
    )
    .unwrap();
    assert_eq!(first.status, "running");

    let view = wait_for_terminal(&state, &chapter);
    println!(
        "failure: status={} phase={} error={:?} events={}",
        view.status,
        view.phase,
        view.error,
        view.events.len()
    );
    assert_eq!(view.status, "failed");
    let error = view.error.unwrap_or_default();
    assert!(
        error.contains("Model unavailable") || error.contains("no-such-provider"),
        "the model error did not reach the console: {error}"
    );
    assert!(
        view.events.iter().any(|event| event.kind == "error"),
        "the error event is missing"
    );
}

#[test]
#[ignore = "starts the real OpenCode model and costs tokens"]
fn records_the_executed_code_in_the_scratchpad() {
    with_test_key();
    let chapter = chapter("scratchpad");
    std::fs::write(
        chapter.join("scratchpad.qmd"),
        "# ScratchPad\n\n## Azimuthal averaging\n\nNothing implemented yet.\n",
    )
    .unwrap();

    let parameters = serde_json::json!({
        "agent": "opencode",
        "task": "Create `code/azimuth.py` with a function `azimuthal_mean(field)` that returns the mean over axis 0. Run it on [[1, 2], [3, 4]] and print the result. Then, following the numtac-scratchpad skill, add a `#### Progress` entry under the `## Azimuthal averaging` section of `scratchpad.qmd` that quotes the actual function in a fenced python block and gives the file path and the command you ran. Do not edit any other stage file.",
        "timeout_seconds": 300,
    })
    .to_string();
    let decision = decision_log::sign_new(
        &chapter,
        "decision",
        "Live ScratchPad progress test",
        &parameters,
    )
    .unwrap();

    let state = AgentLiveState::default();
    numtacstudio_lib::agent_live::start(&state, &chapter, vec![decision]).unwrap();

    let view = wait_for_terminal(&state, &chapter);
    println!(
        "scratchpad: status={} tools={} text={:?}",
        view.status,
        view.tool_calls.len(),
        view.text
    );
    assert_eq!(view.status, "done", "error: {:?}", view.error);

    let scratchpad = std::fs::read_to_string(chapter.join("scratchpad.qmd")).unwrap();
    println!("scratchpad.qmd:\n{scratchpad}");
    assert!(
        scratchpad.contains("#### Progress"),
        "no progress subsection was added:\n{}",
        scratchpad
    );
    assert!(
        scratchpad.contains("```python") && scratchpad.contains("def azimuthal_mean"),
        "the actual function was not quoted:\n{}",
        scratchpad
    );
    assert!(
        scratchpad.contains("code/azimuth.py"),
        "the snippet does not name its file:\n{}",
        scratchpad
    );
    assert!(
        chapter.join("code/azimuth.py").is_file(),
        "the code file was not written"
    );
}

#[test]
#[ignore = "starts the real OpenCode model and costs tokens"]
fn runs_a_build_decision_and_a_chat_follow_up_live() {
    with_test_key();
    let chapter = chapter("build");
    let parameters = serde_json::json!({
        "agent": "opencode",
        "task": "Reply with exactly: live-ok. Do not write any file.",
        "timeout_seconds": 300,
    })
    .to_string();
    let decision =
        decision_log::sign_new(&chapter, "decision", "Live execute smoke test", &parameters)
            .unwrap();

    let state = AgentLiveState::default();
    let first = numtacstudio_lib::agent_live::start(
        &state,
        &chapter,
        vec![decision.clone()],
    )
    .unwrap();
    assert_eq!(first.status, "running");
    assert_eq!(first.queue.len(), 1);

    let view = wait_for_terminal(&state, &chapter);
    println!(
        "build: status={} phase={} session={:?} events={} tools={} text={:?}",
        view.status,
        view.phase,
        view.session_id,
        view.events.len(),
        view.tool_calls.len(),
        view.text
    );
    assert_eq!(view.status, "done", "error: {:?}", view.error);
    assert!(view.session_id.is_some(), "the run did not report a session");
    assert!(
        view.reasoning.len() + view.text.len() > 0,
        "no reasoning or text streamed"
    );
    assert_eq!(view.queue_done, 1);

    let session = view.session_id.clone().unwrap();
    let chat_parameters = serde_json::json!({
        "agent": "opencode",
        "mode": "agent-chat",
        "session": session,
        "task": "Reply with exactly: pong. Do not write any file.",
        "timeout_seconds": 300,
    })
    .to_string();
    let chat = decision_log::sign_new(
        &chapter,
        "decision",
        "Live execute chat smoke test",
        &chat_parameters,
    )
    .unwrap();

    let started = numtacstudio_lib::agent_live::start_chat(
        &state,
        &chapter,
        &chat,
        "Reply with exactly: pong. Do not write any file.",
    )
    .unwrap();
    assert_eq!(started.status, "running");

    let chat_view = wait_for_terminal(&state, &chapter);
    println!(
        "chat: status={} phase={} turns={} text={:?}",
        chat_view.status,
        chat_view.phase,
        chat_view.turns.len(),
        chat_view.text
    );
    assert_eq!(chat_view.status, "done", "error: {:?}", chat_view.error);
    assert!(
        chat_view
            .turns
            .iter()
            .any(|turn| turn.role == "assistant" && turn.kind == "chat"),
        "the assistant chat turn is missing"
    );
}
