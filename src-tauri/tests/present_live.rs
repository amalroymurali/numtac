//! Real-service smoke tests for the live Present console.
//!
//! These call the OpenCode background service and a real model, so they are
//! ignored by default. Run them manually when the Present console changes:
//!
//!   cargo test --test present_live -- --ignored --nocapture
//!
//! `cancels_a_live_present_build` interrupts the session after two seconds; it
//! is the end-to-end check for the Stop button.
//!
//! `builds_a_slow_real_chapter_without_cutting_the_stream` copies a real study
//! chapter to a temp directory. Point `NUMTAC_PRESENT_STUDY` at the study root
//! to run it; it is the regression test for the long-lived SSE stream:
//!
//!   NUMTAC_PRESENT_STUDY=/path/to/study \
//!     cargo test --test present_live builds_a_slow_real_chapter -- --ignored --nocapture

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use numtacstudio_lib::decision_log;
use numtacstudio_lib::present;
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

fn make_chapter_at(study: &Path, name: &str, title: &str, bullets: &[&str]) {
    let chapter = study.join(name);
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
    std::fs::write(chapter.join("instruct.qmd"), format!("# {title}\n")).unwrap();
    let mut present = format!("# {title}\n\n");
    for bullet in bullets {
        present.push_str(&format!("- {bullet}\n"));
    }
    std::fs::write(chapter.join("present.qmd"), present).unwrap();
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// Reproduces a real, slow chapter (the COLIBRI chapter02 is ~41 kB of
/// instruct.qmd and takes longer than 30 s). Set `NUMTAC_PRESENT_STUDY` to the
/// study root; the chapter is copied to a temp study so the original is never
/// touched.
#[tokio::test]
#[ignore = "calls the real OpenCode service and a real model"]
async fn builds_a_slow_real_chapter_without_cutting_the_stream() {
    let Ok(source) = std::env::var("NUMTAC_PRESENT_STUDY") else {
        return;
    };
    let source = PathBuf::from(source);
    let source_chapter = source.join("chapter02");
    if !source_chapter.is_dir() {
        eprintln!("skipping: {} is not a chapter02 directory", source_chapter.display());
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let study = dir.path();
    make_chapter_at(study, "chapter-01", "Chapter One", &["alpha", "beta"]);
    let chapter = study.join("chapter02");
    copy_dir(&source_chapter, &chapter);
    // Reproduce the study root project: without the generated site project,
    // Quarto scans chapter02/decisions.qmd and fails on its include directives.
    std::fs::write(
        study.join("_quarto.yml"),
        "project:\n  type: default\n  output-dir: _site\n  render:\n    - \"chapter*/*.qmd\"\n",
    )
    .unwrap();

    let decision = decision(&chapter, "Build the Present deck");
    let state = PresentLiveState::default();
    let started = std::time::Instant::now();
    let build = present_live::build(&state, &chapter, &decision)
        .await
        .expect("the slow live build failed");
    let elapsed = started.elapsed();

    let master = study.join("_site/chapter02/present-master.qmd");
    assert!(master.is_file(), "present-master.qmd was not written");
    let deck = build
        .deck
        .slides
        .iter()
        .map(|slide| slide.qmd.clone())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!build.deck.slides.is_empty(), "the model returned no slides");
    assert!(
        !deck.contains("alpha") && !deck.contains("beta") && !deck.contains("Chapter One"),
        "the model built the sibling chapter"
    );
    println!(
        "slow build: {} slides in {:.1}s; session {:?}",
        build.deck.slides.len(),
        elapsed.as_secs_f64(),
        state.view(&chapter).session_id
    );
    println!("deck starts: {}", deck.chars().take(200).collect::<String>());

    // The real slide preview must render through Quarto even though the
    // chapter's decisions.qmd contains include directives and the study root
    // has its own _quarto.yml.
    let preview =
        present::render_slide_preview(&chapter, 0).expect("the Quarto slide preview failed");
    let preview_html = std::fs::read_to_string(study.join("_site/chapter02/present-preview.html"))
        .expect("the preview HTML is missing");
    assert!(
        preview_html.contains("PPrime") || preview_html.contains("Introduction"),
        "the preview does not contain the selected slide"
    );
    assert!(
        !preview_html.contains("title-slide"),
        "the preview added a title slide"
    );
    println!("preview: {} (cached={})", preview.url, preview.cached);

    // Render-Full must also survive the parent project's chapter*/*.qmd scan.
    let parameters = serde_json::json!({
        "agent": "opencode",
        "mode": "present-full",
        "task": "Check the Present master and render the full deck",
        "timeout_seconds": 300,
    })
    .to_string();
    let full_decision = decision_log::sign_new(
        &chapter,
        "decision",
        "Render the full Present deck",
        &parameters,
    )
    .unwrap();
    let full = present::render_full(&chapter, &full_decision)
        .expect("the full Present render failed");
    assert!(
        study.join("_site/chapter02/present-master.html").is_file(),
        "the full deck HTML was not written"
    );
    println!("full: {} warning={:?}", full.url, full.warning);
}

#[tokio::test]
#[ignore = "calls the real OpenCode service and a real model"]
async fn builds_the_requested_chapter_not_a_sibling() {
    let dir = tempfile::tempdir().unwrap();
    let study = dir.path();
    make_chapter_at(
        study,
        "chapter-01",
        "Chapter One",
        &["alpha", "beta", "gamma"],
    );
    make_chapter_at(
        study,
        "chapter-02",
        "Chapter Two",
        &["delta", "epsilon", "zeta"],
    );

    let chapter = study.join("chapter-02");
    let decision = decision(&chapter, "Build the Present deck");
    let state = PresentLiveState::default();
    let build = present_live::build(&state, &chapter, &decision)
        .await
        .expect("the live build failed");

    let deck = build
        .deck
        .slides
        .iter()
        .map(|slide| slide.qmd.clone())
        .collect::<Vec<_>>()
        .join("\n");
    println!("--- chapter-02 deck ---\n{deck}\n---");
    assert!(
        deck.to_lowercase().contains("chapter two")
            || deck.contains("delta")
            || deck.contains("epsilon")
            || deck.contains("zeta"),
        "the model built a sibling chapter instead of chapter-02"
    );
    assert!(
        !deck.contains("alpha") && !deck.contains("beta") && !deck.contains("gamma"),
        "chapter-01 content leaked into the chapter-02 deck"
    );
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
