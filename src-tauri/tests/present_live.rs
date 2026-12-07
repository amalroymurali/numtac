//! Real-service smoke tests for the live Present console.
//!
//! These call the OpenCode background service and a real model, so they are
//! ignored by default. Run them manually when the Present console changes:
//!
//!   cargo test --test present_live -- --ignored --nocapture
//!
//! `cancels_a_live_present_build` interrupts the session after two seconds; it
//! is the end-to-end check for the Stop button.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use numtacstudio_lib::decision_log;
use numtacstudio_lib::present_live::{self, PresentLiveState};

fn make_chapter() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let chapter = dir.path().join("chapter-01");
    for folder in ["code", "data", "plots"] {
        std::fs::create_dir_all(chapter.join(folder)).unwrap();
    }
    for file in [
        "instruct.qmd",
        "decisions.qmd",
        "scratchpad.qmd",
        "results.qmd",
        "draft.qmd",
        "publish.qmd",
        "dashboard.html",
    ] {
        std::fs::write(chapter.join(file), "").unwrap();
    }
    std::fs::write(chapter.join("instruct.qmd"), "# Live chapter\n").unwrap();
    std::fs::write(
        chapter.join("present.qmd"),
        "# Live deck\n\n- why the baseline matters\n- the mean velocity profile\n- thank you\n",
    )
    .unwrap();
    (dir, chapter)
}

fn decision(chapter: &Path, task: &str) -> decision_log::Decision {
    let parameters = serde_json::json!({
        "agent": "opencode",
        "mode": "present",
        "task": task,
        "timeout_seconds": 300,
    })
    .to_string();
    decision_log::sign_new(chapter, "decision", task, &parameters).unwrap()
}

#[tokio::test]
#[ignore = "calls the real OpenCode service and a real model"]
async fn builds_a_present_deck_live() {
    let (_dir, chapter) = make_chapter();
    let decision = decision(&chapter, "Build the Present deck");
    let state = PresentLiveState::default();

    let build = present_live::build(&state, &chapter, &decision)
        .await
        .expect("the live build failed");

    assert!(
        !build.deck.slides.is_empty(),
        "the model returned no slides"
    );
    assert!(
        chapter
            .parent()
            .unwrap()
            .join("_site/chapter-01/present-master.qmd")
            .is_file(),
        "present-master.qmd was not written"
    );
    let view = state.view(&chapter);
    assert_eq!(view.status, "done");
    assert!(
        !view.reasoning.is_empty() || !view.events.is_empty(),
        "the console saw no reasoning or phases"
    );
    println!(
        "built {} slides; session {:?}",
        build.deck.slides.len(),
        view.session_id
    );
}

#[tokio::test]
#[ignore = "calls the real OpenCode service and a real model"]
async fn chats_with_the_present_session() {
    let (_dir, chapter) = make_chapter();
    let state = PresentLiveState::default();
    let build_decision = decision(&chapter, "Build the Present deck");
    present_live::build(&state, &chapter, &build_decision)
        .await
        .expect("the live build failed");

    let parameters = serde_json::json!({
        "agent": "opencode",
        "mode": "present-chat",
        "task": "Make the first slide shorter.",
        "timeout_seconds": 300,
    })
    .to_string();
    let chat_decision = decision_log::sign_new(
        &chapter,
        "decision",
        "Present chat: make the first slide shorter",
        &parameters,
    )
    .unwrap();
    let chat = present_live::chat(
        &state,
        &chapter,
        &chat_decision,
        "Make the first slide shorter.",
    )
    .await
    .expect("the live chat failed");

    assert!(!chat.reply.trim().is_empty(), "the model returned no reply");
    let view = state.view(&chapter);
    assert_eq!(view.status, "done");
    assert!(
        view.turns.iter().any(|turn| turn.role == "user"),
        "the user turn is missing"
    );
    println!(
        "chat updated the deck: {}; reply: {}",
        chat.deck.is_some(),
        chat.reply.chars().take(160).collect::<String>()
    );
}

#[tokio::test]
#[ignore = "calls the real OpenCode service and a real model"]
async fn cancels_a_live_present_build() {
    let (_dir, chapter) = make_chapter();
    let decision = decision(&chapter, "Build the Present deck");
    let state = Arc::new(PresentLiveState::default());

    let build_state = state.clone();
    let build_chapter = chapter.clone();
    let build = tokio::spawn(async move {
        present_live::build(&build_state, &build_chapter, &decision).await
    });

    tokio::time::sleep(Duration::from_secs(2)).await;
    let stopped = state.cancel(&chapter).await.expect("the cancel failed");
    assert!(stopped, "there was no active run to cancel");

    let result = build.await.expect("the build task panicked");
    let error = result.expect_err("a cancelled build must return an error");
    assert_eq!(error.code, "cancelled");
    let view = state.view(&chapter);
    assert_eq!(view.status, "cancelled");
    println!("cancelled after {} ms", view.elapsed_ms);
}
