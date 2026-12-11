//! `chapter_index` — discovers the chapters of a study root and validates each
//! one against the closed schema enforced by [`crate::fs_guard`].
//!
//! Discovery is deliberately strict: a folder that does not match the
//! eight-files + three-folders layout is still listed, but as *invalid* with the
//! full list of violations. It is never silently ignored, so a drifted study
//! cannot hide from the scientist.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::error::{AppError, AppResult};
use crate::fs_guard::{self, Violation, SITE_DIR};

/// How much of `instruct.qmd` is inspected when looking for a `title:`.
const FRONTMATTER_PROBE_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyIndex {
    pub root: String,
    pub name: String,
    pub chapters: Vec<ChapterEntry>,
    /// Non-fatal observations about the study root itself.
    pub warnings: Vec<String>,
    pub scanned_at_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterEntry {
    /// Folder name, e.g. `chapter-01`.
    pub id: String,
    /// 1-based ordering; taken from a trailing number in the folder name when
    /// one is present, otherwise from the alphabetical position.
    pub ordinal: u32,
    pub path: String,
    /// `title:` from the `instruct.qmd` YAML frontmatter, when present.
    pub title: Option<String>,
    pub status: ChapterStatus,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ChapterStatus {
    Valid,
    Invalid { violations: Vec<Violation> },
}

/// Opens a study root and indexes every chapter folder it contains.
pub fn open_study(root: &str) -> AppResult<StudyIndex> {
    let requested = PathBuf::from(root);

    if !requested.exists() {
        return Err(AppError::new(
            "notFound",
            format!("Study root does not exist: {}", requested.display()),
        ));
    }
    if !requested.is_dir() {
        return Err(AppError::new(
            "notADirectory",
            format!("Study root is not a folder: {}", requested.display()),
        ));
    }

    let root = requested.canonicalize().map_err(|err| {
        AppError::new(
            "io",
            format!("Cannot resolve {}: {err}", requested.display()),
        )
    })?;

    let mut warnings = Vec::new();
    let mut candidates: Vec<(String, PathBuf)> = Vec::new();

    let read_dir = fs::read_dir(&root).map_err(|err| {
        AppError::new("io", format!("Cannot list {}: {err}", root.display()))
    })?;

    for entry in read_dir {
        let entry = entry.map_err(|err| {
            AppError::new("io", format!("Cannot read an entry of {}: {err}", root.display()))
        })?;
        let name = entry.file_name().to_string_lossy().into_owned();

        // Hidden entries (.DS_Store, .git, …) and the generated site are not
        // part of the chapter namespace.
        if name.starts_with('.') || name == SITE_DIR {
            continue;
        }

        // Only folders are chapters. A Quarto study root normally holds
        // `_quarto.yml`, `README.md`, `references.bib`, a template folder and
        // so on; listing every one of them as a warning turned the status bar
        // into noise, so plain files are ignored silently.
        let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
        if is_dir {
            candidates.push((name, entry.path()));
        }
    }

    candidates.sort_by(|a, b| a.0.cmp(&b.0));

    let mut chapters: Vec<ChapterEntry> = candidates
        .into_iter()
        .enumerate()
        .map(|(position, (id, path))| {
            let status = match fs_guard::validate_chapter_schema(&path) {
                Ok(()) => ChapterStatus::Valid,
                Err(violations) => ChapterStatus::Invalid { violations },
            };
            ChapterEntry {
                ordinal: trailing_number(&id).unwrap_or(position as u32 + 1),
                title: read_title(&path.join("instruct.qmd")),
                id,
                path: path.display().to_string(),
                status,
            }
        })
        .collect();

    chapters.sort_by(|a, b| a.ordinal.cmp(&b.ordinal).then_with(|| a.id.cmp(&b.id)));

    Ok(StudyIndex {
        name: root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.display().to_string()),
        root: root.display().to_string(),
        chapters,
        warnings,
        scanned_at_ms: now_ms(),
    })
}

/// Parses the longest trailing run of ASCII digits, e.g. `chapter-07` → 7.
fn trailing_number(name: &str) -> Option<u32> {
    let digits: String = name
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

/// Reads `title:` from the YAML frontmatter of `instruct.qmd`, if any.
fn read_title(instruct: &Path) -> Option<String> {
    let bytes = fs::read(instruct).ok()?;
    let probe = &bytes[..bytes.len().min(FRONTMATTER_PROBE_BYTES)];
    let text = String::from_utf8_lossy(probe);
    let text = text.trim_start_matches('\u{feff}');

    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }

    for line in lines {
        let line = line.trim();
        if line == "---" || line == "..." {
            break;
        }
        if let Some(rest) = line.strip_prefix("title:") {
            let value = rest.trim().trim_matches(|c| c == '"' || c == '\'');
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }

    None
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legal_chapter(root: &Path, name: &str, title: Option<&str>) -> PathBuf {
        let chapter = root.join(name);
        fs::create_dir_all(&chapter).unwrap();
        for file in fs_guard::CHAPTER_FILES {
            fs::write(chapter.join(file), "# placeholder\n").unwrap();
        }
        for dir in fs_guard::CHAPTER_DIRS {
            fs::create_dir(chapter.join(dir)).unwrap();
        }
        if let Some(title) = title {
            fs::write(
                chapter.join("instruct.qmd"),
                format!("---\ntitle: \"{title}\"\n---\n\nProblem statement.\n"),
            )
            .unwrap();
        }
        chapter
    }

    #[test]
    fn indexes_chapters_in_ordinal_order() {
        let tmp = tempfile::tempdir().unwrap();
        legal_chapter(tmp.path(), "chapter-02", Some("Second"));
        legal_chapter(tmp.path(), "chapter-01", Some("First"));

        let index = open_study(tmp.path().to_str().unwrap()).unwrap();
        let ids: Vec<&str> = index.chapters.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["chapter-01", "chapter-02"]);
        assert_eq!(index.chapters[0].ordinal, 1);
        assert_eq!(index.chapters[0].title.as_deref(), Some("First"));
        assert!(matches!(index.chapters[0].status, ChapterStatus::Valid));
    }

    #[test]
    fn keeps_invalid_chapters_visible() {
        let tmp = tempfile::tempdir().unwrap();
        legal_chapter(tmp.path(), "chapter-01", None);
        let broken = tmp.path().join("chapter-02");
        fs::create_dir_all(&broken).unwrap();
        fs::write(broken.join("stray.md"), "oops\n").unwrap();

        let index = open_study(tmp.path().to_str().unwrap()).unwrap();
        assert_eq!(index.chapters.len(), 2);
        match &index.chapters[1].status {
            ChapterStatus::Invalid { violations } => {
                assert!(violations.len() > 1);
                assert!(violations
                    .iter()
                    .any(|v| v.path == "stray.md" && v.kind == fs_guard::ViolationKind::UnexpectedEntry));
            }
            ChapterStatus::Valid => panic!("chapter-02 must be invalid"),
        }
    }

    #[test]
    fn skips_hidden_entries_the_generated_site_and_plain_files() {
        let tmp = tempfile::tempdir().unwrap();
        legal_chapter(tmp.path(), "chapter-01", None);
        fs::create_dir(tmp.path().join(SITE_DIR)).unwrap();
        fs::write(tmp.path().join(".DS_Store"), b"junk").unwrap();
        // A study root normally holds Quarto files; they are not chapters and
        // must not be reported as warnings.
        fs::write(tmp.path().join("README.md"), "study notes\n").unwrap();
        fs::write(tmp.path().join("_quarto.yml"), "project:\n").unwrap();
        fs::write(tmp.path().join("references.bib"), "@article{}\n").unwrap();

        let index = open_study(tmp.path().to_str().unwrap()).unwrap();
        assert_eq!(index.chapters.len(), 1);
        assert!(
            index.warnings.is_empty(),
            "plain study-root files must be ignored silently: {:?}",
            index.warnings
        );
    }

    #[test]
    fn reports_missing_and_non_directory_roots() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("nope");
        assert_eq!(
            open_study(missing.to_str().unwrap()).unwrap_err().code,
            "notFound"
        );

        let file = tmp.path().join("file.txt");
        fs::write(&file, "x").unwrap();
        assert_eq!(
            open_study(file.to_str().unwrap()).unwrap_err().code,
            "notADirectory"
        );
    }

    #[test]
    fn parses_trailing_numbers() {
        assert_eq!(trailing_number("chapter-07"), Some(7));
        assert_eq!(trailing_number("part1-ch12"), Some(12));
        assert_eq!(trailing_number("intro"), None);
    }
}
