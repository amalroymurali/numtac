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

    let warnings = Vec::new();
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

/// The next free `chapter-NN` folder name for a study root. Looks at every
/// existing directory with a trailing number and increments the maximum.
pub fn next_chapter_id(root: &str) -> AppResult<String> {
    let root = PathBuf::from(root);
    let root = root.canonicalize().map_err(|err| {
        AppError::new("notFound", format!("Study root does not exist: {err}"))
    })?;
    let mut max = 0u32;
    if let Ok(entries) = fs::read_dir(&root) {
        for entry in entries.flatten() {
            if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(number) = trailing_number(&name) {
                max = max.max(number);
            }
        }
    }
    Ok(format!("chapter-{:02}", max + 1))
}

fn safe_chapter_id(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed == value
        && trimmed != "."
        && trimmed != ".."
        && !trimmed.starts_with('.')
        && trimmed != SITE_DIR
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
        && !trimmed.contains('\0')
        && trimmed.chars().count() <= 80
}

fn yaml_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Creates a new chapter folder under the study root with the closed-schema
/// scaffold (eight files + three folders). `folder` defaults to the next free
/// `chapter-NN`; `title` defaults to the folder name. Returns the new entry
/// from a fresh index scan.
pub fn create_chapter(
    root: &str,
    folder: Option<&str>,
    title: Option<&str>,
) -> AppResult<ChapterEntry> {
    let root_path = PathBuf::from(root);
    if !root_path.exists() {
        return Err(AppError::new(
            "notFound",
            format!("Study root does not exist: {}", root_path.display()),
        ));
    }
    if !root_path.is_dir() {
        return Err(AppError::new(
            "notADirectory",
            format!("Study root is not a folder: {}", root_path.display()),
        ));
    }
    let root = root_path.canonicalize().map_err(|err| {
        AppError::new("io", format!("Cannot resolve {}: {err}", root_path.display()))
    })?;
    let id = match folder.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => value.to_string(),
        None => next_chapter_id(&root.display().to_string())?,
    };
    if !safe_chapter_id(&id) {
        return Err(AppError::new(
            "badChapterName",
            "The chapter folder name must be a single non-hidden folder name.",
        ));
    }
    let target = root.join(&id);
    if target.exists() {
        return Err(AppError::new(
            "chapterExists",
            format!("A folder named {id} already exists in this study."),
        ));
    }
    let title = title
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| id.clone());

    let created = (|| -> AppResult<()> {
        fs::create_dir(&target)
            .map_err(|err| AppError::new("io", format!("cannot create {id}: {err}")))?;
        for dir in fs_guard::CHAPTER_DIRS {
            fs::create_dir(target.join(dir))
                .map_err(|err| AppError::new("io", format!("cannot create {id}/{dir}: {err}")))?;
        }
        let instruct = format!(
            "---\ntitle: {}\n---\n\n# Instructions\n\nWrite the chapter instructions here.\n",
            yaml_string(&title)
        );
        let dashboard = format!(
            "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>{0}</title>\n</head>\n<body>\n<main><h1>{0}</h1></main>\n</body>\n</html>\n",
            html_escape(&title)
        );
        let files: [(&str, &str); 9] = [
            ("instruct.qmd", &instruct),
            ("decisions.qmd", ""),
            ("scratchpad.qmd", "# ScratchPad\n\n"),
            ("results.qmd", "# Results\n\n"),
            ("draft.qmd", "# Draft\n\n"),
            ("publish.qmd", "# Publish\n\n"),
            ("present.qmd", "# Present\n\n"),
            ("dashboard.html", &dashboard),
            ("billboard.qmd", "# BillBoard\n\n"),
        ];
        for (name, content) in files {
            fs::write(target.join(name), content)
                .map_err(|err| AppError::new("io", format!("cannot write {id}/{name}: {err}")))?;
        }
        if let Err(violations) = fs_guard::validate_chapter_schema(&target) {
            return Err(AppError::new(
                "invalidChapter",
                format!(
                    "the new chapter does not match the closed schema ({} violation(s))",
                    violations.len()
                ),
            ));
        }
        Ok(())
    })();
    if let Err(err) = created {
        let _ = fs::remove_dir_all(&target);
        return Err(err);
    }

    let index = open_study(&root.display().to_string())?;
    index
        .chapters
        .into_iter()
        .find(|chapter| chapter.id == id)
        .ok_or_else(|| AppError::new("io", "the new chapter did not appear in the index"))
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

    #[test]
    fn creates_the_next_chapter_with_a_valid_closed_schema() {
        let tmp = tempfile::tempdir().unwrap();
        legal_chapter(tmp.path(), "chapter-01", Some("First"));
        legal_chapter(tmp.path(), "chapter-03", Some("Third"));

        let entry = create_chapter(tmp.path().to_str().unwrap(), None, Some("Fourth")).unwrap();
        assert_eq!(entry.id, "chapter-04");
        assert_eq!(entry.ordinal, 4);
        assert_eq!(entry.title.as_deref(), Some("Fourth"));
        assert!(matches!(entry.status, ChapterStatus::Valid));
        for name in fs_guard::CHAPTER_FILES {
            assert!(tmp.path().join("chapter-04").join(name).is_file(), "{name} missing");
        }
        for name in fs_guard::CHAPTER_DIRS {
            assert!(tmp.path().join("chapter-04").join(name).is_dir(), "{name} missing");
        }
        let instruct = fs::read_to_string(tmp.path().join("chapter-04/instruct.qmd")).unwrap();
        assert!(instruct.contains("title: \"Fourth\""));
    }

    #[test]
    fn create_chapter_rejects_existing_and_unsafe_names() {
        let tmp = tempfile::tempdir().unwrap();
        legal_chapter(tmp.path(), "chapter-01", None);
        assert_eq!(
            create_chapter(tmp.path().to_str().unwrap(), Some("chapter-01"), None)
                .unwrap_err()
                .code,
            "chapterExists"
        );
        for bad in ["../escape", ".hidden", "a/b", "_site", ".."] {
            assert_eq!(
                create_chapter(tmp.path().to_str().unwrap(), Some(bad), None)
                    .unwrap_err()
                    .code,
                "badChapterName",
                "{bad} should be rejected"
            );
        }
        // A named chapter works and defaults its title to the folder name.
        let entry = create_chapter(tmp.path().to_str().unwrap(), Some("chapter-05"), None).unwrap();
        assert_eq!(entry.title.as_deref(), Some("chapter-05"));
    }
}
