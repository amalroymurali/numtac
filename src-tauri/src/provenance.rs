//! `provenance` — every figure must resolve to a file in `plots/` **and** name
//! the data dump in `data/` that produced it.
//!
//! Instruction Set §1.3. Validation runs when `results.qmd` is saved and on
//! demand from the results stage. The parser works on the raw Markdown text, not
//! on a rendered AST, so it never touches the bytes it inspects.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::AppResult;
use crate::fs_guard;

/// UTF-16 offsets of the caption inside the document, so the UI can splice a
/// fix into the buffer with plain JavaScript string slicing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FigureCheck {
    /// `fig-…` from the Pandoc attribute block, when present.
    pub id: Option<String>,
    pub caption: String,
    pub caption_span: Span,
    /// 1-based line of the `![` opener.
    pub line: usize,
    /// The raw `src` as written.
    pub plot_raw: String,
    /// The resolved path relative to the chapter, when it resolves.
    pub plot_file: Option<String>,
    /// The data dump named in the caption, as `data/<name>`.
    pub data_raw: Option<String>,
    pub data_file: Option<String>,
    pub ok: bool,
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvenanceReport {
    pub figures: Vec<FigureCheck>,
    /// Plot files that no figure references.
    pub unreferenced_plots: Vec<String>,
    /// Every file under `data/`, relative to the chapter (fix helper source).
    pub data_files: Vec<String>,
    pub ok_count: usize,
    pub problem_count: usize,
    pub checked_at_ms: u64,
}

impl ProvenanceReport {
    pub fn empty() -> Self {
        Self {
            figures: Vec::new(),
            unreferenced_plots: Vec::new(),
            data_files: Vec::new(),
            ok_count: 0,
            problem_count: 0,
            checked_at_ms: 0,
        }
    }
}

/// A parsed figure before validation.
struct FigureRef {
    id: Option<String>,
    caption: String,
    caption_span: Span,
    line: usize,
    src: String,
}

/// Reads `results.qmd` and validates it.
pub fn check(chapter: &Path) -> AppResult<ProvenanceReport> {
    let file = fs_guard::read_stage_file(chapter, "results")?;
    Ok(check_text(chapter, &file.text))
}

/// Validates already-loaded `results.qmd` text. Never fails: a missing `plots/`
/// or `data/` folder simply makes every figure fail its check.
pub fn check_text(chapter: &Path, text: &str) -> ProvenanceReport {
    let chapter = chapter.canonicalize().unwrap_or_else(|_| chapter.to_path_buf());
    let plots_root = chapter.join("plots").canonicalize().ok();
    let data_root = chapter.join("data").canonicalize().ok();

    let data_files = data_root
        .as_deref()
        .map(list_relative_files)
        .unwrap_or_default();

    let mut figures = Vec::new();
    let mut referenced: Vec<PathBuf> = Vec::new();

    for figure in parse_figures(text) {
        let mut problems = Vec::new();

        // ── the plot ────────────────────────────────────────────────────
        let mut plot_file = None;
        if figure.src.is_empty() {
            problems.push("figure has no source path".to_string());
        } else if figure.src.starts_with('/') {
            problems.push("figure path must be relative to the chapter".to_string());
        } else {
            match resolve_inside(&chapter, &figure.src, plots_root.as_deref()) {
                Ok(path) => {
                    referenced.push(path.clone());
                    plot_file = Some(relative_to(&chapter, &path));
                }
                Err(reason) => problems.push(reason),
            }
        }

        // ── the data dump ───────────────────────────────────────────────
        let declared = declared_data_dump(&figure.caption, &data_files);
        let mut data_file = None;
        match &declared {
            None => problems.push(
                "caption does not name a data dump in data/ (write `data/<file>`)".to_string(),
            ),
            Some(name) => match data_root.as_deref() {
                None => problems.push("chapter has no data/ folder".to_string()),
                Some(root) => match resolve_inside(&chapter, &format!("data/{name}"), Some(root)) {
                    Ok(path) => data_file = Some(relative_to(&chapter, &path)),
                    Err(reason) => problems.push(reason),
                },
            },
        }

        figures.push(FigureCheck {
            id: figure.id,
            caption: figure.caption,
            caption_span: figure.caption_span,
            line: figure.line,
            plot_raw: figure.src,
            plot_file,
            data_raw: declared.map(|name| format!("data/{name}")),
            data_file,
            ok: problems.is_empty(),
            problems,
        });
    }

    let unreferenced_plots = plots_root
        .as_deref()
        .map(|root| {
            list_relative_files(root)
                .into_iter()
                .filter(|relative| {
                    let absolute = root.join(relative);
                    !referenced.iter().any(|seen| *seen == absolute)
                })
                .map(|relative| format!("plots/{relative}"))
                .collect()
        })
        .unwrap_or_default();

    let ok_count = figures.iter().filter(|figure| figure.ok).count();

    ProvenanceReport {
        problem_count: figures.len() - ok_count,
        ok_count,
        figures,
        unreferenced_plots,
        data_files: data_files
            .into_iter()
            .map(|name| format!("data/{name}"))
            .collect(),
        checked_at_ms: now_ms(),
    }
}

/// Parses `![caption](src){#fig-id …}` occurrences, one per line.
fn parse_figures(text: &str) -> Vec<FigureRef> {
    let mut figures = Vec::new();
    let mut line_start = 0usize; // chars before the current line

    for (index, line) in text.lines().enumerate() {
        let mut cursor = 0usize;
        while let Some(bang) = line[cursor..].find("![") {
            let open = cursor + bang;
            let Some(close_bracket) = find_unescaped(line, open + 2, ']') else {
                break;
            };
            if !line[close_bracket + 1..].starts_with('(') {
                cursor = close_bracket + 1;
                continue;
            }
            let Some(close_paren) = find_unescaped(line, close_bracket + 2, ')') else {
                break;
            };

            let caption = &line[open + 2..close_bracket];
            let target = line[close_bracket + 2..close_paren].trim();
            let src = target.split_whitespace().next().unwrap_or("").to_string();

            let mut id = None;
            let rest = &line[close_paren + 1..];
            if rest.starts_with('{') {
                if let Some(end) = rest.find('}') {
                    for token in rest[1..end].split_whitespace() {
                        if let Some(name) = token.strip_prefix("#fig-") {
                            id = Some(format!("fig-{name}"));
                        }
                    }
                }
            }

            let start = line_start + line[..open + 2].encode_utf16().count();
            figures.push(FigureRef {
                id,
                caption: caption.to_string(),
                caption_span: Span {
                    start,
                    end: start + caption.encode_utf16().count(),
                },
                line: index + 1,
                src,
            });

            cursor = close_paren + 1;
        }
        line_start += line.encode_utf16().count() + 1;
    }

    figures
}

fn find_unescaped(haystack: &str, from: usize, needle: char) -> Option<usize> {
    let mut escaped = false;
    for (offset, character) in haystack[from..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' {
            escaped = true;
            continue;
        }
        if character == needle {
            return Some(from + offset);
        }
    }
    None
}

/// Finds the data dump named in a caption.
///
/// Accepts `data/<file>` explicitly, or a known `data/` file named verbatim
/// (e.g. `re180-profile.csv`).
fn declared_data_dump(caption: &str, data_files: &[String]) -> Option<String> {
    if let Some(position) = caption.find("data/") {
        let rest = &caption[position + "data/".len()..];
        let name: String = rest
            .chars()
            .take_while(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')
            })
            .collect();
        let name = name.trim_end_matches('.').to_string();
        if !name.is_empty() {
            return Some(name);
        }
    }

    data_files
        .iter()
        .find(|file| caption.contains(file.as_str()))
        .cloned()
}

/// Canonicalises `chapter/<relative>` and proves it stays inside `root`.
fn resolve_inside(chapter: &Path, relative: &str, root: Option<&Path>) -> Result<PathBuf, String> {
    let Some(root) = root else {
        return Err(format!("no folder to resolve {relative} in"));
    };

    let candidate = chapter.join(relative);
    let resolved = candidate
        .canonicalize()
        .map_err(|_| format!("{relative} does not exist"))?;

    if !resolved.starts_with(root) {
        return Err(format!("{relative} resolves outside its folder"));
    }
    if !resolved.is_file() {
        return Err(format!("{relative} is not a file"));
    }
    Ok(resolved)
}

fn relative_to(chapter: &Path, path: &Path) -> String {
    path.strip_prefix(chapter)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Lists regular files under `root`, relative, with forward slashes (depth 3).
fn list_relative_files(root: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<String>) {
        if depth > 3 {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                walk(root, &path, depth + 1, out);
            } else if kind.is_file() {
                out.push(
                    path.strip_prefix(root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }

    let mut files = Vec::new();
    walk(root, root, 0, &mut files);
    files.sort();
    files
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(root: &Path) -> PathBuf {
        let chapter = root.join("chapter-01");
        fs::create_dir_all(chapter.join("code")).unwrap();
        fs::create_dir_all(chapter.join("data")).unwrap();
        fs::create_dir_all(chapter.join("plots")).unwrap();
        for file in fs_guard::CHAPTER_FILES {
            fs::write(chapter.join(file), "# placeholder\n").unwrap();
        }
        fs::write(chapter.join("plots").join("profile.html"), "<html></html>").unwrap();
        fs::write(chapter.join("plots").join("unused.png"), "png").unwrap();
        fs::write(chapter.join("data").join("re180.csv"), "y,u\n").unwrap();
        chapter
    }

    #[test]
    fn parses_caption_id_and_span() {
        let text = "# Results\n\n![Mean profile at $Re$, from `data/re180.csv`.](plots/profile.html){#fig-profile width=80%}\n";
        let figures = parse_figures(text);
        assert_eq!(figures.len(), 1);
        assert_eq!(figures[0].id.as_deref(), Some("fig-profile"));
        assert_eq!(figures[0].src, "plots/profile.html");
        assert_eq!(figures[0].line, 3);

        let span = figures[0].caption_span;
        let sliced: String = text.chars().skip(span.start).take(span.end - span.start).collect();
        assert_eq!(sliced, figures[0].caption);
    }

    #[test]
    fn accepts_a_figure_that_resolves_both_ways() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let text = "![Mean profile from `data/re180.csv`.](plots/profile.html){#fig-p}\n";

        let report = check_text(&chapter, text);
        assert_eq!(report.figures.len(), 1);
        assert!(report.figures[0].ok, "{:?}", report.figures[0].problems);
        assert_eq!(report.figures[0].plot_file.as_deref(), Some("plots/profile.html"));
        assert_eq!(report.figures[0].data_file.as_deref(), Some("data/re180.csv"));
        assert_eq!(report.ok_count, 1);
        assert_eq!(report.problem_count, 0);
    }

    #[test]
    fn accepts_a_bare_data_file_name() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let report = check_text(
            &chapter,
            "![Profile computed from re180.csv.](plots/profile.html)\n",
        );
        assert!(report.figures[0].ok, "{:?}", report.figures[0].problems);
    }

    #[test]
    fn flags_a_missing_plot() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let report = check_text(&chapter, "![x from `data/re180.csv`.](plots/nope.html)\n");
        assert!(!report.figures[0].ok);
        assert!(report.figures[0]
            .problems
            .iter()
            .any(|problem| problem.contains("does not exist")));
    }

    #[test]
    fn flags_a_plot_outside_plots() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let report = check_text(&chapter, "![x from `data/re180.csv`.](data/re180.csv)\n");
        assert!(!report.figures[0].ok);
        assert!(report.figures[0].plot_file.is_none());
        assert!(report.figures[0]
            .problems
            .iter()
            .any(|problem| problem.contains("outside")));
    }

    #[test]
    fn flags_a_caption_without_a_data_dump() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let report = check_text(&chapter, "![A profile.](plots/profile.html)\n");
        assert!(!report.figures[0].ok);
        assert!(report.figures[0].data_raw.is_none());
        assert!(report.figures[0]
            .problems
            .iter()
            .any(|problem| problem.contains("does not name a data dump")));
    }

    #[test]
    fn flags_a_data_dump_that_does_not_exist() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let report = check_text(&chapter, "![x from `data/missing.csv`.](plots/profile.html)\n");
        assert!(!report.figures[0].ok);
        assert_eq!(report.figures[0].data_raw.as_deref(), Some("data/missing.csv"));
        assert!(report.figures[0].data_file.is_none());
    }

    #[test]
    fn reports_unreferenced_plots_and_available_data() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let report = check_text(&chapter, "![x from `data/re180.csv`.](plots/profile.html)\n");

        assert_eq!(report.unreferenced_plots, vec!["plots/unused.png"]);
        assert_eq!(report.data_files, vec!["data/re180.csv"]);
    }

    #[test]
    fn finds_figures_on_one_line_and_ignores_plain_links() {
        let text = "A [link](plots/x.html) and ![cap from `data/re180.csv`.](plots/profile.html) together.\n";
        let figures = parse_figures(text);
        assert_eq!(figures.len(), 1);
        assert_eq!(figures[0].src, "plots/profile.html");
    }
}
