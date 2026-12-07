//! `present` — the generated Present deck.
//!
//! The scientist writes `present.qmd` as notes and layout intent. The model
//! turns that into a small set of Quarto files under `_site/<chapter>/`:
//!
//!   * `present-master.qmd` — a reveal.js master that includes every slide;
//!   * `present-slides-1.qmd`, `present-slides-2.qmd`, … — one slide each;
//!   * `present-manifest.json` — the app's index of titles and order.
//!
//! The chapter root stays closed: nothing here is written next to
//! `present.qmd`. The single-slide preview is a real Quarto render of the
//! selected slide, using the master's frontmatter; **Render-Full** asks the
//! model to check the master and then runs `quarto render --no-execute` to
//! produce the real Reveal.js deck.
//!
//! The model never writes files. It returns JSON, and this module validates it,
//! assigns the slide file names, and writes the deck atomically.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::agent_bridge::{self, AgentRun};
use crate::agent_runner::{read_capped, tool_path};
use crate::decision_log::Decision;
use crate::error::{AppError, AppResult};

pub(crate) const MANIFEST_FILE: &str = "present-manifest.json";
pub(crate) const MASTER_FILE: &str = "present-master.qmd";
pub(crate) const MASTER_HTML: &str = "present-master.html";
pub(crate) const SLIDE_PREFIX: &str = "present-slides-";
const PREVIEW_MASTER_FILE: &str = "present-preview.qmd";
const PREVIEW_HTML: &str = "present-preview.html";
const PREVIEW_MANIFEST_FILE: &str = "present-preview.json";
const SITE_PROJECT_FILE: &str = "_quarto.yml";
const SITE_PROJECT: &str = "project:\n  type: default\n  output-dir: .\n  render:\n    - present-master.qmd\n";
const PREVIEW_CSS: &str = "<style id=\"numtac-slide-preview\">.reveal .controls,.reveal .progress,.reveal .slide-number{display:none!important}</style>";
const MAX_SLIDES: usize = 40;
const MAX_DECK_CHARS: usize = 200_000;
const MAX_HTML_BYTES: u64 = 64 * 1024 * 1024;
const RENDER_TIMEOUT_SECONDS: u64 = 180;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
static PREVIEW_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentSlide {
    pub file: String,
    pub title: String,
    pub qmd: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentFullView {
    /// Path relative to the loopback preview server, e.g.
    /// `/present/chapter-01/present-master.html`.
    pub url: String,
    pub built_at_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentDeck {
    pub title: String,
    pub master: String,
    pub master_path: String,
    pub slides: Vec<PresentSlide>,
    pub built_at_ms: u64,
    /// Present when a previous Render-Full produced `present-master.html`.
    pub full: Option<PresentFullView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentBuild {
    pub decision: Decision,
    pub run: AgentRun,
    pub deck: PresentDeck,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentFull {
    pub decision: Decision,
    /// The master-check run, when the model answered.
    pub run: Option<AgentRun>,
    pub url: String,
    pub built_at_ms: u64,
    /// Set when the model's master check failed and the existing master was
    /// rendered instead.
    pub warning: Option<String>,
}

/// One selected slide rendered by Quarto for the real slide preview.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentSlidePreview {
    /// Path relative to the loopback preview server.
    pub url: String,
    pub built_at_ms: u64,
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreviewManifest {
    slide: String,
    fingerprint: String,
    built_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    version: u32,
    title: String,
    master: String,
    slides: Vec<ManifestSlide>,
    built_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestSlide {
    file: String,
    title: String,
}

#[derive(Debug, Deserialize)]
struct LlmDeck {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    master: Option<String>,
    #[serde(default)]
    slides: Vec<LlmSlide>,
}

#[derive(Debug, Deserialize)]
struct LlmSlide {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    qmd: String,
}

/// Builds a deck from the model's JSON and writes it under `_site/<chapter>/`.
pub fn build(chapter: &Path, decision: &Decision) -> AppResult<PresentBuild> {
    let (run, answer) = agent_bridge::present_build(chapter, decision)?;
    let deck = write_deck(chapter, &answer)?;
    Ok(PresentBuild {
        decision: decision.clone(),
        run,
        deck,
    })
}

/// Loads the last generated deck, without calling the model.
pub fn load(chapter: &Path) -> AppResult<Option<PresentDeck>> {
    let site = match site_dir(chapter) {
        Ok(site) => site,
        Err(_) => return Ok(None),
    };
    let manifest_path = site.join(MANIFEST_FILE);
    if !manifest_path.is_file() {
        return Ok(None);
    }

    let text = fs::read_to_string(&manifest_path)
        .map_err(|err| AppError::new("io", format!("cannot read the present manifest: {err}")))?;
    let manifest: Manifest = serde_json::from_str(&text)
        .map_err(|err| AppError::new("badPresent", format!("the present manifest is invalid: {err}")))?;
    if manifest.version != 1 {
        return Ok(None);
    }

    if manifest.master != MASTER_FILE {
        return Ok(None);
    }
    let master = fs::read_to_string(site.join(MASTER_FILE)).map_err(|err| {
        AppError::new("badPresent", format!("cannot read {MASTER_FILE}: {err}"))
    })?;

    let mut slides = Vec::with_capacity(manifest.slides.len());
    for entry in &manifest.slides {
        let file = safe_slide_file(&entry.file)?;
        let qmd = fs::read_to_string(site.join(&file)).map_err(|err| {
            AppError::new("badPresent", format!("cannot read {file}: {err}"))
        })?;
        slides.push(PresentSlide {
            file,
            title: entry.title.clone(),
            qmd,
        });
    }

    let html = site.join(MASTER_HTML);
    let full = html.is_file().then(|| PresentFullView {
        url: present_url(chapter, MASTER_HTML),
        built_at_ms: file_ms(&html),
    });

    Ok(Some(PresentDeck {
        title: manifest.title,
        master,
        master_path: site.join(&manifest.master).to_string_lossy().into_owned(),
        slides,
        built_at_ms: manifest.built_at_ms,
        full,
    }))
}

/// Renders one generated slide with Quarto, using the master's frontmatter so
/// the preview matches the real deck. The title metadata is removed so Quarto
/// does not create an extra title slide.
///
/// The result is cached under `_site/<chapter>/present-preview.html` and keyed
/// by a hash of the preview master and the selected slide qmd.
pub fn render_slide_preview(
    chapter: &Path,
    slide_index: usize,
) -> AppResult<PresentSlidePreview> {
    let _guard = PREVIEW_LOCK
        .lock()
        .map_err(|_| AppError::new("presentPreview", "the preview lock is poisoned"))?;

    let deck = load(chapter)?
        .ok_or_else(|| AppError::new("noPresent", "build the Present deck first"))?;
    let slide = deck.slides.get(slide_index).ok_or_else(|| {
        AppError::new(
            "badSlide",
            format!(
                "slide {} does not exist; the deck has {} slide(s)",
                slide_index + 1,
                deck.slides.len()
            ),
        )
    })?;
    let site = site_dir(chapter)?;
    let master = fs::read_to_string(site.join(MASTER_FILE)).map_err(|err| {
        AppError::new(
            "badPresent",
            format!("cannot read {MASTER_FILE}: {err}"),
        )
    })?;

    let frontmatter = preview_frontmatter(&master);
    let preview_master = format!(
        "---\n{}\n---\n\n{{{{< include {} >}}}}\n",
        frontmatter.trim_end(),
        slide.file
    );
    let fingerprint = preview_fingerprint(&preview_master, &slide.qmd);
    let html_path = site.join(PREVIEW_HTML);
    let manifest_path = site.join(PREVIEW_MANIFEST_FILE);

    if html_path.is_file() {
        if let Ok(text) = fs::read_to_string(&manifest_path) {
            if let Ok(manifest) = serde_json::from_str::<PreviewManifest>(&text) {
                if manifest.slide == slide.file && manifest.fingerprint == fingerprint {
                    return Ok(PresentSlidePreview {
                        url: format!(
                            "{}?t={}",
                            present_url(chapter, PREVIEW_HTML),
                            manifest.built_at_ms
                        ),
                        built_at_ms: manifest.built_at_ms,
                        cached: true,
                    });
                }
            }
        }
    }

    ensure_site_project(&site)?;
    atomic_write(&site.join(PREVIEW_MASTER_FILE), preview_master.as_bytes())?;
    run_quarto_preview(&site, chapter)?;

    let built_at_ms = file_ms(&html_path);
    let manifest = PreviewManifest {
        slide: slide.file.clone(),
        fingerprint,
        built_at_ms,
    };
    let json = serde_json::to_vec_pretty(&manifest)
        .map_err(|err| AppError::new("io", format!("cannot encode the preview manifest: {err}")))?;
    atomic_write(&manifest_path, &json)?;

    Ok(PresentSlidePreview {
        url: format!("{}?t={built_at_ms}", present_url(chapter, PREVIEW_HTML)),
        built_at_ms,
        cached: false,
    })
}

/// Asks the model to review the master, writes the corrected master, then
/// renders the real Reveal.js deck with Quarto.
pub fn render_full(chapter: &Path, decision: &Decision) -> AppResult<PresentFull> {
    let deck = load(chapter)?
        .ok_or_else(|| AppError::new("noPresent", "build the Present deck first"))?;
    let site = site_dir(chapter)?;
    let slides: Vec<(String, String)> = deck
        .slides
        .iter()
        .map(|slide| (slide.file.clone(), slide.title.clone()))
        .collect();
    let files: Vec<String> = deck.slides.iter().map(|slide| slide.file.clone()).collect();

    let mut warning = None;
    let mut run = None;

    match agent_bridge::present_master(chapter, decision, &deck.master, &slides) {
        Ok((checked_run, answer)) => {
            match normalise_master(&answer, &deck.title, &files) {
                Ok((master, order)) => {
                    atomic_write(&site.join(MASTER_FILE), master.as_bytes())?;
                    write_manifest_ordered(&site, &deck.title, &slides, &order)?;
                    run = Some(checked_run);
                }
                Err(err) => {
                    warning = Some(format!(
                        "the model's master was not usable ({}); the previous master was rendered",
                        err.message
                    ));
                    run = Some(checked_run);
                }
            }
        }
        Err(err) => {
            warning = Some(format!(
                "the master check failed ({}); the previous master was rendered",
                err.message
            ));
        }
    }

    run_quarto(&site, chapter)?;
    let built_at_ms = file_ms(&site.join(MASTER_HTML));

    Ok(PresentFull {
        decision: decision.clone(),
        run,
        url: present_url(chapter, MASTER_HTML),
        built_at_ms,
        warning,
    })
}

/// Parses the model's JSON, validates it and writes the deck.
pub(crate) fn write_deck(chapter: &Path, raw: &str) -> AppResult<PresentDeck> {
    let (title, master, slides) = parse_deck(raw, chapter)?;
    let site = site_dir(chapter)?;
    fs::create_dir_all(&site)
        .map_err(|err| AppError::new("io", format!("cannot create {}: {err}", site.display())))?;
    ensure_plots_link(chapter, &site)?;

    let files: Vec<String> = slides.iter().map(|slide| slide.file.clone()).collect();

    // Write the new files first, then the manifest, then remove the old
    // slides. A failure before the manifest leaves the previous deck loadable.
    for slide in &slides {
        atomic_write(&site.join(&slide.file), slide.qmd.as_bytes())?;
    }
    atomic_write(&site.join(MASTER_FILE), master.as_bytes())?;

    let built_at_ms = now_ms();
    let manifest = Manifest {
        version: 1,
        title: title.clone(),
        master: MASTER_FILE.to_string(),
        slides: slides
            .iter()
            .map(|slide| ManifestSlide {
                file: slide.file.clone(),
                title: slide.title.clone(),
            })
            .collect(),
        built_at_ms,
    };
    let json = serde_json::to_vec_pretty(&manifest)
        .map_err(|err| AppError::new("io", format!("cannot encode the present manifest: {err}")))?;
    atomic_write(&site.join(MANIFEST_FILE), &json)?;

    // The deck is now complete; remove files that belonged to the old deck.
    clean_old_slides(&site, &files)?;
    let _ = fs::remove_file(site.join(MASTER_HTML));
    let _ = fs::remove_file(site.join(PREVIEW_MASTER_FILE));
    let _ = fs::remove_file(site.join(PREVIEW_HTML));
    let _ = fs::remove_file(site.join(PREVIEW_MANIFEST_FILE));

    Ok(PresentDeck {
        title,
        master,
        master_path: site.join(MASTER_FILE).to_string_lossy().into_owned(),
        slides,
        built_at_ms,
        full: None,
    })
}

fn parse_deck(raw: &str, chapter: &Path) -> AppResult<(String, String, Vec<PresentSlide>)> {
    let start = raw.find('{').ok_or_else(|| {
        AppError::new(
            "badPresent",
            "the model did not return a JSON object; nothing was written",
        )
    })?;
    let end = raw.rfind('}').ok_or_else(|| {
        AppError::new(
            "badPresent",
            "the model did not return a complete JSON object; nothing was written",
        )
    })?;
    if end <= start {
        return Err(AppError::new(
            "badPresent",
            "the model did not return a complete JSON object; nothing was written",
        ));
    }

    let deck: LlmDeck = serde_json::from_str(&raw[start..=end]).map_err(|err| {
        AppError::new(
            "badPresent",
            format!("the model's JSON deck is invalid: {err}"),
        )
    })?;

    if deck.slides.is_empty() {
        return Err(AppError::new(
            "emptyPresent",
            "the model returned no slides; nothing was written",
        ));
    }
    if deck.slides.len() > MAX_SLIDES {
        return Err(AppError::new(
            "presentTooLarge",
            format!(
                "the model returned {} slides; the limit is {MAX_SLIDES}",
                deck.slides.len()
            ),
        ));
    }

    let title = deck
        .title
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| chapter_title(chapter))
        .unwrap_or_else(|| "Present".to_string());

    let mut slides = Vec::with_capacity(deck.slides.len());
    let mut total = 0usize;

    for (index, llm) in deck.slides.into_iter().enumerate() {
        let mut qmd = strip_frontmatter(llm.qmd.trim()).trim().to_string();
        if qmd.is_empty() {
            return Err(AppError::new(
                "emptyPresent",
                format!("slide {} is empty; nothing was written", index + 1),
            ));
        }

        let slide_title = llm
            .title
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .or_else(|| heading_title(&qmd))
            .unwrap_or_else(|| format!("Slide {}", index + 1));

        if !qmd.starts_with('#') {
            qmd = format!("## {slide_title}\n\n{qmd}");
        }
        if qmd.contains("{{< include") {
            return Err(AppError::new(
                "badPresent",
                format!(
                    "slide {} contains an include shortcode; only the master may include slides",
                    index + 1
                ),
            ));
        }
        if has_executable_chunk(&qmd) {
            return Err(AppError::new(
                "badPresent",
                format!(
                    "slide {} contains an executable code chunk; the Present deck is static",
                    index + 1
                ),
            ));
        }

        total += qmd.chars().count();
        if total > MAX_DECK_CHARS {
            return Err(AppError::new(
                "presentTooLarge",
                format!("the deck is larger than {MAX_DECK_CHARS} characters"),
            ));
        }

        slides.push(PresentSlide {
            file: format!("{SLIDE_PREFIX}{}.qmd", index + 1),
            title: slide_title,
            qmd,
        });
    }

    let files: Vec<String> = slides.iter().map(|slide| slide.file.clone()).collect();
    let (master, order) =
        normalise_master(deck.master.as_deref().unwrap_or_default(), &title, &files)?;

    // Keep the slide list in the same order as the master's includes.
    let mut ordered = Vec::with_capacity(slides.len());
    for file in &order {
        if let Some(position) = slides.iter().position(|slide| &slide.file == file) {
            ordered.push(slides.remove(position));
        }
    }
    if ordered.len() != files.len() {
        return Err(AppError::new(
            "badPresent",
            "the master does not include every slide exactly once",
        ));
    }

    Ok((title, master, ordered))
}

/// Returns a valid master and the slide order it includes.
///
/// The model is allowed to write the master, but the app is the last gate:
/// missing frontmatter, missing `embed-resources`, missing/duplicate includes
/// or non-slide includes fall back to a deterministic master.
pub(crate) fn normalise_master(
    master: &str,
    title: &str,
    files: &[String],
) -> AppResult<(String, Vec<String>)> {
    let expected: Vec<String> = files.to_vec();
    let fallback = || fallback_master(title, &expected);

    let trimmed = master.trim();
    if !trimmed.starts_with("---") {
        return Ok((fallback(), expected));
    }

    let Some((frontmatter, body)) = split_frontmatter(trimmed) else {
        return Ok((fallback(), expected));
    };
    if !frontmatter.to_ascii_lowercase().contains("revealjs") {
        return Ok((fallback(), expected));
    }

    let mut frontmatter = frontmatter.to_string();
    if !frontmatter
        .to_ascii_lowercase()
        .contains("embed-resources")
    {
        if !frontmatter.ends_with('\n') {
            frontmatter.push('\n');
        }
        frontmatter.push_str("embed-resources: true\n");
    }

    let order = match parse_includes(body) {
        Some(order) if order.len() == expected.len() => {
            let mut sorted = order.clone();
            sorted.sort();
            let mut wanted = expected.clone();
            wanted.sort();
            if sorted == wanted {
                order
            } else {
                return Ok((fallback(), expected));
            }
        }
        _ => return Ok((fallback(), expected)),
    };

    let mut out = String::from("---\n");
    out.push_str(frontmatter.trim_end());
    out.push_str("\n---\n\n");
    out.push_str(body.trim());
    out.push('\n');

    Ok((out, order))
}

fn fallback_master(title: &str, files: &[String]) -> String {
    let mut out = String::from("---\n");
    out.push_str(&format!("title: {}\n", yaml_string(title)));
    out.push_str("format: revealjs\n");
    out.push_str("embed-resources: true\n");
    out.push_str("---\n\n");
    for file in files {
        out.push_str(&format!("{{{{< include {file} >}}}}\n\n"));
    }
    out
}

/// Splits `--- frontmatter --- body` without touching `---` inside the body.
fn split_frontmatter(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix("---")?;
    let rest = rest.strip_prefix('\n').or_else(|| rest.strip_prefix("\r\n"))?;
    for (index, line) in rest.match_indices("---") {
        if line == "---" {
            let after = &rest[index + 3..];
            if let Some(after) = after.strip_prefix('\n').or_else(|| after.strip_prefix("\r\n")) {
                return Some((&rest[..index], after));
            }
        }
    }
    None
}

/// Extracts `{{< include present-slides-N.qmd >}}` lines in order. Returns
/// `None` if any other shortcode/include is present.
fn parse_includes(body: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        if !line.starts_with("{{<") {
            continue;
        }
        let inner = line.strip_prefix("{{<")?.strip_suffix(">}}")?.trim();
        let mut parts = inner.split_whitespace();
        if parts.next()? != "include" {
            return None;
        }
        let file = parts.next()?.trim_matches(|c| c == '"' || c == '\'');
        if !is_slide_file(file) {
            return None;
        }
        if parts.next().is_some() {
            return None;
        }
        out.push(file.to_string());
    }
    Some(out)
}

fn is_slide_file(name: &str) -> bool {
    let Some(rest) = name.strip_prefix(SLIDE_PREFIX) else {
        return false;
    };
    let Some(number) = rest.strip_suffix(".qmd") else {
        return false;
    };
    !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())
}

fn safe_slide_file(name: &str) -> AppResult<String> {
    if is_slide_file(name) {
        Ok(name.to_string())
    } else {
        Err(AppError::new(
            "badPresent",
            format!("the present manifest names an invalid slide file: {name}"),
        ))
    }
}

fn clean_old_slides(site: &Path, keep: &[String]) -> AppResult<()> {
    let entries = match fs::read_dir(site) {
        Ok(entries) => entries,
        Err(_) => return Ok(()),
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(SLIDE_PREFIX) && name.ends_with(".qmd") && !keep.contains(&name) {
            let _ = fs::remove_file(entry.path());
        }
    }
    Ok(())
}

fn ensure_plots_link(chapter: &Path, site: &Path) -> AppResult<()> {
    let link = site.join("plots");
    let target = chapter
        .canonicalize()
        .map_err(|err| AppError::new("io", format!("cannot resolve the chapter: {err}")))?
        .join("plots");

    match fs::symlink_metadata(&link) {
        Ok(meta) if meta.file_type().is_symlink() => {
            let current = fs::read_link(&link).ok();
            if current.as_deref() == Some(target.as_path()) {
                return Ok(());
            }
            fs::remove_file(&link)
                .map_err(|err| AppError::new("io", format!("cannot replace {}: {err}", link.display())))?;
        }
        Ok(_) => return Ok(()),
        Err(_) => {}
    }

    std::os::unix::fs::symlink(&target, &link).map_err(|err| {
        AppError::new(
            "io",
            format!("cannot link {} to {}: {err}", link.display(), target.display()),
        )
    })
}

pub(crate) fn write_manifest_ordered(
    site: &Path,
    title: &str,
    slides: &[(String, String)],
    order: &[String],
) -> AppResult<()> {
    let mut ordered = Vec::with_capacity(order.len());
    for file in order {
        if let Some((_, slide_title)) = slides.iter().find(|(name, _)| name == file) {
            ordered.push(ManifestSlide {
                file: file.clone(),
                title: slide_title.clone(),
            });
        }
    }
    let manifest = Manifest {
        version: 1,
        title: title.to_string(),
        master: MASTER_FILE.to_string(),
        slides: ordered,
        built_at_ms: now_ms(),
    };
    let json = serde_json::to_vec_pretty(&manifest)
        .map_err(|err| AppError::new("io", format!("cannot encode the present manifest: {err}")))?;
    atomic_write(&site.join(MANIFEST_FILE), &json)?;
    Ok(())
}

/// The generated site is its own Quarto project. Without this, Quarto walks up
/// to the study root's `_quarto.yml`, scans every `chapter*/*.qmd` (including
/// the audit log) and fails on an `{{< include >}}` it finds in a logged deck.
fn ensure_site_project(site: &Path) -> AppResult<()> {
    let path = site.join(SITE_PROJECT_FILE);
    let current = fs::read_to_string(&path).unwrap_or_default();
    if current != SITE_PROJECT {
        atomic_write(&path, SITE_PROJECT.as_bytes())?;
    }
    Ok(())
}

/// The preview master keeps the deck's format, theme and CSS, but drops the
/// title metadata so Quarto does not add a title slide before the selected one.
fn preview_frontmatter(master: &str) -> String {
    let Some((frontmatter, _)) = split_frontmatter(master) else {
        return "format: revealjs\nembed-resources: true".to_string();
    };

    let drop = ["title:", "subtitle:", "author:", "institute:", "date:"];
    let kept: Vec<&str> = frontmatter
        .lines()
        .filter(|line| {
            let trimmed = line.trim_start().to_ascii_lowercase();
            !drop.iter().any(|key| trimmed.starts_with(key))
        })
        .collect();
    let mut result = kept.join("\n").trim().to_string();
    if !result.to_ascii_lowercase().contains("revealjs") {
        result.push_str("\nformat: revealjs");
    }
    if !result.to_ascii_lowercase().contains("embed-resources") {
        result.push_str("\nembed-resources: true");
    }
    result
}

fn preview_fingerprint(master: &str, slide_qmd: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(master.as_bytes());
    hasher.update(b"\0");
    hasher.update(slide_qmd.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn run_quarto_preview(site: &Path, chapter: &Path) -> AppResult<()> {
    run_quarto_file(
        site,
        chapter,
        PREVIEW_MASTER_FILE,
        PREVIEW_HTML,
        &|_| {},
        &|| false,
    )?;

    let html_path = site.join(PREVIEW_HTML);
    let html = fs::read_to_string(&html_path).map_err(|err| {
        AppError::new(
            "presentPreview",
            format!("cannot read the rendered slide: {err}"),
        )
    })?;
    let html = inject_preview_css(&html);
    atomic_write(&html_path, html.as_bytes())
}

fn inject_preview_css(html: &str) -> String {
    if let Some(index) = html.find("</head>") {
        format!("{}{}{}", &html[..index], PREVIEW_CSS, &html[index..])
    } else {
        format!("{PREVIEW_CSS}{html}")
    }
}

fn run_quarto(site: &Path, chapter: &Path) -> AppResult<()> {
    run_quarto_with(site, chapter, &|_| {}, &|| false)
}

/// Runs Quarto with progress callbacks so the Present console can show the
/// render phase and stop the child when the user cancels.
pub(crate) fn run_quarto_with(
    site: &Path,
    chapter: &Path,
    progress: &dyn Fn(&str),
    cancelled: &dyn Fn() -> bool,
) -> AppResult<()> {
    run_quarto_file(
        site,
        chapter,
        MASTER_FILE,
        MASTER_HTML,
        progress,
        cancelled,
    )
}

fn run_quarto_file(
    site: &Path,
    chapter: &Path,
    input: &str,
    output: &str,
    progress: &dyn Fn(&str),
    cancelled: &dyn Fn() -> bool,
) -> AppResult<()> {
    ensure_site_project(site)?;
    let mut command = Command::new("quarto");
    command
        .arg("render")
        .arg(input)
        .arg("--to")
        .arg("revealjs")
        .arg("--no-execute")
        .arg("--output")
        .arg(output)
        .arg("--log-level")
        .arg("warning")
        .current_dir(site)
        .env_clear()
        .env("PATH", tool_path())
        .env("HOME", std::env::var("HOME").unwrap_or_default())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    progress("Rendering with Quarto…");
    let started = Instant::now();
    let mut child = command.spawn().map_err(|err| {
        AppError::new(
            "presentRender",
            format!("cannot start quarto: {err}. Is Quarto installed?"),
        )
    })?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let out_handle = std::thread::spawn(move || read_capped(stdout_pipe));
    let err_handle = std::thread::spawn(move || read_capped(stderr_pipe));

    let timeout = Duration::from_secs(RENDER_TIMEOUT_SECONDS);
    let mut timed_out = false;
    let mut was_cancelled = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if cancelled() {
                    let _ = child.kill();
                    let _ = child.wait();
                    was_cancelled = true;
                    break None;
                }
                if started.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    timed_out = true;
                    break None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(err) => {
                return Err(AppError::new(
                    "presentRender",
                    format!("cannot wait for quarto: {err}"),
                ))
            }
        }
    };

    let (stdout, _) = out_handle.join().unwrap_or_default();
    let (stderr, _) = err_handle.join().unwrap_or_default();
    let code = status.and_then(|status| status.code());

    if was_cancelled {
        return Err(AppError::new("cancelled", "the render was cancelled"));
    }
    if timed_out {
        return Err(AppError::new(
            "presentRender",
            format!(
                "quarto did not finish within {RENDER_TIMEOUT_SECONDS}s. {}",
                stderr.trim()
            ),
        ));
    }
    if code != Some(0) {
        return Err(AppError::new(
            "presentRender",
            format!(
                "quarto failed (exit {}). {}{}",
                code.map(|c| c.to_string())
                    .unwrap_or_else(|| "none".to_string()),
                stdout.trim(),
                if stderr.trim().is_empty() {
                    String::new()
                } else {
                    format!("\n{}", stderr.trim())
                }
            ),
        ));
    }

    let html_path = site.join(output);
    let meta = fs::metadata(&html_path).map_err(|err| {
        AppError::new(
            "presentRender",
            format!("quarto did not write {}: {err}", html_path.display()),
        )
    })?;
    if meta.len() > MAX_HTML_BYTES {
        return Err(AppError::new(
            "presentRender",
            format!(
                "the rendered deck is {} bytes; the limit is {MAX_HTML_BYTES}",
                meta.len()
            ),
        ));
    }

    let html = fs::read_to_string(&html_path).map_err(|err| {
        AppError::new(
            "presentRender",
            format!("cannot read the rendered deck: {err}"),
        )
    })?;
    let chapter_name = chapter_name(chapter)?;
    let rewritten = rewrite_plot_paths(&html, &chapter_name);
    atomic_write(&html_path, rewritten.as_bytes())?;
    progress(&format!("Rendered {output}"));

    Ok(())
}

/// The rendered HTML must fetch `plots/…` from the preview server's plot route,
/// because it is served from `/present/<chapter>/`.
fn rewrite_plot_paths(html: &str, chapter: &str) -> String {
    let prefix = format!("/plots/{chapter}/");
    html.replace("src=\"plots/", &format!("src=\"{prefix}"))
        .replace("href=\"plots/", &format!("href=\"{prefix}"))
        .replace("data-src=\"plots/", &format!("data-src=\"{prefix}"))
        .replace("poster=\"plots/", &format!("poster=\"{prefix}"))
}

pub(crate) fn site_dir(chapter: &Path) -> AppResult<PathBuf> {
    let chapter = chapter.canonicalize().map_err(|err| {
        AppError::new(
            "io",
            format!("cannot resolve {}: {err}", chapter.display()),
        )
    })?;
    let study = chapter.parent().ok_or_else(|| {
        AppError::new(
            "notADirectory",
            format!("{} has no study root", chapter.display()),
        )
    })?;
    let name = chapter
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AppError::new("io", "the chapter folder has no name"))?;
    Ok(study.join("_site").join(name))
}

pub(crate) fn present_url(chapter: &Path, file: &str) -> String {
    let name = chapter
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("chapter");
    format!("/present/{name}/{file}")
}

fn chapter_name(chapter: &Path) -> AppResult<String> {
    chapter
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.to_string())
        .ok_or_else(|| AppError::new("io", "the chapter folder has no name"))
}

fn chapter_title(chapter: &Path) -> Option<String> {
    let text = fs::read_to_string(chapter.join("instruct.qmd")).ok()?;
    let frontmatter = text.strip_prefix("---")?;
    let end = frontmatter.find("\n---")?;
    for line in frontmatter[..end].lines() {
        if let Some(value) = line.trim().strip_prefix("title:") {
            let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn heading_title(qmd: &str) -> Option<String> {
    qmd.lines()
        .find_map(|line| line.trim().strip_prefix("## "))
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn strip_frontmatter(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("---") else {
        return text;
    };
    let Some(rest) = rest.strip_prefix('\n').or_else(|| rest.strip_prefix("\r\n")) else {
        return text;
    };
    match rest.find("\n---") {
        Some(index) => {
            let after = &rest[index + 4..];
            after.strip_prefix('\n').unwrap_or(after)
        }
        None => text,
    }
}

fn has_executable_chunk(qmd: &str) -> bool {
    qmd.lines().any(|line| {
        let line = line.trim_start();
        line.starts_with("```{") || line.starts_with("~~~{")
    })
}

fn yaml_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn atomic_write(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let suffix = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp-{}-{suffix}", std::process::id()));
    fs::write(&tmp, bytes)
        .map_err(|err| AppError::new("io", format!("cannot write {}: {err}", tmp.display())))?;
    fs::rename(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        AppError::new("io", format!("cannot replace {}: {err}", path.display()))
    })
}

fn file_ms(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or_else(now_ms)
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

    fn chapter() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        fs::create_dir_all(chapter.join("plots")).unwrap();
        fs::create_dir_all(chapter.join("data")).unwrap();
        fs::create_dir_all(chapter.join("code")).unwrap();
        fs::write(
            chapter.join("instruct.qmd"),
            "---\ntitle: \"A study\"\n---\n\n# Instructions\n",
        )
        .unwrap();
        fs::write(chapter.join("present.qmd"), "# present\n").unwrap();
        for name in [
            "decisions.qmd",
            "scratchpad.qmd",
            "results.qmd",
            "draft.qmd",
            "publish.qmd",
        ] {
            fs::write(chapter.join(name), "").unwrap();
        }
        fs::write(chapter.join("dashboard.html"), "<html></html>").unwrap();
        tmp
    }

    fn deck_json(master: &str) -> String {
        serde_json::json!({
            "title": "My deck",
            "master": master,
            "slides": [
                {"title": "One", "qmd": "## One\n\nHello **world**."},
                {"title": "Two", "qmd": "## Two\n\n- a\n- b"}
            ]
        })
        .to_string()
    }

    #[test]
    fn parses_a_deck_and_assigns_slide_files() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        let master = "---\ntitle: My deck\nformat: revealjs\nembed-resources: true\n---\n\n{{< include present-slides-1.qmd >}}\n\n{{< include present-slides-2.qmd >}}\n";
        let (title, master, slides) = parse_deck(&deck_json(master), &chapter).unwrap();
        assert_eq!(title, "My deck");
        assert_eq!(slides.len(), 2);
        assert_eq!(slides[0].file, "present-slides-1.qmd");
        assert_eq!(slides[1].file, "present-slides-2.qmd");
        assert!(master.contains("present-slides-2.qmd"));
    }

    #[test]
    fn falls_back_when_the_master_omits_a_slide() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        let master = "---\ntitle: My deck\nformat: revealjs\n---\n\n{{< include present-slides-1.qmd >}}\n";
        let (_, master, slides) = parse_deck(&deck_json(master), &chapter).unwrap();
        assert_eq!(slides.len(), 2);
        assert!(master.contains("present-slides-2.qmd"));
        assert!(master.contains("embed-resources: true"));
    }

    #[test]
    fn writes_and_loads_a_deck() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        let master = "---\ntitle: My deck\nformat: revealjs\nembed-resources: true\n---\n\n{{< include present-slides-1.qmd >}}\n\n{{< include present-slides-2.qmd >}}\n";
        let deck = write_deck(&chapter, &deck_json(master)).unwrap();
        assert_eq!(deck.slides.len(), 2);
        assert!(chapter.join("../_site/chapter-01/present-master.qmd").is_file());

        let loaded = load(&chapter).unwrap().unwrap();
        assert_eq!(loaded.title, "My deck");
        assert_eq!(loaded.slides.len(), 2);
    }

    #[test]
    fn rejects_an_executable_slide() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        let raw = serde_json::json!({
            "title": "Bad",
            "slides": [{"title": "Code", "qmd": "## Code\n\n```{python}\nprint(1)\n```"}]
        })
        .to_string();
        assert!(parse_deck(&raw, &chapter).is_err());
    }

    #[test]
    #[ignore = "calls the real local model and Quarto"]
    fn builds_and_renders_with_the_real_agent() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        fs::write(
            chapter.join("present.qmd"),
            "# My talk\n\nTitle slide: \"Turbulence at Re_tau = 180\", CERFACS.\n\nSlide 2: why the baseline matters. Three bullets: wall scaling, reference case, validated against DNS.\n\nSlide 3: two columns. Left: the mean velocity profile plot. Right: three takeaways.\n\nClosing: thank you and CERFACS.\n",
        )
        .unwrap();
        fs::write(
            chapter.join("plots").join("velocity-profile.html"),
            "<html><body><h1>Velocity profile</h1></body></html>\n",
        )
        .unwrap();
        fs::write(
            chapter.join("results.qmd"),
            "# Results\n\n![Mean velocity profile](plots/velocity-profile.html){#fig-mean-velocity}\n",
        )
        .unwrap();

        let parameters = serde_json::json!({
            "agent": "opencode",
            "mode": "present",
            "task": "Build the Present deck",
            "timeout_seconds": 300,
        })
        .to_string();
        let decision = crate::decision_log::sign_new(
            &chapter,
            "decision",
            "Build the Present deck",
            &parameters,
        )
        .unwrap();
        let built = build(&chapter, &decision).unwrap();
        assert!(built.deck.slides.len() >= 2);
        assert!(chapter
            .join("../_site/chapter-01/present-master.qmd")
            .is_file());

        let parameters = serde_json::json!({
            "agent": "opencode",
            "mode": "present-full",
            "task": "Check the Present master",
            "timeout_seconds": 300,
        })
        .to_string();
        let decision = crate::decision_log::sign_new(
            &chapter,
            "decision",
            "Render the full Present deck",
            &parameters,
        )
        .unwrap();
        let full = render_full(&chapter, &decision).unwrap();
        assert!(full.url.contains("present-master.html"));
        assert!(chapter
            .join("../_site/chapter-01/present-master.html")
            .is_file());
    }

    #[test]
    fn rewrites_plot_paths_for_the_preview_server() {
        let html = r#"<img src="plots/a.png"><a href="plots/b.html">b</a>"#;
        let out = rewrite_plot_paths(html, "chapter-01");
        assert!(out.contains("src=\"/plots/chapter-01/a.png\""));
        assert!(out.contains("href=\"/plots/chapter-01/b.html\""));
    }

    #[test]
    fn the_preview_frontmatter_drops_the_title_slide_metadata() {
        let master = "---\ntitle: \"Talk\"\nsubtitle: \"Sub\"\nauthor: \"A\"\ninstitute: \"B\"\ndate: \"2026\"\nformat: revealjs\nembed-resources: true\nslide-number: true\n---\n\n{{< include present-slides-1.qmd >}}\n";
        let frontmatter = preview_frontmatter(master);
        for key in ["title:", "subtitle:", "author:", "institute:", "date:"] {
            assert!(
                !frontmatter
                    .lines()
                    .any(|line| line.trim_start().starts_with(key)),
                "{key} must be removed"
            );
        }
        assert!(frontmatter.contains("format: revealjs"));
        assert!(frontmatter.contains("embed-resources: true"));
        assert!(frontmatter.contains("slide-number: true"));
    }

    #[test]
    fn the_preview_frontmatter_adds_the_required_keys() {
        let frontmatter = preview_frontmatter("---\nformat: revealjs\n---\n");
        assert!(frontmatter.contains("embed-resources: true"));
    }

    #[test]
    fn the_preview_fingerprint_changes_with_the_slide() {
        let master = "---\nformat: revealjs\n---\n";
        assert_ne!(
            preview_fingerprint(master, "## A"),
            preview_fingerprint(master, "## B")
        );
    }

    #[test]
    fn the_site_project_is_written() {
        let tmp = tempfile::tempdir().unwrap();
        let site = tmp.path().join("_site").join("chapter-01");
        fs::create_dir_all(&site).unwrap();
        ensure_site_project(&site).unwrap();
        let text = fs::read_to_string(site.join(SITE_PROJECT_FILE)).unwrap();
        assert_eq!(text, SITE_PROJECT);
        assert!(text.contains("present-master.qmd"));
        assert!(text.contains("output-dir: ."));
    }

    #[test]
    fn the_preview_css_hides_reveal_chrome() {
        let html = "<html><head></head><body></body></html>";
        let out = inject_preview_css(html);
        assert!(out.contains("numtac-slide-preview"));
        assert!(out.contains(".reveal .controls"));
        assert!(out.find("numtac-slide-preview").unwrap() < out.find("</head>").unwrap());
    }
}
