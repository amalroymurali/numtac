//! Manual smoke test for the embedded OpenCode web proxy.
//!
//! Starts the proxy, checks the read-only guards against the real service, and
//! deletes the sessions it created. Not part of `cargo test`.
//!
//! ```sh
//! cargo run --example opencode_web_smoke
//! ```

use numtacstudio_lib::opencode_web::{self, OpenCodeWebState};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let state = OpenCodeWebState::default();
    let study = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the app directory")
        .join("samples/demo-study");
    let study = study.to_str().expect("a UTF-8 study path");
    let chat = opencode_web::chat_session(&state, "ScratchPad · proxy smoke", Some(study), true)
        .await
        .expect("start the proxy and create the chat");
    let proxy = format!(
        "{}/",
        chat.url.split("/server/").next().unwrap_or(&chat.url)
    );
    println!("proxy: {proxy}");
    println!("session: {}", chat.session_id);

    if std::env::args().any(|arg| arg == "--serve") {
        println!("chat: {}", chat.url);
        println!("serving for 1 hour; press Ctrl+C to stop");
        tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
        return;
    }

    let client = reqwest::Client::new();

    let html = client
        .get(&chat.url)
        .send()
        .await
        .expect("fetch the proxied HTML")
        .text()
        .await
        .expect("read the proxied HTML");
    assert!(
        html.contains("opencode.global.dat:server"),
        "the bootstrap script is missing"
    );
    println!("bootstrap: ok");

    let session: serde_json::Value = client
        .get(format!("{proxy}api/session/{}", chat.session_id))
        .send()
        .await
        .expect("read the scratch session")
        .json()
        .await
        .expect("parse the scratch session");
    assert_eq!(
        session
            .pointer("/data/location/directory")
            .and_then(|value| value.as_str()),
        Some(study),
        "the chat should be scoped to the study root"
    );
    println!("location: ok");

    let reply = opencode_web::last_reply(&state, &chat.session_id)
        .await
        .expect("read the newest reply");
    assert!(reply.is_none(), "a fresh chat should have no assistant text");
    println!("last reply: ok");

    // The web UI's create body asks for build; the proxy must rewrite it.
    let created = client
        .post(format!("{proxy}api/session"))
        .json(&serde_json::json!({
            "title": "ScratchPad · proxy smoke · child",
            "agent": "build"
        }))
        .send()
        .await
        .expect("create a child session");
    assert!(
        created.status().is_success(),
        "create returned {}",
        created.status()
    );
    let created: serde_json::Value = created.json().await.expect("read the child session");
    let child = created
        .pointer("/data/id")
        .and_then(|value| value.as_str())
        .expect("child id")
        .to_string();
    assert_eq!(
        created.pointer("/data/agent").and_then(|value| value.as_str()),
        Some("plan")
    );
    assert!(created
        .pointer("/data/permissions")
        .map(|value| value.to_string().contains("\"deny\""))
        .unwrap_or(false));
    println!("create guard: ok");

    // Switching to build through the proxy must land on plan.
    let switched = client
        .post(format!("{proxy}api/session/{child}/agent"))
        .json(&serde_json::json!({ "agent": "build" }))
        .send()
        .await
        .expect("switch the child agent");
    assert!(switched.status().is_success());
    let session: serde_json::Value = client
        .get(format!("{proxy}api/session/{child}"))
        .send()
        .await
        .expect("read the child session")
        .json()
        .await
        .expect("parse the child session");
    assert_eq!(
        session.pointer("/data/agent").and_then(|value| value.as_str()),
        Some("plan")
    );
    println!("agent guard: ok");

    // Direct write and shell endpoints are refused before they reach OpenCode.
    let write = client
        .post(format!("{proxy}api/experimental/fs/write"))
        .json(&serde_json::json!({}))
        .send()
        .await
        .expect("try the write endpoint");
    assert_eq!(write.status(), reqwest::StatusCode::FORBIDDEN);
    let shell = client
        .post(format!("{proxy}api/session/{child}/shell"))
        .json(&serde_json::json!({ "command": "touch /tmp/numtac-proxy-nope" }))
        .send()
        .await
        .expect("try the shell endpoint");
    assert_eq!(shell.status(), reqwest::StatusCode::FORBIDDEN);
    println!("write/shell guard: ok");

    // Clean up both sessions.
    let _ = client
        .delete(format!("{proxy}api/session/{child}"))
        .send()
        .await;
    let _ = client
        .delete(format!("{proxy}api/session/{}", chat.session_id))
        .send()
        .await;
    println!("cleanup: ok");
}
