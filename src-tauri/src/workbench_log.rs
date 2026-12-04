//! `workbench_log` — the append-only audit log.
//!
//! Instruction Set §1.2: `workbench.qmd` is an immutable audit log. Past entries
//! may never be deleted, rewritten or reordered; the only legal write is an
//! atomic append at the end of the file, and this module is the only writer.
//!
//! §6 defines the decision block format. Phase 2 parses and displays those
//! blocks; signing arrives in phase 4.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::UNIX_EPOCH;

use serde::Serialize;

use crate::error::{AppError, AppResult};
use crate::fs_guard::{self, WORKBENCH_FILE};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub id: Option<String>,
    /// The full heading line, e.g. `## Decision 2026-12-03T10:15:00Z [SIGNED]`.
    pub heading: String,
    pub timestamp: Option<String>,
    /// Status from the heading brackets; `UNMARKED` when absent.
    pub status: String,
    pub action: Option<String>,
    pub parameters: Option<String>,
    pub signature: Option<String>,
    pub signed_by: Option<String>,
    pub signed_at: Option<String>,
    /// 1-based line of the heading, for jump-to-source in later phases.
    pub line: usize,
    pub raw: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppendResult {
    pub bytes_appended: usize,
    pub total_bytes: u64,
    pub fingerprint: String,
    pub modified_at_ms: u64,
}

/// Parses every `## Decision …` block in a workbench log.
///
/// Tolerant by design: unknown keys are ignored, missing keys stay `None`, and a
/// malformed block never hides the blocks around it.
pub fn parse_decisions(text: &str) -> Vec<Decision> {
    let lines: Vec<&str> = text.lines().collect();
    let mut decisions = Vec::new();
    let mut index = 0;

    while index < lines.len() {
        let Some(rest) = lines[index].strip_prefix("## Decision ") else {
            index += 1;
            continue;
        };

        let (timestamp, status) = split_status(rest);
        let mut decision = Decision {
            id: None,
            heading: lines[index].trim().to_string(),
            timestamp,
            status,
            action: None,
            parameters: None,
            signature: None,
            signed_by: None,
            signed_at: None,
            line: index + 1,
            raw: String::new(),
        };

        let mut cursor = index + 1;
        while cursor < lines.len() {
            let Some(body) = lines[cursor].strip_prefix("- ") else {
                break;
            };
            if let Some((key, value)) = body.split_once(':') {
                let value = value.trim().to_string();
                match key.trim() {
                    "id" => decision.id = Some(value),
                    "action" => decision.action = Some(value),
                    "parameters" => decision.parameters = Some(value),
                    "signature" => decision.signature = Some(value),
                    "signed-by" => decision.signed_by = Some(value),
                    "signed-at" => decision.signed_at = Some(value),
                    _ => {}
                }
            }
            cursor += 1;
        }

        decision.raw = lines[index..cursor].join("\n");
        decisions.push(decision);
        index = cursor;
    }

    decisions
}

fn split_status(rest: &str) -> (Option<String>, String) {
    let trimmed = rest.trim();
    if trimmed.ends_with(']') {
        if let Some(open) = trimmed.rfind('[') {
            let status = trimmed[open + 1..trimmed.len() - 1].trim().to_string();
            let timestamp = trimmed[..open].trim().to_string();
            return (
                if timestamp.is_empty() {
                    None
                } else {
                    Some(timestamp)
                },
                if status.is_empty() {
                    "UNMARKED".to_string()
                } else {
                    status
                },
            );
        }
    }
    (
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        },
        "UNMARKED".to_string(),
    )
}

/// Reads the decisions of a chapter's workbench log.
pub fn list_decisions(chapter: &Path) -> AppResult<Vec<Decision>> {
    let file = fs_guard::read_stage_file(chapter, "workbench")?;
    Ok(parse_decisions(&file.text))
}

/// Appends one entry at the very end of `workbench.qmd`.
///
/// The file is opened in append mode, so the kernel cannot place the write
/// anywhere but the end. After the write, the whole file is read back and the
/// original prefix is compared byte for byte with what was there before: if a
/// single earlier byte moved, the append is reported as a failure.
pub fn append(chapter: &Path, markdown: &str) -> AppResult<AppendResult> {
    let body = markdown.trim();
    if body.is_empty() {
        return Err(AppError::new("emptyEntry", "nothing to append"));
    }

    if !chapter.is_dir() {
        return Err(AppError::new(
            "notADirectory",
            format!("chapter is not a folder: {}", chapter.display()),
        ));
    }

    let chapter = chapter.canonicalize().map_err(|err| {
        AppError::new("io", format!("cannot resolve {}: {err}", chapter.display()))
    })?;

    if let Err(violations) = fs_guard::validate_chapter_schema(&chapter) {
        return Err(AppError::new(
            "invalidChapter",
            format!(
                "refusing to write into a chapter that violates the closed schema ({} violation(s))",
                violations.len()
            ),
        ));
    }

    let path = chapter.join(WORKBENCH_FILE);
    let before = fs::read(&path)
        .map_err(|err| AppError::new("notFound", format!("cannot read {}: {err}", path.display())))?;
    let before_text = std::str::from_utf8(&before).map_err(|_| {
        AppError::new("notUtf8", format!("{} is not valid UTF-8", path.display()))
    })?;

    let separator = if before_text.is_empty() {
        ""
    } else if before_text.ends_with("\n\n") {
        ""
    } else if before_text.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let payload = format!("{separator}{body}\n");

    let mut handle = OpenOptions::new().append(true).open(&path).map_err(|err| {
        AppError::new("io", format!("cannot open {} for append: {err}", path.display()))
    })?;
    handle.write_all(payload.as_bytes()).map_err(|err| {
        AppError::new("io", format!("cannot append to {}: {err}", path.display()))
    })?;
    handle.sync_all().map_err(|err| {
        AppError::new("io", format!("cannot flush {}: {err}", path.display()))
    })?;
    drop(handle);

    let after = fs::read(&path)
        .map_err(|err| AppError::new("io", format!("cannot read back {}: {err}", path.display())))?;

    if after.len() != before.len() + payload.len() || !after.starts_with(&before) {
        return Err(AppError::new(
            "appendOnly",
            "the append changed bytes before the previous end of file; the log is not append-only",
        ));
    }

    Ok(AppendResult {
        bytes_appended: payload.len(),
        total_bytes: after.len() as u64,
        fingerprint: fs_guard::fingerprint(&after),
        modified_at_ms: fs::metadata(&path)
            .ok()
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|elapsed| elapsed.as_millis() as u64)
            .unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: &str = "## Decision 2026-12-03T10:15:00Z [SIGNED]\n\
- id: 4f6c1a2b\n\
- action: Run the convergence sweep\n\
- parameters: {\"meshes\": [1, 2, 3]}\n\
- signature: 9f2a7c\n\
- signed-by: roymurali\n\
- signed-at: 2026-12-03T10:16:12Z";

    fn chapter(root: &Path) -> std::path::PathBuf {
        let chapter = root.join("chapter-01");
        fs::create_dir_all(chapter.join("code")).unwrap();
        fs::create_dir_all(chapter.join("data")).unwrap();
        fs::create_dir_all(chapter.join("plots")).unwrap();
        for file in fs_guard::CHAPTER_FILES {
            fs::write(chapter.join(file), "# placeholder\n").unwrap();
        }
        chapter
    }

    #[test]
    fn parses_a_signed_decision() {
        let decisions = parse_decisions(BLOCK);
        assert_eq!(decisions.len(), 1);
        let decision = &decisions[0];
        assert_eq!(decision.status, "SIGNED");
        assert_eq!(decision.timestamp.as_deref(), Some("2026-12-03T10:15:00Z"));
        assert_eq!(decision.id.as_deref(), Some("4f6c1a2b"));
        assert_eq!(decision.action.as_deref(), Some("Run the convergence sweep"));
        assert_eq!(decision.parameters.as_deref(), Some("{\"meshes\": [1, 2, 3]}"));
        assert_eq!(decision.signature.as_deref(), Some("9f2a7c"));
        assert_eq!(decision.signed_by.as_deref(), Some("roymurali"));
        assert_eq!(decision.line, 1);
    }

    #[test]
    fn parses_several_blocks_and_tolerates_malformed_ones() {
        let text = format!(
            "# Workbench\n\n{BLOCK}\n\n## Decision 2026-12-04T09:00:00Z [REJECTED]\n- id: b\n\nSome prose.\n\n{BLOCK}\n"
        );
        let decisions = parse_decisions(&text);
        assert_eq!(decisions.len(), 3);
        assert_eq!(decisions[1].status, "REJECTED");
        assert_eq!(decisions[1].action, None);
        assert_eq!(decisions[2].line, 16);
    }

    #[test]
    fn unmarked_heading_gets_a_default_status() {
        let decisions = parse_decisions("## Decision 2026-12-05T00:00:00Z\n- id: x\n");
        assert_eq!(decisions[0].status, "UNMARKED");
    }

    #[test]
    fn appends_without_touching_the_prefix() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let original = "# Workbench\n\nfirst entry\n";
        fs::write(chapter.join(WORKBENCH_FILE), original).unwrap();

        let result = append(&chapter, "## Note\nsecond entry").unwrap();
        assert!(result.bytes_appended > 0);

        let after = fs::read_to_string(chapter.join(WORKBENCH_FILE)).unwrap();
        assert!(after.starts_with(original), "prefix changed: {after:?}");
        assert_eq!(after, format!("{original}\n## Note\nsecond entry\n"));
    }

    #[test]
    fn separator_depends_on_how_the_file_ends() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());

        fs::write(chapter.join(WORKBENCH_FILE), "").unwrap();
        append(&chapter, "a").unwrap();
        assert_eq!(fs::read_to_string(chapter.join(WORKBENCH_FILE)).unwrap(), "a\n");

        fs::write(chapter.join(WORKBENCH_FILE), "x").unwrap();
        append(&chapter, "b").unwrap();
        assert_eq!(fs::read_to_string(chapter.join(WORKBENCH_FILE)).unwrap(), "x\n\nb\n");

        fs::write(chapter.join(WORKBENCH_FILE), "x\n").unwrap();
        append(&chapter, "c").unwrap();
        assert_eq!(fs::read_to_string(chapter.join(WORKBENCH_FILE)).unwrap(), "x\n\nc\n");

        fs::write(chapter.join(WORKBENCH_FILE), "x\n\n").unwrap();
        append(&chapter, "d").unwrap();
        assert_eq!(fs::read_to_string(chapter.join(WORKBENCH_FILE)).unwrap(), "x\n\nd\n");
    }

    #[test]
    fn refuses_empty_entries_and_chapters_without_a_log() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        assert_eq!(append(&chapter, "   \n ").unwrap_err().code, "emptyEntry");

        // A chapter without its log is invalid, so the write is refused before
        // the file is even opened.
        fs::remove_file(chapter.join(WORKBENCH_FILE)).unwrap();
        assert_eq!(append(&chapter, "note").unwrap_err().code, "invalidChapter");
    }

    #[test]
    fn appends_are_visible_to_the_parser() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        fs::write(chapter.join(WORKBENCH_FILE), "# Workbench\n").unwrap();

        append(&chapter, BLOCK).unwrap();
        let decisions = list_decisions(&chapter).unwrap();
        assert_eq!(decisions.len(), 1);
        assert_eq!(decisions[0].status, "SIGNED");
    }
}
