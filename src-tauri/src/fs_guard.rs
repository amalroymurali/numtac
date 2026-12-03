//! `fs_guard` — the single gate for filesystem access.
//!
//! Instruction Set §1.1: a chapter root may contain **exactly** six `.qmd`
//! files and **exactly** three subdirectories. Anything else is a schema
//! violation and the chapter must not be opened.
//!
//! Phase 0 implements the read-side check only. Every mutating operation
//! added in later phases must be routed through this module.

use std::fs;
use std::path::Path;

use serde::Serialize;

/// The six files every chapter root must contain — and nothing else.
pub const CHAPTER_FILES: [&str; 6] = [
    "instruct.qmd",
    "workbench.qmd",
    "results.qmd",
    "draft.qmd",
    "publish.qmd",
    "present.qmd",
];

/// The three folders every chapter root must contain.
pub const CHAPTER_DIRS: [&str; 3] = ["code", "data", "plots"];

/// Generated study-level output directory; never hand-edited.
pub const SITE_DIR: &str = "_site";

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

/// True when `name` is one of the nine legal entries at a chapter root.
pub fn is_allowed_chapter_entry(name: &str) -> bool {
    CHAPTER_FILES.contains(&name) || CHAPTER_DIRS.contains(&name)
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
        present.push((
            entry.file_name().to_string_lossy().into_owned(),
            classify(&entry),
        ));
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
                    "chapter roots are closed: {} is not one of the six files or three folders",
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
        fs::remove_file(chapter.join("workbench.qmd")).unwrap();
        fs::remove_dir(chapter.join("plots")).unwrap();

        let violations = validate_chapter_schema(&chapter).unwrap_err();
        assert_eq!(violations.len(), 2);
        assert!(violations
            .iter()
            .any(|v| v.path == "workbench.qmd" && v.kind == ViolationKind::MissingFile));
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
    fn allows_only_the_nine_legal_names() {
        for name in CHAPTER_FILES.iter().chain(CHAPTER_DIRS.iter()) {
            assert!(is_allowed_chapter_entry(name), "{name} should be allowed");
        }
        for name in ["notes.txt", "data.csv", "instruct.qmd.bak", "_site", "Code"] {
            assert!(!is_allowed_chapter_entry(name), "{name} should be rejected");
        }
    }
}
