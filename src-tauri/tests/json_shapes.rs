//! The frontend reads these payloads by exact key name, so the serde shape is
//! part of the contract. `src/lib/api.ts` mirrors it.

use numtacstudio_lib::agent_bridge::{ChatTurn, ToolCall};
use numtacstudio_lib::fs_guard::StageFile;
use numtacstudio_lib::decision_log::{AppendResult, Decision, ExecutionEntry};
use numtacstudio_lib::present::{PresentDeck, PresentFullView, PresentSlide};

#[test]
fn stage_file_uses_camel_case_keys() {
    let file = StageFile {
        path: "/study/chapter-01/draft.qmd".into(),
        stage: "draft".into(),
        text: "hello".into(),
        bytes: 5,
        modified_at_ms: 1_700_000_000_000,
        fingerprint: "0123456789abcdef".into(),
    };

    let json = serde_json::to_value(&file).unwrap();
    for key in ["path", "stage", "text", "bytes", "modifiedAtMs", "fingerprint"] {
        assert!(json.get(key).is_some(), "missing {key} in {json}");
    }
    assert!(json.get("modified_at_ms").is_none());
}

#[test]
fn present_deck_uses_camel_case_keys() {
    let deck = PresentDeck {
        title: "A deck".into(),
        master: "---\nformat: revealjs\n---\n".into(),
        master_path: "/study/_site/chapter-01/present-master.qmd".into(),
        slides: vec![PresentSlide {
            file: "present-slides-1.qmd".into(),
            title: "One".into(),
            qmd: "## One\n".into(),
            render: true,
            preview: None,
        }],
        built_at_ms: 1_700_000_000_000,
        full: Some(PresentFullView {
            url: "/present/chapter-01/present-master.html".into(),
            built_at_ms: 1_700_000_000_001,
            stale: false,
        }),
    };

    let json = serde_json::to_value(&deck).unwrap();
    for key in ["title", "master", "masterPath", "slides", "builtAtMs", "full"] {
        assert!(json.get(key).is_some(), "missing {key} in {json}");
    }
    assert!(json.get("master_path").is_none());
    assert!(json["slides"][0].get("file").is_some());
    assert_eq!(json["slides"][0]["render"], true);
    assert!(json["slides"][0]["preview"].is_null());
    assert!(json["full"].get("builtAtMs").is_some());
    assert!(json["full"].get("url").is_some());
    assert_eq!(json["full"]["stale"], false);
}

#[test]
fn decision_uses_camel_case_keys() {
    let decision = Decision {
        kind: "decision".into(),
        id: Some("4f6c".into()),
        heading: "## Decision 2026-12-03T10:15:00Z [SIGNED]".into(),
        timestamp: Some("2026-12-03T10:15:00Z".into()),
        status: "SIGNED".into(),
        action: Some("run".into()),
        parameters: None,
        signature: Some("9f2a".into()),
        signed_by: Some("roymurali".into()),
        signed_at: Some("2026-12-03T10:16:12Z".into()),
        line: 3,
        raw: "…".into(),
        verified: true,
        history_count: 2,
    };

    let json = serde_json::to_value(&decision).unwrap();
    for key in [
        "id",
        "heading",
        "timestamp",
        "status",
        "action",
        "signature",
        "signedBy",
        "kind",
        "signedAt",
        "line",
        "raw",
        "verified",
        "historyCount",
    ] {
        assert!(json.get(key).is_some(), "missing {key} in {json}");
    }
    assert!(json.get("signed_by").is_none());
}

#[test]
fn append_result_uses_camel_case_keys() {
    let result = AppendResult {
        bytes_appended: 12,
        total_bytes: 400,
        fingerprint: "ab".into(),
        modified_at_ms: 1_700_000_000_000,
    };

    let json = serde_json::to_value(&result).unwrap();
    for key in ["bytesAppended", "totalBytes", "fingerprint", "modifiedAtMs"] {
        assert!(json.get(key).is_some(), "missing {key} in {json}");
    }
}

#[test]
fn chat_turn_uses_camel_case_keys() {
    let turn = ChatTurn {
        decision_id: "abc123".into(),
        session_id: "ses_test".into(),
        timestamp: "2026-12-04T12:00:00Z".into(),
        user: "How is the mesh?".into(),
        reply: "188.6 M nodes.".into(),
        tool_calls: vec![ToolCall {
            tool: "read".into(),
            status: "completed".into(),
            input: "instruct.qmd".into(),
            output: "42 lines".into(),
        }],
        status: "ok".into(),
        exit_code: Some(0),
        duration_ms: 1234,
        cost: Some(0.001),
    };

    let json = serde_json::to_value(&turn).unwrap();
    for key in [
        "decisionId",
        "sessionId",
        "timestamp",
        "user",
        "reply",
        "toolCalls",
        "status",
        "exitCode",
        "durationMs",
        "cost",
    ] {
        assert!(json.get(key).is_some(), "missing {key} in {json}");
    }
    for key in ["tool", "status", "input", "output"] {
        assert!(json["toolCalls"][0].get(key).is_some(), "missing tool call {key}");
    }
}

#[test]
fn execution_entry_uses_camel_case_keys() {
    let entry = ExecutionEntry {
        kind: "agent".into(),
        timestamp: "2026-12-04T12:00:00Z".into(),
        status: "ok".into(),
        decision_id: "abc123".into(),
        line: 12,
        agent: Some("opencode".into()),
        model: Some("default".into()),
        task: Some("Run the mesh study".into()),
        command: None,
        exit_code: Some(0),
        duration_ms: Some(1234),
        cost: Some(0.001),
        tool_calls: vec![ToolCall {
            tool: "read".into(),
            status: "completed".into(),
            input: "results.qmd".into(),
            output: "42 lines".into(),
        }],
        output: "The mesh is 188.6 M nodes.".into(),
        stderr: String::new(),
    };

    let json = serde_json::to_value(&entry).unwrap();
    for key in [
        "kind",
        "timestamp",
        "status",
        "decisionId",
        "line",
        "agent",
        "model",
        "task",
        "command",
        "exitCode",
        "durationMs",
        "cost",
        "toolCalls",
        "output",
        "stderr",
    ] {
        assert!(json.get(key).is_some(), "missing {key} in {json}");
    }
    for key in ["tool", "status", "input", "output"] {
        assert!(json["toolCalls"][0].get(key).is_some(), "missing tool call {key}");
    }
}
