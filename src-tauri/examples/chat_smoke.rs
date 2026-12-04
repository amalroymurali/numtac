//! Manual smoke test for the chat bridge. Not part of `cargo test`.
//!
//! ```sh
//! cargo run --example chat_smoke -- /path/to/a/chapter ["message"]
//! ```

use std::path::Path;

use numtacstudio_lib::{agent_bridge, decision_log};

fn main() {
    let mut args = std::env::args().skip(1);
    let chapter = args
        .next()
        .expect("usage: chat_smoke <chapter-path> [message]");
    let message = args
        .next()
        .unwrap_or_else(|| "Reply with exactly: chat-ok".to_string());
    let chapter = Path::new(&chapter);

    let parameters = serde_json::json!({
        "agent": "opencode",
        "mode": "chat-readonly",
        "read_only": true,
        "task": message,
        "timeout_seconds": 300,
    })
    .to_string();

    let decision = decision_log::sign_new(
        chapter,
        "decision",
        &format!("Chat smoke: {message}"),
        &parameters,
    )
    .expect("sign the chat decision");

    let (run, session) =
        agent_bridge::chat(chapter, &decision, None, &message).expect("chat run");

    println!("session: {session}");
    println!("exit: {:?}", run.exit_code);
    println!("output: {:?}", run.output);
    println!("tool calls: {}", run.tool_calls.len());

    let history = agent_bridge::history(chapter).expect("chat history");
    println!(
        "history: {} turn(s), session {:?}",
        history.turns.len(),
        history.session_id
    );
    if let Some(turn) = history.turns.last() {
        println!("last user: {:?}", turn.user);
        println!("last reply: {:?}", turn.reply);
    }
}
