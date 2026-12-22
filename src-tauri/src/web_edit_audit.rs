//! Audit blocks for direct writes made through the shared OpenCode pane.
//!
//! The pane can edit the five prose stage files, which bypasses the signed
//! decision path. Every such write appends one unsigned `[web edit]` block to
//! `decisions.qmd`, through [`crate::decision_log::append`], so the change is
//! traceable without becoming a decision.

use std::path::Path;

use serde::Serialize;

use crate::decision_log;
use crate::error::{AppError, AppResult};
use crate::fs_guard;
use crate::signing;

/// The prose stages the pane may write, and therefore must audit. Instructions
/// stays read-only for the session; Decisions is append-only and agent-denied.
pub const AUDITED_STAGES: [&str; 5] = [
    "scratchpad",
    "results",
    "draft",
    "publish",
    "present",
];

const MAX_EXCERPT_LINES: usize = 20;
const MAX_EXCERPT_CHARS: usize = 1200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffSummary {
    pub added: usize,
    pub removed: usize,
    pub first_change: Option<usize>,
    pub excerpt: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebEditAudit {
    pub block: String,
    pub fingerprint: String,
    /// Explicit conflicting assignments found in the written text, if any.
    pub conflicts: Vec<crate::mandates::ProseConflict>,
}

/// Splits on `\n` and drops the empty element a trailing newline would leave.
fn lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<&str> = text.split('\n').collect();
    if text.ends_with('\n') {
        out.pop();
    }
    out
}

/// Counts the changed region between the common prefix and the common suffix.
///
/// This is deliberately not an LCS diff: the audit needs honest line counts and
/// the first changed line, not a minimal edit script.
pub fn diff_summary(before: &str, after: &str) -> DiffSummary {
    let old = lines(before);
    let new = lines(after);

    let mut prefix = 0;
    while prefix < old.len() && prefix < new.len() && old[prefix] == new[prefix] {
        prefix += 1;
    }

    let mut suffix = 0;
    while suffix < old.len() - prefix
        && suffix < new.len() - prefix
        && old[old.len() - 1 - suffix] == new[new.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let removed = old.len() - prefix - suffix;
    let added = new.len() - prefix - suffix;

    if added == 0 && removed == 0 {
        return DiffSummary {
            added,
            removed,
            first_change: None,
            excerpt: String::new(),
            truncated: false,
        };
    }

    let changed = &new[prefix..new.len() - suffix];
    let (excerpt, truncated) = excerpt_of(changed, prefix);

    DiffSummary {
        added,
        removed,
        first_change: Some(prefix + 1),
        excerpt,
        truncated,
    }
}

/// Renders the changed lines with their 1-based numbers in `after`, capped at
/// 20 lines or 1 200 characters.
fn excerpt_of(changed: &[&str], prefix: usize) -> (String, bool) {
    let mut out = String::new();
    let mut taken = 0;
    let mut truncated = false;

    for (offset, line) in changed.iter().enumerate() {
        if taken == MAX_EXCERPT_LINES {
            truncated = true;
            break;
        }
        let rendered = format!("{}: {}", prefix + offset + 1, line);
        let separator = usize::from(taken > 0);
        if out.chars().count() + separator + rendered.chars().count() > MAX_EXCERPT_CHARS {
            truncated = true;
            break;
        }
        if taken > 0 {
            out.push('\n');
        }
        out.push_str(&rendered);
        taken += 1;
    }

    if truncated {
        out.push_str(" … (truncated)");
    }
    (out, truncated)
}

/// Builds the `[web edit]` block for one external write.
pub fn build_block(
    stage: &str,
    session: &str,
    before: &str,
    after: &str,
) -> AppResult<String> {
    let stage = stage.trim();
    if !AUDITED_STAGES.contains(&stage) {
        return Err(AppError::new(
            "badStage",
            format!("the shared pane may not write {stage:?}; it audits only the five prose stage files"),
        ));
    }

    let session = session.trim();
    if session.is_empty() {
        return Err(AppError::new(
            "badSession",
            "an edit with no OpenCode session cannot be audited",
        ));
    }

    if before == after {
        return Err(AppError::new("noChange", "the file did not change"));
    }

    let summary = diff_summary(before, after);

    Ok(format!(
        "### Agent {} [web edit]\n- stage: {stage}.qmd\n- session: {session}\n- profile: stage-write\n- lines: +{} -{}\n- first-change: {}\n- before-fingerprint: {}\n- after-fingerprint: {}\n- note: direct web UI edit, not a signed decision\n- attribution: the chapter's shared session; a manual edit on disk looks the same\n\n#### Changed lines\n\n~~~text\n{}\n~~~\n",
        signing::now_iso8601(),
        summary.added,
        summary.removed,
        summary
            .first_change
            .map(|n| n.to_string())
            .unwrap_or_else(|| "-".to_string()),
        fs_guard::fingerprint(before.as_bytes()),
        fs_guard::fingerprint(after.as_bytes()),
        summary.excerpt,
    ))
}

/// Appends the audit block for one external write and returns it.
pub fn audit_web_edit(
    chapter: &Path,
    stage: &str,
    session: &str,
    before: &str,
    after: &str,
) -> AppResult<WebEditAudit> {
    let block = build_block(stage, session, before, after)?;
    // Scan only the changed region so old conflicts already in the file do not
    // re-fire on an unrelated edit. Conflict line numbers stay 1-based in the
    // full file.
    let old = lines(before);
    let new = lines(after);
    let mut prefix = 0;
    while prefix < old.len() && prefix < new.len() && old[prefix] == new[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old.len() - prefix
        && suffix < new.len() - prefix
        && old[old.len() - 1 - suffix] == new[new.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let changed = if prefix < new.len() - suffix {
        new[prefix..new.len() - suffix].join("\n")
    } else {
        String::new()
    };
    let mut conflicts = crate::mandates::scan_text_conflicts(chapter, &changed).unwrap_or_default();
    for conflict in &mut conflicts {
        conflict.line += prefix;
    }
    let result = decision_log::append(chapter, &block)?;
    Ok(WebEditAudit {
        block,
        fingerprint: result.fingerprint,
        conflicts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_counts_the_changed_region() {
        let d = diff_summary("a\nb\nc\n", "a\nB\nc\n");
        assert_eq!((d.added, d.removed), (1, 1));
        assert_eq!(d.first_change, Some(2));
        assert_eq!(d.excerpt, "2: B");
        assert!(!d.truncated);
    }

    #[test]
    fn summary_handles_an_empty_before() {
        let d = diff_summary("", "x\ny\n");
        assert_eq!((d.added, d.removed), (2, 0));
        assert_eq!(d.first_change, Some(1));
    }

    #[test]
    fn summary_caps_the_excerpt() {
        let after: String = (1..=40).map(|n| format!("line {n}\n")).collect();
        let d = diff_summary("", &after);
        assert_eq!(d.excerpt.lines().count(), 20);
        assert!(d.excerpt.ends_with("… (truncated)"));
        assert!(d.truncated);
    }

    #[test]
    fn summary_reports_no_change_as_none() {
        let d = diff_summary("same\n", "same\n");
        assert_eq!((d.added, d.removed), (0, 0));
        assert_eq!(d.first_change, None);
    }

    #[test]
    fn block_has_the_documented_shape() {
        let block = build_block("draft", "ses_abc", "a\nb\n", "a\nB\n").unwrap();
        let first = block.lines().next().unwrap();
        assert!(first.starts_with("### Agent "), "{first}");
        assert!(first.ends_with(" [web edit]"), "{first}");
        assert!(block.contains("- stage: draft.qmd"));
        assert!(block.contains("- session: ses_abc"));
        assert!(block.contains("- profile: stage-write"));
        assert!(block.contains("- lines: +1 -1"));
        assert!(block.contains("- first-change: 2"));
        assert!(block.contains("- before-fingerprint: "));
        assert!(block.contains("- after-fingerprint: "));
        assert!(block.contains("- note: direct web UI edit, not a signed decision"));
        assert!(block.contains(
            "- attribution: the chapter's shared session; a manual edit on disk looks the same"
        ));
        assert!(block.contains("#### Changed lines"));
        assert!(block.contains("~~~text\n2: B\n~~~"));
    }

    #[test]
    fn block_rejects_a_stage_the_pane_may_not_write() {
        for stage in ["instruct", "decisions", "dashboard"] {
            let err = build_block(stage, "ses_abc", "a", "b").unwrap_err();
            assert_eq!(err.code, "badStage", "{stage}");
        }
    }

    #[test]
    fn block_rejects_an_unattributed_edit() {
        assert_eq!(
            build_block("draft", "  ", "a", "b").unwrap_err().code,
            "badSession"
        );
    }

    #[test]
    fn block_rejects_an_identical_text() {
        assert_eq!(
            build_block("draft", "ses_abc", "a\n", "a\n").unwrap_err().code,
            "noChange"
        );
    }

    fn valid_chapter(root: &std::path::Path) -> std::path::PathBuf {
        let chapter = root.join("chapter-01");
        for dir in crate::fs_guard::CHAPTER_DIRS {
            std::fs::create_dir_all(chapter.join(dir)).unwrap();
        }
        for file in crate::fs_guard::CHAPTER_FILES {
            std::fs::write(chapter.join(file), "# placeholder\n").unwrap();
        }
        chapter
    }

    #[test]
    fn audit_append_is_a_registered_chain() {
        // This is what keeps a live Execute run from reporting `logTampered`.
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path());
        let log = chapter.join("decisions.qmd");
        let before_fp = crate::fs_guard::fingerprint(&std::fs::read(&log).unwrap());

        audit_web_edit(&chapter, "draft", "ses_abc", "a\n", "b\n").unwrap();

        let after_fp = crate::fs_guard::fingerprint(&std::fs::read(&log).unwrap());
        assert!(crate::decision_log::is_appended_chain(
            &chapter, &before_fp, &after_fp
        ));
    }

    #[test]
    fn the_command_appends_exactly_one_block() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path());

        let out = crate::commands::audit_web_edit(
            chapter.display().to_string(),
            "draft".to_string(),
            "ses_abc".to_string(),
            "a\n".to_string(),
            "b\n".to_string(),
        )
        .unwrap();
        let log = std::fs::read_to_string(chapter.join("decisions.qmd")).unwrap();
        assert_eq!(log.matches("[web edit]").count(), 1);
        assert!(log.contains(out.block.trim()));
        assert_eq!(out.fingerprint, crate::fs_guard::fingerprint(log.as_bytes()));
    }

    #[test]
    fn audit_refuses_a_chapter_that_breaks_the_schema() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        std::fs::create_dir_all(&chapter).unwrap();
        std::fs::write(chapter.join("decisions.qmd"), "# Workbench\n").unwrap();
        assert_eq!(
            audit_web_edit(&chapter, "draft", "ses_abc", "a", "b")
                .unwrap_err()
                .code,
            "invalidChapter"
        );
    }
}
