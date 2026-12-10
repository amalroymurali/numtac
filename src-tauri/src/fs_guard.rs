//! `fs_guard` — the single gate for filesystem access.
//!
//! A chapter root may contain **exactly** the seven stage `.qmd` files, the
//! dashboard page, and **exactly** three subdirectories. Anything else is a
//! schema violation and the chapter must not be opened. The single exception is
//! `.DS_Store`, which Finder may create when a folder is browsed; it is ignored
//! rather than allowed, so the rest of the closed schema stays strict.
//!
//! Phase 0 implements the read-side check only. Every mutating operation
//! added in later phases must be routed through this module.

use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::error::{AppError, AppResult};

/// The eight files every chapter root must contain — and nothing else.
pub const CHAPTER_FILES: [&str; 8] = [
    "instruct.qmd",
    "decisions.qmd",
    "scratchpad.qmd",
    "results.qmd",
    "draft.qmd",
    "publish.qmd",
    "present.qmd",
    "dashboard.html",
];

/// The three folders every chapter root must contain.
pub const CHAPTER_DIRS: [&str; 3] = ["code", "data", "plots"];

/// Generated study-level output directory; never hand-edited.
pub const SITE_DIR: &str = "_site";

/// The append-only audit log; only [`crate::decision_log`] may write it.
pub const DECISIONS_FILE: &str = "decisions.qmd";

/// The dashboard page, served at `/dashboard/<chapter>`.
pub const DASHBOARD_FILE: &str = "dashboard.html";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ViolationKind {
    MissingFile,
    MissingDir,
    UnexpectedEntry,
    WrongType,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Violation {
    /// Path relative to the chapter root.
    pub path: String,
    pub kind: ViolationKind,
    pub detail: String,
}

impl Violation {
    fn new(path: impl Into<String>, kind: ViolationKind, detail: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            kind,
            detail: detail.into(),
        }
    }
}

/// True when `name` is one of the eleven legal entries at a chapter root.
pub fn is_allowed_chapter_entry(name: &str) -> bool {
    CHAPTER_FILES.contains(&name) || CHAPTER_DIRS.contains(&name)
}

/// Finder metadata that macOS drops into a folder when it is browsed. It is
/// not part of the study, so it is ignored instead of being allowed: the
/// closed schema still rejects every other extra entry.
pub const IGNORED_CHAPTER_ENTRIES: [&str; 1] = [".DS_Store"];

/// True when a chapter-root entry is Finder noise that must not invalidate the
/// chapter. Only `.DS_Store` is ignored; other hidden files stay violations.
pub fn is_ignored_chapter_entry(name: &str) -> bool {
    IGNORED_CHAPTER_ENTRIES.contains(&name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntryKind {
    File,
    Dir,
    Other,
}

fn classify(entry: &fs::DirEntry) -> EntryKind {
    match entry.file_type() {
        Ok(kind) if kind.is_file() => EntryKind::File,
        Ok(kind) if kind.is_dir() => EntryKind::Dir,
        // Symlinks and special files are deliberately not followed: a chapter
        // root must hold real files and real folders.
        _ => EntryKind::Other,
    }
}

fn describe_kind(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::File => "a file",
        EntryKind::Dir => "a folder",
        EntryKind::Other => "a symlink or special file",
    }
}

/// Validates a chapter folder against the closed schema.
///
/// Returns *every* violation found (not just the first) so the UI can show the
/// complete list of things to fix. `Ok(())` means the chapter is legal.
pub fn validate_chapter_schema(chapter: &Path) -> Result<(), Vec<Violation>> {
    let read_dir = fs::read_dir(chapter).map_err(|err| {
        vec![Violation::new(
            ".",
            ViolationKind::Unreadable,
            format!("cannot list chapter folder: {err}"),
        )]
    })?;

    let mut present: Vec<(String, EntryKind)> = Vec::new();
    for entry in read_dir {
        let entry = entry.map_err(|err| {
            vec![Violation::new(
                ".",
                ViolationKind::Unreadable,
                format!("cannot read directory entry: {err}"),
            )]
        })?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_ignored_chapter_entry(&name) {
            continue;
        }
        present.push((name, classify(&entry)));
    }

    let mut violations = Vec::new();

    for file in CHAPTER_FILES {
        match present.iter().find(|(name, _)| name == file) {
            None => violations.push(Violation::new(
                file,
                ViolationKind::MissingFile,
                "required file is missing",
            )),
            Some((_, EntryKind::File)) => {}
            Some((_, kind)) => violations.push(Violation::new(
                file,
                ViolationKind::WrongType,
                format!("expected a regular file, found {}", describe_kind(*kind)),
            )),
        }
    }

    for dir in CHAPTER_DIRS {
        match present.iter().find(|(name, _)| name == dir) {
            None => violations.push(Violation::new(
                dir,
                ViolationKind::MissingDir,
                "required folder is missing",
            )),
            Some((_, EntryKind::Dir)) => {}
            Some((_, kind)) => violations.push(Violation::new(
                dir,
                ViolationKind::WrongType,
                format!("expected a folder, found {}", describe_kind(*kind)),
            )),
        }
    }

    for (name, kind) in &present {
        if !is_allowed_chapter_entry(name) {
            violations.push(Violation::new(
                name,
                ViolationKind::UnexpectedEntry,
                format!(
                    "chapter roots are closed: {} is not one of the eight files or three folders",
                    describe_kind(*kind)
                ),
            ));
        }
    }

    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// The seven text stages, in canonical order. `dashboard` is HTML and is not
/// read through this path.
pub const STAGES: [&str; 7] = [
    "instruct",
    "decisions",
    "scratchpad",
    "results",
    "draft",
    "publish",
    "present",
];

/// Maps a text stage name to its file name, e.g. `draft` → `draft.qmd`.
pub fn stage_file_name(stage: &str) -> Option<&'static str> {
    match stage {
        "instruct" => Some("instruct.qmd"),
        "decisions" => Some("decisions.qmd"),
        "scratchpad" => Some("scratchpad.qmd"),
        "results" => Some("results.qmd"),
        "draft" => Some("draft.qmd"),
        "publish" => Some("publish.qmd"),
        "present" => Some("present.qmd"),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StageFile {
    pub path: String,
    pub stage: String,
    pub text: String,
    /// Size in bytes on disk (equal to `text.len()` for valid UTF-8).
    pub bytes: usize,
    pub modified_at_ms: u64,
    /// Change-detection token for optimistic locking (not a security hash).
    pub fingerprint: String,
}

/// Reads one of the seven text stage files of a chapter. Read-only.
///
/// The file name comes from the closed schema, never from caller input, so no
/// traversal is possible. The chapter folder is canonicalised first and the
/// file must be a regular file inside it. Non-UTF-8 files are refused rather
/// than lossily converted: a later lossless save must never corrupt bytes.
pub fn read_stage_file(chapter: &Path, stage: &str) -> AppResult<StageFile> {
    let file_name = stage_file_name(stage)
        .ok_or_else(|| AppError::new("unknownStage", format!("unknown stage: {stage}")))?;

    if !chapter.is_dir() {
        return Err(AppError::new(
            "notADirectory",
            format!("chapter is not a folder: {}", chapter.display()),
        ));
    }

    let chapter = chapter.canonicalize().map_err(|err| {
        AppError::new("io", format!("cannot resolve {}: {err}", chapter.display()))
    })?;

    let path = chapter.join(file_name);
    let metadata = fs::metadata(&path)
        .map_err(|_| AppError::new("notFound", format!("{} does not exist", path.display())))?;
    if !metadata.is_file() {
        return Err(AppError::new(
            "wrongType",
            format!("{} is not a regular file", path.display()),
        ));
    }

    let bytes = fs::read(&path)
        .map_err(|err| AppError::new("io", format!("cannot read {}: {err}", path.display())))?;
    let text = String::from_utf8(bytes).map_err(|_| {
        AppError::new("notUtf8", format!("{} is not valid UTF-8", path.display()))
    })?;

    Ok(StageFile {
        stage: stage.to_string(),
        path: path.display().to_string(),
        bytes: text.len(),
        fingerprint: fingerprint(text.as_bytes()),
        modified_at_ms: metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|elapsed| elapsed.as_millis() as u64)
            .unwrap_or(0),
        text,
    })
}

/// FNV-1a 64-bit over the file bytes, as hex.
///
/// This is an optimistic-lock token, **not** a security primitive: it lets the
/// backend refuse a save when the file changed on disk since it was read. The
/// cryptographic hash arrives with decision signing in phase 4.
pub fn fingerprint(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Writes one of the seven text stage files, byte for byte.
///
/// Rules enforced here (Instruction Set §1, §7):
///   * only the seven text stage names can be written — no new entries, ever;
///   * `decisions.qmd` is refused: it is append-only and owned by
///     [`crate::decision_log`];
///   * the chapter must still match the closed schema;
///   * the caller must present the fingerprint it read, otherwise the save is
///     refused as a conflict (someone else edited the file);
///   * the bytes are written to a scratch file inside `code/`, renamed over the
///     target, then read back and compared — so the chapter root never contains
///     an entry outside the schema, even transiently, and a partial write can
///     never be observed.
pub fn save_stage_file(
    chapter: &Path,
    stage: &str,
    text: &str,
    expected_fingerprint: &str,
) -> AppResult<StageFile> {
    let file_name = stage_file_name(stage)
        .ok_or_else(|| AppError::new("unknownStage", format!("unknown stage: {stage}")))?;

    if file_name == DECISIONS_FILE {
        return Err(AppError::new(
            "appendOnly",
            "decisions.qmd is append-only; use add_entry instead of saving it",
        ));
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

    if let Err(violations) = validate_chapter_schema(&chapter) {
        return Err(AppError::new(
            "invalidChapter",
            format!(
                "refusing to write into a chapter that violates the closed schema ({} violation(s))",
                violations.len()
            ),
        ));
    }

    let path = chapter.join(file_name);
    let current = fs::read(&path)
        .map_err(|err| AppError::new("notFound", format!("cannot read {}: {err}", path.display())))?;

    let current_fingerprint = fingerprint(&current);
    if current_fingerprint != expected_fingerprint {
        return Err(AppError::new(
            "conflict",
            "the file changed on disk since it was opened; reload it before saving",
        ));
    }

    write_atomic(&chapter, &path, text.as_bytes())?;

    let written = fs::read(&path)
        .map_err(|err| AppError::new("io", format!("cannot read back {}: {err}", path.display())))?;
    if written != text.as_bytes() {
        return Err(AppError::new(
            "verifyFailed",
            "the bytes read back differ from the bytes written; the file was left untouched",
        ));
    }

    Ok(StageFile {
        stage: stage.to_string(),
        path: path.display().to_string(),
        bytes: written.len(),
        modified_at_ms: fs::metadata(&path)
            .ok()
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|elapsed| elapsed.as_millis() as u64)
            .unwrap_or(0),
        fingerprint: fingerprint(&written),
        text: text.to_string(),
    })
}

/// Atomic replace: scratch file in `code/`, then `rename` over the target.
fn write_atomic(chapter: &Path, target: &Path, bytes: &[u8]) -> AppResult<()> {
    use std::io::Write;

    let name = target
        .file_name()
        .ok_or_else(|| AppError::new("io", "target has no file name"))?
        .to_string_lossy()
        .into_owned();

    let scratch = chapter.join("code");
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let temporary = scratch.join(format!(".{name}.tmp-{}-{unique}", std::process::id()));

    let write = (|| -> std::io::Result<()> {
        let mut handle = fs::File::create(&temporary)?;
        handle.write_all(bytes)?;
        handle.sync_all()
    })();

    if let Err(err) = write {
        let _ = fs::remove_file(&temporary);
        return Err(AppError::new(
            "io",
            format!("cannot write {}: {err}", temporary.display()),
        ));
    }

    if let Err(err) = fs::rename(&temporary, target) {
        let _ = fs::remove_file(&temporary);
        return Err(AppError::new(
            "io",
            format!("cannot replace {}: {err}", target.display()),
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Builds a legal chapter tree inside `root` and returns its path.
    fn valid_chapter(root: &Path, name: &str) -> PathBuf {
        let chapter = root.join(name);
        fs::create_dir_all(&chapter).unwrap();
        for file in CHAPTER_FILES {
            fs::write(chapter.join(file), "# placeholder\n").unwrap();
        }
        for dir in CHAPTER_DIRS {
            fs::create_dir(chapter.join(dir)).unwrap();
        }
        chapter
    }

    #[test]
    fn accepts_a_legal_chapter() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path(), "chapter-01");
        assert_eq!(validate_chapter_schema(&chapter), Ok(()));
    }

    #[test]
    fn ignores_ds_store_at_the_chapter_root() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path(), "chapter-01");
        fs::write(chapter.join(".DS_Store"), b"finder metadata").unwrap();

        assert_eq!(validate_chapter_schema(&chapter), Ok(()));
    }

    #[test]
    fn still_rejects_other_hidden_entries() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path(), "chapter-01");
        fs::write(chapter.join(".hidden"), "not finder metadata\n").unwrap();

        let violations = validate_chapter_schema(&chapter).unwrap_err();
        assert!(violations
            .iter()
            .any(|v| v.path == ".hidden" && v.kind == ViolationKind::UnexpectedEntry));
    }

    #[test]
    fn rejects_an_extra_file_at_the_chapter_root() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path(), "chapter-01");
        fs::write(chapter.join("notes.txt"), "scratch\n").unwrap();

        let violations = validate_chapter_schema(&chapter).unwrap_err();
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].path, "notes.txt");
        assert_eq!(violations[0].kind, ViolationKind::UnexpectedEntry);
    }

    #[test]
    fn rejects_an_extra_folder_at_the_chapter_root() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path(), "chapter-01");
        fs::create_dir(chapter.join("archive")).unwrap();

        let violations = validate_chapter_schema(&chapter).unwrap_err();
        assert!(violations
            .iter()
            .any(|v| v.path == "archive" && v.kind == ViolationKind::UnexpectedEntry));
    }

    #[test]
    fn reports_every_missing_file_and_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path(), "chapter-01");
        fs::remove_file(chapter.join("decisions.qmd")).unwrap();
        fs::remove_dir(chapter.join("plots")).unwrap();

        let violations = validate_chapter_schema(&chapter).unwrap_err();
        assert_eq!(violations.len(), 2);
        assert!(violations
            .iter()
            .any(|v| v.path == "decisions.qmd" && v.kind == ViolationKind::MissingFile));
        assert!(violations
            .iter()
            .any(|v| v.path == "plots" && v.kind == ViolationKind::MissingDir));
    }

    #[test]
    fn rejects_wrong_entry_types() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path(), "chapter-01");
        fs::remove_dir(chapter.join("data")).unwrap();
        fs::write(chapter.join("data"), "not a folder\n").unwrap();
        fs::remove_file(chapter.join("draft.qmd")).unwrap();
        fs::create_dir(chapter.join("draft.qmd")).unwrap();

        let violations = validate_chapter_schema(&chapter).unwrap_err();
        assert!(violations
            .iter()
            .any(|v| v.path == "data" && v.kind == ViolationKind::WrongType));
        assert!(violations
            .iter()
            .any(|v| v.path == "draft.qmd" && v.kind == ViolationKind::WrongType));
    }

    #[test]
    fn allows_only_the_eleven_legal_names() {
        for name in CHAPTER_FILES.iter().chain(CHAPTER_DIRS.iter()) {
            assert!(is_allowed_chapter_entry(name), "{name} should be allowed");
        }
        for name in ["notes.txt", "data.csv", "instruct.qmd.bak", "_site", "Code"] {
            assert!(!is_allowed_chapter_entry(name), "{name} should be rejected");
        }
    }

    #[test]
    fn stage_names_match_the_seven_text_files() {
        for (index, stage) in STAGES.iter().enumerate() {
            assert_eq!(stage_file_name(stage), Some(CHAPTER_FILES[index]));
        }
        assert_eq!(stage_file_name("notes"), None);
    }

    #[test]
    fn reads_a_stage_file() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path(), "chapter-01");
        fs::write(
            chapter.join("draft.qmd"),
            "---\ntitle: x\n---\n\nHello **world**\n",
        )
        .unwrap();

        let file = read_stage_file(&chapter, "draft").unwrap();
        assert_eq!(file.stage, "draft");
        assert!(file.text.contains("Hello **world**"));
        assert_eq!(file.bytes, file.text.len());
        assert!(file.path.ends_with("draft.qmd"));
        assert!(file.modified_at_ms > 0);
    }

    #[test]
    fn rejects_unknown_stages_and_missing_files() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path(), "chapter-01");

        assert_eq!(
            read_stage_file(&chapter, "notes").unwrap_err().code,
            "unknownStage"
        );

        fs::remove_file(chapter.join("present.qmd")).unwrap();
        assert_eq!(
            read_stage_file(&chapter, "present").unwrap_err().code,
            "notFound"
        );
    }

    #[test]
    fn refuses_non_utf8_files() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path(), "chapter-01");
        fs::write(chapter.join("results.qmd"), [0xff, 0xfe, 0x00]).unwrap();

        assert_eq!(
            read_stage_file(&chapter, "results").unwrap_err().code,
            "notUtf8"
        );
    }

    #[test]
    fn fingerprints_detect_change() {
        assert_eq!(fingerprint(b"abc"), fingerprint(b"abc"));
        assert_ne!(fingerprint(b"abc"), fingerprint(b"abd"));
    }

    #[test]
    fn saves_bytes_exactly() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path(), "chapter-01");
        let original =
            "---\r\ntitle: \"Café\"\r\n---\r\n\r\nline with trailing spaces   \r\n\ttabbed\r\nno final newline";
        fs::write(chapter.join("draft.qmd"), original).unwrap();

        let file = read_stage_file(&chapter, "draft").unwrap();
        let edited = original.replace("trailing spaces", "trailing   spaces");
        let saved = save_stage_file(&chapter, "draft", &edited, &file.fingerprint).unwrap();

        assert_eq!(fs::read(chapter.join("draft.qmd")).unwrap(), edited.as_bytes());
        assert_eq!(saved.text, edited);
        assert_eq!(saved.bytes, edited.len());
        assert_eq!(saved.fingerprint, fingerprint(edited.as_bytes()));
    }

    #[test]
    fn save_refuses_a_stale_fingerprint() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path(), "chapter-01");
        let file = read_stage_file(&chapter, "draft").unwrap();

        fs::write(chapter.join("draft.qmd"), "changed elsewhere\n").unwrap();
        let error = save_stage_file(&chapter, "draft", "mine\n", &file.fingerprint).unwrap_err();
        assert_eq!(error.code, "conflict");
        assert_eq!(
            fs::read_to_string(chapter.join("draft.qmd")).unwrap(),
            "changed elsewhere\n"
        );
    }

    #[test]
    fn save_refuses_the_append_only_decisions_log() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path(), "chapter-01");
        let file = read_stage_file(&chapter, "decisions").unwrap();

        let error = save_stage_file(&chapter, "decisions", "rewritten\n", &file.fingerprint).unwrap_err();
        assert_eq!(error.code, "appendOnly");
        assert_eq!(
            fs::read_to_string(chapter.join("decisions.qmd")).unwrap(),
            "# placeholder\n"
        );
    }

    #[test]
    fn save_never_adds_entries_to_the_chapter_root() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path(), "chapter-01");
        let listing = |dir: &Path| -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(dir)
                .unwrap()
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };

        let before = listing(&chapter);
        let file = read_stage_file(&chapter, "draft").unwrap();
        save_stage_file(&chapter, "draft", "# new\n", &file.fingerprint).unwrap();

        assert_eq!(listing(&chapter), before);
        assert!(listing(&chapter.join("code")).is_empty(), "scratch file left behind");
    }

    #[test]
    fn save_refuses_an_invalid_chapter() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = valid_chapter(tmp.path(), "chapter-01");
        fs::write(chapter.join("stray.txt"), "x").unwrap();

        let file = read_stage_file(&chapter, "draft").unwrap();
        let error = save_stage_file(&chapter, "draft", "x", &file.fingerprint).unwrap_err();
        assert_eq!(error.code, "invalidChapter");
    }
}
