//! End-to-end smoke test for the agent bridge.
//!
//! Copies the demo chapter to a temp directory, signs a read-only decision and
//! runs the real `opencode` CLI against it, then prints what came back.
//!
//!   cargo run --example agent_smoke
//!
//! This spends a real model call. It is a manual check, not part of `cargo test`.

use std::path::PathBuf;

use numtacstudio_lib::agent_bridge;
use numtacstudio_lib::decision_log;

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("samples/demo-study/chapter-01");

    let temp = std::env::temp_dir().join(format!("numtac-agent-smoke-{}", std::process::id()));
    let chapter = temp.join("chapter-01");
    copy_dir(&root, &chapter).expect("copy the demo chapter");

    // Never touch the real signing key from a smoke test.
    let key = temp.join("signing.key");
    std::fs::write(&key, b"numtac-smoke-key-0123456789abcdef").unwrap();
    std::env::set_var("NUMTAC_SIGNING_KEY", &key);

    let task = "Read results.qmd and list the dump files it cites in its figure captions. \
                Do not modify any file. Reply with the list, one per line.";
    let parameters = serde_json::json!({
        "agent": "opencode",
        "task": task,
        "timeout_seconds": 300,
    })
    .to_string();

    let decision = decision_log::sign_new(&chapter, "decision", task, &parameters).expect("sign");
    println!(
        "decision {} signed, verified={}",
        decision.id.as_deref().unwrap_or("?"),
        decision.verified
    );

    let run = agent_bridge::run(&chapter, &decision, None).expect("agent run");
    println!(
        "agent={} exit={:?} duration={} ms timed_out={} cost={:?}",
        run.agent, run.exit_code, run.duration_ms, run.timed_out, run.cost
    );
    println!("tool calls: {}", run.tool_calls.len());
    for call in &run.tool_calls {
        println!("  {} [{}] {} → {}", call.tool, call.status, call.input, call.output);
    }
    println!("--- output ---\n{}", run.output.trim());
    if !run.stderr.trim().is_empty() {
        println!("--- stderr ---\n{}", run.stderr.trim());
    }

    // --- insertion mode: draft a paragraph at the end of instruct.qmd --------
    let instruct = std::fs::read_to_string(chapter.join("instruct.qmd")).unwrap();
    let marked = format!(
        "{}\n\n<!-- NUMTAC_INSERT -->\n",
        instruct.trim_end()
    );
    let instruction = "Add one short paragraph explaining that the study varies the friction Reynolds number.";
    let insert_parameters = serde_json::json!({
        "agent": "opencode",
        "mode": "insert",
        "stage": "instruct",
        "task": instruction,
        "timeout_seconds": 300,
    })
    .to_string();

    let insert_decision =
        decision_log::sign_new(&chapter, "decision", instruction, &insert_parameters).expect("sign insert");
    println!(
        "insert decision {} signed, verified={}",
        insert_decision.id.as_deref().unwrap_or("?"),
        insert_decision.verified
    );

    match agent_bridge::insert(&chapter, &insert_decision, "instruct", &marked) {
        Ok((run, insertion)) => {
            println!(
                "insert exit={:?} duration={} ms tools={}",
                run.exit_code,
                run.duration_ms,
                run.tool_calls.len()
            );
            println!("--- insertion ---\n{insertion}");
        }
        Err(err) => println!("insert failed: {}: {}", err.code, err.message),
    }

    let log = std::fs::read_to_string(chapter.join("workbench.qmd")).unwrap();
    println!("--- log tail ---");
    for line in log.lines().rev().take(12).collect::<Vec<_>>().iter().rev() {
        println!("{line}");
    }

    let _ = std::fs::remove_dir_all(&temp);
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}
