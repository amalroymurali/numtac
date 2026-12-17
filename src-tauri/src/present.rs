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
const PREVIEW_PREFIX: &str = "present-preview-";
const RENDER_MASTER_FILE: &str = "present-render.qmd";
const FULL_MANIFEST_FILE: &str = "present-full.json";
const SITE_PROJECT_FILE: &str = "_quarto.yml";
const SITE_PROJECT: &str = "project:\n  type: default\n  output-dir: .\n  render:\n    - present-master.qmd\n";
const PREVIEW_CSS: &str = "<style id=\"numtac-slide-preview\">.reveal .controls,.reveal .progress,.reveal .slide-number{display:none!important}</style>";
const MAX_SLIDES: usize = 40;
const RENDER_TIMEOUT_SECONDS: u64 = 180;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
static PREVIEW_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentSlide {
    pub file: String,
    pub title: String,
    pub qmd: String,
    /// Included when Render-Full renders the deck.
    pub render: bool,
    /// The last Quarto render of this slide, if any.
    pub preview: Option<PresentSlideView>,
}

/// One slide's rendered HTML and whether it still matches the deck.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentSlideView {
    /// Path relative to the loopback preview server.
    pub url: String,
    pub built_at_ms: u64,
    /// The slide or the master changed since this render.
    pub stale: bool,
    /// Rendered with `embed-resources: true` (an old, very large HTML file).
    pub embedded: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentFullView {
    /// Path relative to the loopback preview server, e.g.
    /// `/present/chapter-01/present-master.html`.
    pub url: String,
    pub built_at_ms: u64,
    /// The master or the enabled slide selection changed since this render.
    pub stale: bool,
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

/// The result of rendering one slide on demand.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentSlidePreview {
    /// Path relative to the loopback preview server.
    pub url: String,
    pub built_at_ms: u64,
    /// Always false: new renders are not self-contained.
    pub embedded: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreviewManifest {
    slide: String,
    fingerprint: String,
    built_at_ms: u64,
}

/// The enabled selection used for the last Render-Full, so the app can tell
/// whether that HTML still matches the current deck and selection.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FullManifest {
    selection: Vec<String>,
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
    /// Defaults to true so manifests written before the toggle stay complete.
    #[serde(default = "default_true")]
    render: bool,
}

fn default_true() -> bool {
    true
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
    let Some(manifest) = read_manifest(&site)? else {
        return Ok(None);
    };
    if manifest.version != 1 {
        return Ok(None);
    }

    if manifest.master != MASTER_FILE {
        return Ok(None);
    }
    let master = fs::read_to_string(site.join(MASTER_FILE)).map_err(|err| {
        AppError::new("badPresent", format!("cannot read {MASTER_FILE}: {err}"))
    })?;
    let template = localise_theme_paths(&site, &slide_template(&master));

    let mut slides = Vec::with_capacity(manifest.slides.len());
    for entry in &manifest.slides {
        let file = safe_slide_file(&entry.file)?;
        let qmd = fs::read_to_string(site.join(&file)).map_err(|err| {
            AppError::new("badPresent", format!("cannot read {file}: {err}"))
        })?;
        let preview = load_slide_preview(chapter, &site, &template, &file, &qmd)?;
        slides.push(PresentSlide {
            file,
            title: entry.title.clone(),
            qmd,
            render: entry.render,
            preview,
        });
    }

    let html = site.join(MASTER_HTML);
    let enabled: Vec<String> = slides
        .iter()
        .filter(|slide| slide.render)
        .map(|slide| slide.file.clone())
        .collect();
    let full = html.is_file().then(|| {
        let built_at_ms = file_ms(&html);
        PresentFullView {
            url: present_url(chapter, MASTER_HTML),
            built_at_ms,
            stale: full_is_stale(&site, &enabled, built_at_ms, manifest.built_at_ms),
        }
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

/// Enables or disables one slide for Render-Full, then returns the reloaded
/// deck so previews and full-deck staleness are recomputed.
pub fn set_slide_render(
    chapter: &Path,
    slide_file: &str,
    render: bool,
) -> AppResult<PresentDeck> {
    let slide_file = safe_slide_file(slide_file)?;
    let site = site_dir(chapter)?;
    let mut manifest = read_manifest(&site)?
        .ok_or_else(|| AppError::new("noPresent", "build the Present deck first"))?;
    let entry = manifest
        .slides
        .iter_mut()
        .find(|entry| entry.file == slide_file)
        .ok_or_else(|| {
            AppError::new("badSlide", format!("the deck has no slide {slide_file}"))
        })?;
    if entry.render != render {
        entry.render = render;
        let json = serde_json::to_vec_pretty(&manifest).map_err(|err| {
            AppError::new("io", format!("cannot encode the present manifest: {err}"))
        })?;
        atomic_write(&site.join(MANIFEST_FILE), &json)?;
    }
    load(chapter)?.ok_or_else(|| AppError::new("noPresent", "build the Present deck first"))
}

fn read_manifest(site: &Path) -> AppResult<Option<Manifest>> {
    let path = site.join(MANIFEST_FILE);
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)
        .map_err(|err| AppError::new("io", format!("cannot read the present manifest: {err}")))?;
    let manifest = serde_json::from_str::<Manifest>(&text)
        .map_err(|err| AppError::new("badPresent", format!("the present manifest is invalid: {err}")))?;
    Ok(Some(manifest))
}

/// `present-slides-3.qmd` → `3`. The preview artifacts share the number.
fn preview_stem(slide_file: &str) -> AppResult<&str> {
    let stem = slide_file
        .strip_prefix(SLIDE_PREFIX)
        .and_then(|rest| rest.strip_suffix(".qmd"))
        .filter(|stem| !stem.is_empty() && stem.chars().all(|c| c.is_ascii_digit()))
        .ok_or_else(|| {
            AppError::new(
                "badPresent",
                format!("the present manifest names an invalid slide file: {slide_file}"),
            )
        })?;
    Ok(stem)
}

fn preview_names(slide_file: &str) -> AppResult<(String, String)> {
    let stem = preview_stem(slide_file)?;
    Ok((
        format!("{PREVIEW_PREFIX}{stem}.html"),
        format!("{PREVIEW_PREFIX}{stem}.json"),
    ))
}

/// Wraps a slide body in the deck template. Every slide file is a complete
/// Quarto document, not a fragment: opening or rendering it alone must produce
/// the same slide as the master render.
fn slide_document(template: &str, body: &str) -> String {
    format!(
        "---\n{}\n---\n\n{}\n",
        template.trim_end(),
        body.trim()
    )
}

/// Returns the slide body, dropping any frontmatter the model or an older
/// build put in the file.
pub(crate) fn slide_body(qmd: &str) -> &str {
    split_frontmatter(qmd)
        .map(|(_, body)| body)
        .unwrap_or(qmd)
        .trim()
}

/// Rewrites a slide with the current deck template while keeping its body.
fn sync_slide_document(qmd: &str, template: &str) -> String {
    slide_document(template, slide_body(qmd))
}

/// Makes every slide file carry the current master template. This runs before
/// Render-Full so a master check that changes the theme, CSS or reveal options
/// also changes the standalone slide renders.
fn sync_slide_templates(site: &Path, template: &str, files: &[String]) -> AppResult<()> {
    for file in files {
        let path = site.join(file);
        let qmd = fs::read_to_string(&path).map_err(|err| {
            AppError::new(
                "badPresent",
                format!("cannot read the slide {file}: {err}"),
            )
        })?;
        let synced = sync_slide_document(&qmd, template);
        if synced != qmd {
            atomic_write(&path, synced.as_bytes())?;
        }
    }
    Ok(())
}

fn load_slide_preview(
    chapter: &Path,
    site: &Path,
    template: &str,
    slide_file: &str,
    qmd: &str,
) -> AppResult<Option<PresentSlideView>> {
    let (html_name, manifest_name) = preview_names(slide_file)?;
    let html = site.join(&html_name);
    if !html.is_file() {
        return Ok(None);
    }

    let fingerprint = preview_fingerprint(template, qmd);
    let manifest = fs::read_to_string(site.join(&manifest_name))
        .ok()
        .and_then(|text| serde_json::from_str::<PreviewManifest>(&text).ok());
    let stem = preview_stem(slide_file)?;
    // New previews render the slide file itself, so Quarto writes
    // `present-slides-N_files`. Older previews used a generated
    // `present-preview-N.qmd` and `present-preview-N_files`; accept either when
    // deciding whether an HTML file is self-contained.
    let embedded = !site
        .join(format!("{SLIDE_PREFIX}{stem}_files"))
        .is_dir()
        && !site
            .join(format!("{PREVIEW_PREFIX}{stem}_files"))
            .is_dir();

    Ok(Some(match manifest {
        Some(manifest) if manifest.slide == slide_file => PresentSlideView {
            url: present_url(chapter, &html_name),
            built_at_ms: manifest.built_at_ms,
            stale: manifest.fingerprint != fingerprint,
            embedded,
        },
        _ => PresentSlideView {
            url: present_url(chapter, &html_name),
            built_at_ms: file_ms(&html),
            stale: true,
            embedded,
        },
    }))
}

fn full_is_stale(
    site: &Path,
    enabled: &[String],
    built_at_ms: u64,
    deck_built_at_ms: u64,
) -> bool {
    if built_at_ms < deck_built_at_ms {
        return true;
    }
    // A deck rendered with embed-resources: true has no support folder and is
    // far too heavy for the in-app preview; treat it as stale and rebuild it.
    if !site.join("present-render_files").is_dir() {
        return true;
    }
    let manifest = fs::read_to_string(site.join(FULL_MANIFEST_FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<FullManifest>(&text).ok());
    let Some(manifest) = manifest else {
        return true;
    };
    let mut wanted = enabled.to_vec();
    wanted.sort();
    let mut rendered = manifest.selection.clone();
    rendered.sort();
    wanted != rendered
}

pub(crate) fn write_full_manifest(
    site: &Path,
    enabled: &[String],
    built_at_ms: u64,
) -> AppResult<()> {
    let manifest = FullManifest {
        selection: enabled.to_vec(),
        built_at_ms,
    };
    let json = serde_json::to_vec_pretty(&manifest)
        .map_err(|err| AppError::new("io", format!("cannot encode the full manifest: {err}")))?;
    atomic_write(&site.join(FULL_MANIFEST_FILE), &json)
}

/// Renders one generated slide with Quarto. The slide file is a complete
/// document carrying the deck template, so this render is exactly the slide as
/// it appears in the full deck. Rendering is explicit: selecting a slide never
/// calls this function.
///
/// The result is cached per slide under `_site/<chapter>/present-preview-N.html`
/// and keyed by a hash of the deck template and the slide qmd.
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

    // Keep the standalone slide in step with a master that was edited since the
    // build, then render that very file.
    let template = localise_theme_paths(&site, &slide_template(&master));
    let qmd = sync_slide_document(&slide.qmd, &template);
    let fingerprint = preview_fingerprint(&template, &qmd);
    let (html_name, manifest_name) = preview_names(&slide.file)?;
    let html_path = site.join(&html_name);
    let manifest_path = site.join(&manifest_name);

    // The slide file itself is the preview source: upgrade an older fragment
    // even when its cached HTML happens to be current.
    let slide_path = site.join(&slide.file);
    if qmd != slide.qmd {
        atomic_write(&slide_path, qmd.as_bytes())?;
    }

    if html_path.is_file() {
        if let Ok(text) = fs::read_to_string(&manifest_path) {
            if let Ok(manifest) = serde_json::from_str::<PreviewManifest>(&text) {
                if manifest.slide == slide.file && manifest.fingerprint == fingerprint {
                    return Ok(PresentSlidePreview {
                        url: present_url(chapter, &html_name),
                        built_at_ms: manifest.built_at_ms,
                        embedded: false,
                    });
                }
            }
        }
    }

    ensure_site_project(&site)?;
    run_quarto_preview(&site, chapter, &slide.file, &html_name)?;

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
        url: present_url(chapter, &html_name),
        built_at_ms,
        embedded: false,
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
    let manifest_slides: Vec<(String, String, bool)> = deck
        .slides
        .iter()
        .map(|slide| (slide.file.clone(), slide.title.clone(), slide.render))
        .collect();
    let files: Vec<String> = deck.slides.iter().map(|slide| slide.file.clone()).collect();
    let enabled: Vec<String> = deck
        .slides
        .iter()
        .filter(|slide| slide.render)
        .map(|slide| slide.file.clone())
        .collect();
    if enabled.is_empty() {
        return Err(AppError::new(
            "badPresent",
            "enable at least one slide before Render-Full",
        ));
    }

    let mut warning = None;
    let mut run = None;

    match agent_bridge::present_master(chapter, decision, &deck.master, &slides) {
        Ok((checked_run, answer)) => {
            match normalise_master(&answer, &deck.title, &files) {
                Ok((master, order)) => {
                    atomic_write(&site.join(MASTER_FILE), master.as_bytes())?;
                    write_manifest_ordered(&site, &deck.title, &manifest_slides, &order)?;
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

    run_quarto(&site, chapter, &enabled)?;
    let built_at_ms = file_ms(&site.join(MASTER_HTML));
    write_full_manifest(&site, &enabled, built_at_ms)?;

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

    // A rebuild keeps each slide's render toggle when the file survives, so a
    // subset survives iterating on present.qmd. New slides start enabled.
    let previous = read_manifest(&site).ok().flatten();
    let keep_render = |file: &str| {
        previous
            .as_ref()
            .and_then(|manifest| manifest.slides.iter().find(|entry| entry.file == file))
            .map(|entry| entry.render)
            .unwrap_or(true)
    };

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
                render: keep_render(&slide.file),
            })
            .collect(),
        built_at_ms,
    };
    let json = serde_json::to_vec_pretty(&manifest)
        .map_err(|err| AppError::new("io", format!("cannot encode the present manifest: {err}")))?;
    atomic_write(&site.join(MANIFEST_FILE), &json)?;

    // The deck is now complete; remove files that belonged to the old deck.
    clean_old_slides(&site, &files)?;
    clean_legacy_preview_sources(&site);
    let _ = fs::remove_file(site.join(MASTER_HTML));
    let _ = fs::remove_file(site.join(FULL_MANIFEST_FILE));
    let _ = fs::remove_file(site.join(RENDER_MASTER_FILE));
    for folder in ["present-render_files", "present-master_files"] {
        let _ = fs::remove_dir_all(site.join(folder));
    }
    // Older builds used one shared preview file.
    let _ = fs::remove_file(site.join("present-preview.qmd"));
    let _ = fs::remove_file(site.join("present-preview.html"));
    let _ = fs::remove_file(site.join("present-preview.json"));

    load(chapter)?.ok_or_else(|| {
        AppError::new("badPresent", "the deck was written but cannot be loaded back")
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

    let mut bodies = Vec::with_capacity(deck.slides.len());

    for (index, llm) in deck.slides.into_iter().enumerate() {
        let mut body = strip_frontmatter(llm.qmd.trim()).trim().to_string();
        if body.is_empty() {
            return Err(AppError::new(
                "emptyPresent",
                format!("slide {} is empty; nothing was written", index + 1),
            ));
        }

        let slide_title = llm
            .title
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .or_else(|| heading_title(&body))
            .unwrap_or_else(|| format!("Slide {}", index + 1));

        if !body.starts_with('#') {
            body = format!("## {slide_title}\n\n{body}");
        }
        if body.contains("{{< include") {
            return Err(AppError::new(
                "badPresent",
                format!(
                    "slide {} contains an include shortcode; only the master may include slides",
                    index + 1
                ),
            ));
        }
        if has_executable_chunk(&body) {
            return Err(AppError::new(
                "badPresent",
                format!(
                    "slide {} contains an executable code chunk; the Present deck is static",
                    index + 1
                ),
            ));
        }

        bodies.push((slide_title, body));
    }

    let files: Vec<String> = (1..=bodies.len())
        .map(|number| format!("{SLIDE_PREFIX}{number}.qmd"))
        .collect();
    let (master, order) =
        normalise_master(deck.master.as_deref().unwrap_or_default(), &title, &files)?;
    let site = site_dir(chapter)?;
    let _ = fs::create_dir_all(&site);
    let template = localise_theme_paths(&site, &slide_template(&master));

    // Every slide is written as a complete document with the master's template.
    // The master includes the same files; Quarto merges the identical
    // frontmatter, so the deck and the standalone render share one template.
    let mut slides: Vec<PresentSlide> = bodies
        .into_iter()
        .enumerate()
        .map(|(index, (slide_title, body))| PresentSlide {
            file: files[index].clone(),
            title: slide_title,
            qmd: slide_document(&template, &body),
            render: true,
            preview: None,
        })
        .collect();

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
/// missing frontmatter, missing `format: revealjs`, missing/duplicate includes
/// or non-slide includes fall back to a deterministic master. `embed-resources`
/// is always forced to `false`, and every slide is rewritten with this
/// frontmatter afterwards.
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

    // The in-app deck is never self-contained: a 98 MB HTML file is re-parsed
    // on every load. The master and every slide share `embed-resources: false`
    // so a manual master render and a standalone slide render behave alike.
    let frontmatter = embed_false(frontmatter);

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
    out.push_str("embed-resources: false\n");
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
        if !line.trim().starts_with("{{<") {
            continue;
        }
        out.push(include_file(line)?);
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

/// Older builds rendered a generated `present-preview-N.qmd` instead of the
/// slide file. Remove those sources and their support folders; the HTML and its
/// manifest stay until they are re-rendered and are marked stale by the new
/// fingerprint.
fn clean_legacy_preview_sources(site: &Path) {
    let Ok(entries) = fs::read_dir(site) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(PREVIEW_PREFIX) {
            continue;
        }
        if name.ends_with(".qmd") {
            let _ = fs::remove_file(entry.path());
        } else if name.ends_with("_files") {
            let _ = fs::remove_dir_all(entry.path());
        }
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
            if let Ok(stem) = preview_stem(&name) {
                for extension in ["qmd", "html", "json"] {
                    let _ = fs::remove_file(site.join(format!("{PREVIEW_PREFIX}{stem}.{extension}")));
                }
                let _ = fs::remove_dir_all(site.join(format!("{PREVIEW_PREFIX}{stem}_files")));
                let _ = fs::remove_dir_all(site.join(format!("{SLIDE_PREFIX}{stem}_files")));
            }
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
    slides: &[(String, String, bool)],
    order: &[String],
) -> AppResult<()> {
    let mut ordered = Vec::with_capacity(order.len());
    for file in order {
        if let Some((_, slide_title, render)) = slides.iter().find(|(name, _, _)| name == file) {
            ordered.push(ManifestSlide {
                file: file.clone(),
                title: slide_title.clone(),
                render: *render,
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

/// The template every slide carries. It is the master's frontmatter without the
/// title-slide keys — those belong to the deck, and an included `title` would
/// override the master's title slide — and with inlining disabled for the
/// in-app render. Everything else (format, theme, CSS, includes, reveal
/// options) is copied verbatim, so a slide rendered alone uses exactly the same
/// template as the full deck.
fn slide_template(master: &str) -> String {
    let Some((frontmatter, _)) = split_frontmatter(master) else {
        return "format: revealjs\nembed-resources: false".to_string();
    };

    let kept = strip_title_slide_keys(frontmatter);
    let mut result = kept.join("\n").trim().to_string();
    if !result.to_ascii_lowercase().contains("revealjs") {
        if !result.is_empty() {
            result.push('\n');
        }
        result.push_str("format: revealjs");
    }
    embed_false(&result)
}

/// Only a top-level key starts the title slide. A nested `title:` (for example
/// inside a `format` block) must stay in the template.
fn is_title_slide_key(line: &str) -> bool {
    if line.trim_start().len() != line.len() {
        return false;
    }
    let key = line
        .split(':')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    matches!(
        key.as_str(),
        "title" | "subtitle" | "author" | "institute" | "date"
    )
}

/// Removes the title-slide keys and their YAML continuation lines (a list of
/// authors, a `|` block scalar, …). Only top-level keys start a new entry; an
/// indented line belongs to the key above it.
fn strip_title_slide_keys(frontmatter: &str) -> Vec<&str> {
    let mut kept = Vec::new();
    let mut skipping = false;
    for line in frontmatter.lines() {
        if !line.trim().is_empty() && line.trim_start().len() == line.len() {
            skipping = is_title_slide_key(line);
        }
        if !skipping {
            kept.push(line);
        }
    }
    kept
}

/// The in-app preview must not inline every plot as a base64 data URI. A 98 MB
/// single document is re-parsed by WebKit on every load; the loopback server
/// already serves `plots/` and the generated support folder.
fn embed_false(frontmatter: &str) -> String {
    let kept: Vec<&str> = frontmatter
        .lines()
        .filter(|line| {
            let trimmed = line.trim_start();
            let top_level = trimmed.len() == line.len();
            !(top_level
                && (trimmed.to_ascii_lowercase().starts_with("embed-resources:")
                    || trimmed.to_ascii_lowercase().starts_with("self-contained:")))
        })
        .collect();
    let mut result = kept.join("\n").trim().to_string();
    if !result.is_empty() {
        result.push('\n');
    }
    result.push_str("embed-resources: false");
    result
}

fn preview_fingerprint(master: &str, slide_qmd: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(master.as_bytes());
    hasher.update(b"\0");
    hasher.update(slide_qmd.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn run_quarto_preview(
    site: &Path,
    chapter: &Path,
    input: &str,
    output: &str,
) -> AppResult<()> {
    run_quarto_file(site, chapter, input, output, &|_| {}, &|| false)?;

    let html_path = site.join(output);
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

fn run_quarto(site: &Path, chapter: &Path, enabled: &[String]) -> AppResult<()> {
    run_quarto_with(site, chapter, enabled, &|_| {}, &|| false)
}

/// Runs Quarto with progress callbacks so the Present console can show the
/// render phase and stop the child when the user cancels. Only the enabled
/// slides are rendered: the master keeps every slide, but a filtered copy is
/// used when the scientist iterates on a subset.
pub(crate) fn run_quarto_with(
    site: &Path,
    chapter: &Path,
    enabled: &[String],
    progress: &dyn Fn(&str),
    cancelled: &dyn Fn() -> bool,
) -> AppResult<()> {
    let master = fs::read_to_string(site.join(MASTER_FILE)).map_err(|err| {
        AppError::new("badPresent", format!("cannot read {MASTER_FILE}: {err}"))
    })?;

    // The master may have been rewritten by the master check (or by hand)
    // since the build. Bring every slide file onto the current template before
    // the deck includes them, so the full render and the standalone renders
    // cannot disagree.
    let manifest = read_manifest(site)?
        .ok_or_else(|| AppError::new("noPresent", "build the Present deck first"))?;
    let files: Vec<String> = manifest
        .slides
        .iter()
        .map(|entry| safe_slide_file(&entry.file))
        .collect::<AppResult<Vec<_>>>()?;
    let template = localise_theme_paths(site, &slide_template(&master));
    sync_slide_templates(site, &template, &files)?;

    let render = render_master_text(site, &master, enabled)?;
    atomic_write(&site.join(RENDER_MASTER_FILE), render.as_bytes())?;
    run_quarto_file(
        site,
        chapter,
        RENDER_MASTER_FILE,
        MASTER_HTML,
        progress,
        cancelled,
    )
}

/// The render copy always sets `embed-resources: false`, even when the master
/// asks for a self-contained deck. Inlining plots produced 98 MB HTML files
/// that WebKit re-parsed on every load; the loopback server serves the plot
/// files and the generated support folder instead.
fn render_master_text(site: &Path, master: &str, enabled: &[String]) -> AppResult<String> {
    let (frontmatter, body) = split_frontmatter(master)
        .ok_or_else(|| AppError::new("badPresent", "the master has no frontmatter"))?;
    let body = filter_body_includes(body, enabled)?;
    Ok(format!(
        "---\n{}\n---\n\n{}",
        localise_theme_paths(site, &embed_false(frontmatter)),
        body.trim_end()
    ))
}

/// Quarto's revealjs resolves an absolute `theme:` path as a theme *name* under
/// `theme/` (it emits `theme/default/Users/.../x.scss.css`), so the deck loses
/// its theme. The preview server also only serves files inside
/// `_site/<chapter>/`, so a `css:` file that escapes the site 404s in the app.
/// Point `theme:` and `css:` entries at site-local symlinks for every file that
/// is absolute or resolves outside the site; entries already inside are left
/// untouched.
fn localise_theme_paths(site: &Path, frontmatter: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in frontmatter.lines() {
        let trimmed = line.trim_start();
        let indent = &line[..line.len() - trimmed.len()];
        let mut handled = false;
        for key in ["theme", "css"] {
            let prefix = format!("{key}:");
            if let Some(rest) = trimmed.strip_prefix(&prefix) {
                let value = rest.trim();
                if value.starts_with('[') && value.ends_with(']') {
                    let inner = &value[1..value.len() - 1];
                    let parts: Vec<String> = inner
                        .split(',')
                        .map(|part| localise_asset_entry(site, part.trim()))
                        .collect();
                    out.push(format!("{indent}{key}: [{}]", parts.join(", ")));
                } else {
                    out.push(format!(
                        "{indent}{key}: {}",
                        localise_asset_entry(site, value)
                    ));
                }
                handled = true;
                break;
            }
        }
        if !handled {
            out.push(line.to_string());
        }
    }
    out.join("\n")
}

fn localise_asset_entry(site: &Path, entry: &str) -> String {
    let unquoted = entry.trim_matches(|c| c == '"' || c == '\'');
    if unquoted.is_empty() {
        return entry.to_string();
    }
    let raw = Path::new(unquoted);
    let target = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        site.join(raw)
    };
    let Ok(resolved) = target.canonicalize() else {
        return entry.to_string();
    };
    if !resolved.is_file() {
        return entry.to_string();
    }
    let site_canon = site.canonicalize().unwrap_or_else(|_| site.to_path_buf());
    if resolved.starts_with(&site_canon) {
        return entry.to_string();
    }
    let ext = resolved
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("css");
    let mut hasher = Sha256::new();
    hasher.update(resolved.to_string_lossy().as_bytes());
    let digest = hasher.finalize();
    let hash: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    let name = format!("numtac-asset-{hash}.{ext}");
    let link = site.join(&name);
    if !link.exists() {
        if std::os::unix::fs::symlink(&resolved, &link).is_err() {
            let _ = fs::copy(&resolved, &link);
        }
    }
    name
}

fn filter_body_includes(body: &str, enabled: &[String]) -> AppResult<String> {
    for file in enabled {
        if !body
            .lines()
            .any(|line| include_file(line).as_deref() == Some(file.as_str()))
        {
            return Err(AppError::new(
                "badPresent",
                format!("the master does not include {file}"),
            ));
        }
    }

    let mut out = String::new();
    for line in body.lines() {
        if let Some(file) = include_file(line) {
            if !enabled.iter().any(|name| name == &file) {
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    Ok(out)
}

/// Extracts the file from one `{{< include present-slides-N.qmd >}}` line.
fn include_file(line: &str) -> Option<String> {
    let line = line.trim();
    let inner = line.strip_prefix("{{<")?.strip_suffix(">}}")?.trim();
    let mut parts = inner.split_whitespace();
    if parts.next()? != "include" {
        return None;
    }
    let file = parts.next()?.trim_matches(|c| c == '"' || c == '\'');
    if !is_slide_file(file) || parts.next().is_some() {
        return None;
    }
    Some(file.to_string())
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
    fs::metadata(&html_path).map_err(|err| {
        AppError::new(
            "presentRender",
            format!("quarto did not write {}: {err}", html_path.display()),
        )
    })?;

    let html = fs::read_to_string(&html_path).map_err(|err| {
        AppError::new(
            "presentRender",
            format!("cannot read the rendered deck: {err}"),
        )
    })?;
    let chapter_name = chapter_name(chapter)?;
    let rewritten = rewrite_plot_paths(&html, &chapter_name);
    let rewritten = lazy_resources(&rewritten);
    let rewritten = if output == MASTER_HTML {
        ensure_reveal_bridge(&rewritten)
    } else {
        rewritten
    };
    atomic_write(&html_path, rewritten.as_bytes())?;
    progress(&format!("Rendered {output}"));

    Ok(())
}

/// Lets the app navigate the already-loaded full deck instead of reloading a
/// separate HTML document for every slide selection.
const REVEAL_BRIDGE: &str = r#"<script id="numtac-reveal-bridge">
(function () {
  function normalise(text) {
    return String(text || '')
      .replace(/^\d+[.)]\s*/, '')
      .replace(/\s+/g, ' ')
      .trim();
  }
  function goToSlide(index, title) {
    if (typeof Reveal === 'undefined' || !Reveal.getSlides) return;
    var slides = Reveal.getSlides();
    var wanted = normalise(title);
    var found = -1;
    if (wanted) {
      for (var i = 0; i < slides.length; i += 1) {
        var heading = slides[i].querySelector('h1, h2, h3, h4, h5, h6');
        var text = heading ? normalise(heading.textContent) : '';
        if (
          text &&
          (text === wanted ||
            text.indexOf(wanted) >= 0 ||
            wanted.indexOf(text) >= 0)
        ) {
          found = i;
          break;
        }
      }
    }
    if (found < 0) {
      var numeric = Number(index);
      if (isFinite(numeric)) {
        found = Math.min(Math.max(numeric, 0), slides.length - 1);
      }
    }
    if (found >= 0) Reveal.slide(found);
  }
  window.addEventListener('message', function (event) {
    var data = event.data;
    if (!data || data.type !== 'numtac:reveal-slide') return;
    goToSlide(data.index, data.title);
  });
  window.numtacGoToSlide = goToSlide;
})();
</script>"#;

fn inject_reveal_bridge(html: &str) -> String {
    if let Some(index) = html.rfind("</body>") {
        format!("{}{}{}", &html[..index], REVEAL_BRIDGE, &html[index..])
    } else {
        format!("{html}{REVEAL_BRIDGE}")
    }
}

/// The bridge may already be in the file (the app wrote it) or missing (a
/// manual/agent `quarto render` overwrote it). Inject it at most once.
pub(crate) fn ensure_reveal_bridge(html: &str) -> String {
    if html.contains("numtac-reveal-bridge") {
        html.to_string()
    } else {
        inject_reveal_bridge(html)
    }
}

/// A deck with a plot per slide otherwise asks WebKit to build every plot
/// iframe at once. Lazy loading defers the off-screen ones until their slide
/// is shown.
fn lazy_resources(html: &str) -> String {
    let html = lazy_tag(html, "iframe", "loading=\"lazy\"");
    lazy_tag(&html, "img", "loading=\"lazy\" decoding=\"async\"")
}

fn lazy_tag(html: &str, name: &str, attrs: &str) -> String {
    let open = format!("<{name}");
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(position) = rest.find(&open) {
        let after = &rest[position..];
        let Some(end) = after.find('>') else {
            break;
        };
        let tag = &after[..=end];
        out.push_str(&rest[..position]);
        if tag.contains("loading=") {
            out.push_str(tag);
        } else {
            out.push_str(&open);
            out.push(' ');
            out.push_str(attrs);
            out.push_str(&tag[open.len()..]);
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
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

/// The Playwright print script, bundled into the binary and written to a temp
/// file for one export.
const PRINT_PDF_SCRIPT: &str = include_str!("../../scripts/print_pdf.py");

/// Exports an already-rendered Present HTML to PDF and opens it.
///
/// `slide` is `None` for the full deck (`present-master.html`) or a manifest
/// slide file (`present-slides-N.qmd`) for its single-slide render. The page is
/// loaded from the loopback preview server so `/plots/...` and the theme CSS
/// resolve exactly as they do in the app.
pub fn export_pdf(chapter: &Path, slide: Option<&str>, base_url: &str) -> AppResult<String> {
    let base = base_url.trim_end_matches('/');
    if !(base.starts_with("http://127.0.0.1:") || base.starts_with("http://localhost:")) {
        return Err(AppError::new(
            "badBaseUrl",
            "the PDF export needs the local preview server URL",
        ));
    }
    let site = site_dir(chapter)?;
    let (html, pdf_name) = match slide {
        Some(file) => {
            let file = safe_slide_file(file)?;
            let (html_name, _) = preview_names(&file)?;
            let stem = preview_stem(&file)?;
            (html_name, format!("{PREVIEW_PREFIX}{stem}.pdf"))
        }
        None => (MASTER_HTML.to_string(), "present-master.pdf".to_string()),
    };
    if !site.join(&html).is_file() {
        return Err(AppError::new(
            "notRendered",
            if slide.is_some() {
                "Render the slide first, then export its PDF."
            } else {
                "Render the full deck first, then export its PDF."
            },
        ));
    }
    let url = format!("{base}{}", present_url(chapter, &html));
    let pdf_path = site.join(&pdf_name);
    let script = std::env::temp_dir().join(format!("numtac-print-pdf-{}.py", std::process::id()));
    fs::write(&script, PRINT_PDF_SCRIPT).map_err(|err| {
        AppError::new("presentPdf", format!("cannot write the PDF script: {err}"))
    })?;
    let python = pdf_python();
    let output = Command::new(&python)
        .arg(&script)
        .arg(&url)
        .arg(&pdf_path)
        .current_dir(&site)
        .env("PATH", tool_path())
        .env("HOME", std::env::var("HOME").unwrap_or_default())
        .stdin(Stdio::null())
        .output()
        .map_err(|err| AppError::new("presentPdf", format!("cannot start {python}: {err}")))?;
    let _ = fs::remove_file(&script);
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim().lines().last().unwrap_or("no output");
        return Err(AppError::new(
            "presentPdf",
            format!("the PDF render failed: {detail}"),
        ));
    }
    if !pdf_path.is_file() {
        return Err(AppError::new(
            "presentPdf",
            "the PDF render finished but wrote no file",
        ));
    }
    if cfg!(target_os = "macos") {
        let _ = Command::new("open").arg(&pdf_path).spawn();
    }
    Ok(pdf_path.to_string_lossy().into_owned())
}

/// The Python that has Playwright. `NUMTAC_PDF_PYTHON` overrides it; the
/// project's plotting venv is the default; `python3` is the fallback.
fn pdf_python() -> String {
    if let Ok(custom) = std::env::var("NUMTAC_PDF_PYTHON") {
        let custom = custom.trim();
        if !custom.is_empty() {
            return custom.to_string();
        }
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let known = Path::new(&home).join("src/madhavam39/bin/python");
    if known.is_file() {
        return known.to_string_lossy().into_owned();
    }
    "python3".to_string()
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

pub(crate) fn file_ms(path: &Path) -> u64 {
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
        assert!(slides[0].qmd.starts_with("---\n"));
        assert!(slides[0].qmd.contains("format: revealjs"));
        assert!(slides[0].qmd.contains("## One"));
    }

    #[test]
    fn falls_back_when_the_master_omits_a_slide() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        let master = "---\ntitle: My deck\nformat: revealjs\n---\n\n{{< include present-slides-1.qmd >}}\n";
        let (_, master, slides) = parse_deck(&deck_json(master), &chapter).unwrap();
        assert_eq!(slides.len(), 2);
        assert!(master.contains("present-slides-2.qmd"));
        assert!(master.contains("embed-resources: false"));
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
    fn the_render_toggle_survives_a_rebuild() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        let master = "---\ntitle: My deck\nformat: revealjs\nembed-resources: true\n---\n\n{{< include present-slides-1.qmd >}}\n\n{{< include present-slides-2.qmd >}}\n";
        write_deck(&chapter, &deck_json(master)).unwrap();

        let updated = set_slide_render(&chapter, "present-slides-2.qmd", false).unwrap();
        assert!(updated.slides[0].render);
        assert!(!updated.slides[1].render);

        let rebuilt = write_deck(&chapter, &deck_json(master)).unwrap();
        assert!(rebuilt.slides[0].render);
        assert!(!rebuilt.slides[1].render, "the rebuild reset the toggle");
    }

    #[test]
    fn the_preview_is_stale_when_the_slide_changes() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        let master = "---\ntitle: My deck\nformat: revealjs\nembed-resources: true\n---\n\n{{< include present-slides-1.qmd >}}\n\n{{< include present-slides-2.qmd >}}\n";
        write_deck(&chapter, &deck_json(master)).unwrap();
        let site = site_dir(&chapter).unwrap();
        let master_text = fs::read_to_string(site.join(MASTER_FILE)).unwrap();
        let template = slide_template(&master_text);
        let qmd = fs::read_to_string(site.join("present-slides-1.qmd")).unwrap();
        let fingerprint = preview_fingerprint(&template, &qmd);
        let (html_name, manifest_name) = preview_names("present-slides-1.qmd").unwrap();
        fs::create_dir_all(site.join("present-slides-1_files")).unwrap();
        fs::write(site.join(&html_name), "<html></html>").unwrap();
        fs::write(
            site.join(&manifest_name),
            serde_json::to_vec(&PreviewManifest {
                slide: "present-slides-1.qmd".into(),
                fingerprint,
                built_at_ms: now_ms(),
            })
            .unwrap(),
        )
        .unwrap();

        let fresh = load(&chapter).unwrap().unwrap();
        assert!(!fresh.slides[0].preview.as_ref().unwrap().stale);
        assert!(!fresh.slides[0].preview.as_ref().unwrap().embedded);
        assert!(fresh.slides[1].preview.is_none());

        fs::write(
            site.join("present-slides-1.qmd"),
            slide_document(&template, "## One\n\nChanged after the render."),
        )
        .unwrap();
        let stale = load(&chapter).unwrap().unwrap();
        assert!(stale.slides[0].preview.as_ref().unwrap().stale);
    }

    #[test]
    fn the_full_render_is_stale_when_the_selection_changes() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        let master = "---\ntitle: My deck\nformat: revealjs\nembed-resources: true\n---\n\n{{< include present-slides-1.qmd >}}\n\n{{< include present-slides-2.qmd >}}\n";
        write_deck(&chapter, &deck_json(master)).unwrap();
        let site = site_dir(&chapter).unwrap();
        fs::create_dir_all(site.join("present-render_files")).unwrap();
        fs::write(site.join(MASTER_HTML), "<html></html>").unwrap();
        let all = vec![
            "present-slides-1.qmd".to_string(),
            "present-slides-2.qmd".to_string(),
        ];
        write_full_manifest(&site, &all, file_ms(&site.join(MASTER_HTML))).unwrap();

        let fresh = load(&chapter).unwrap().unwrap();
        assert!(!fresh.full.as_ref().unwrap().stale);

        let toggled = set_slide_render(&chapter, "present-slides-1.qmd", false).unwrap();
        assert!(toggled.full.as_ref().unwrap().stale);

        let enabled = vec!["present-slides-2.qmd".to_string()];
        write_full_manifest(&site, &enabled, file_ms(&site.join(MASTER_HTML))).unwrap();
        let current = load(&chapter).unwrap().unwrap();
        assert!(!current.full.as_ref().unwrap().stale);
    }

    #[test]
    fn filtering_the_master_keeps_the_title_slides() {
        let master = "---\nformat: revealjs\nembed-resources: true\n---\n\n# Welcome\n\n{{< include present-slides-1.qmd >}}\n\n{{< include present-slides-2.qmd >}}\n";
        let out = render_master_text(Path::new("."), master, &["present-slides-2.qmd".to_string()]).unwrap();
        assert!(out.contains("# Welcome"));
        assert!(!out.contains("present-slides-1.qmd"));
        assert!(out.contains("present-slides-2.qmd"));
        assert!(out.starts_with("---\n"));
        assert!(out.contains("embed-resources: false"));
        assert!(!out.contains("embed-resources: true"));
    }

    #[test]
    fn lazy_resources_defers_iframes_and_images() {
        let html = "<html><body><iframe src=\"plots/a.html\"></iframe><img src=\"plots/b.png\"><iframe loading=\"lazy\" src=\"x\"></iframe></body></html>";
        let out = lazy_resources(html);
        assert!(out.contains("<iframe loading=\"lazy\" src=\"plots/a.html\">"));
        assert!(out.contains("<img loading=\"lazy\" decoding=\"async\" src=\"plots/b.png\">"));
        assert_eq!(out.matches("loading=\"lazy\"").count(), 3);
    }

    #[test]
    fn a_deck_without_a_support_folder_is_stale() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        let master = "---\ntitle: My deck\nformat: revealjs\nembed-resources: true\n---\n\n{{< include present-slides-1.qmd >}}\n\n{{< include present-slides-2.qmd >}}\n";
        write_deck(&chapter, &deck_json(master)).unwrap();
        let site = site_dir(&chapter).unwrap();
        fs::write(site.join(MASTER_HTML), "<html></html>").unwrap();
        let all = vec![
            "present-slides-1.qmd".to_string(),
            "present-slides-2.qmd".to_string(),
        ];
        write_full_manifest(&site, &all, file_ms(&site.join(MASTER_HTML))).unwrap();

        let loaded = load(&chapter).unwrap().unwrap();
        assert!(
            loaded.full.as_ref().unwrap().stale,
            "an embedded deck without present-render_files must be stale"
        );
    }

    #[test]
    fn the_full_deck_gets_the_reveal_bridge_once() {
        let html = "<html><body><div class=\"reveal\"></div></body></html>";
        let out = ensure_reveal_bridge(html);
        assert!(out.contains("numtac-reveal-bridge"));
        assert!(out.contains("numtac:reveal-slide"));
        assert!(out.find("numtac-reveal-bridge").unwrap() < out.find("</body>").unwrap());
        assert_eq!(
            ensure_reveal_bridge(&out),
            out,
            "the bridge must not be injected twice"
        );
    }

    #[test]
    fn preview_names_follow_the_slide_number() {
        assert_eq!(
            preview_names("present-slides-3.qmd").unwrap(),
            (
                "present-preview-3.html".to_string(),
                "present-preview-3.json".to_string()
            )
        );
        assert!(preview_names("present-master.qmd").is_err());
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
    fn the_slide_template_drops_only_the_title_slide_metadata() {
        let master = "---\ntitle: \"Talk\"\nsubtitle: \"Sub\"\nauthor: \"A\"\ninstitute: \"B\"\ndate: \"2026\"\nformat:\n  revealjs:\n    theme: dark\n    title: nested-format-title\nembed-resources: true\nslide-number: true\n---\n\n{{< include present-slides-1.qmd >}}\n";
        let template = slide_template(master);
        for key in ["title:", "subtitle:", "author:", "institute:", "date:"] {
            assert!(
                !template
                    .lines()
                    .any(|line| line.trim_start().len() == line.len()
                        && line.starts_with(key)),
                "{key} must be removed at the top level"
            );
        }
        assert!(template.contains("format:"));
        assert!(template.contains("theme: dark"));
        assert!(
            template.contains("title: nested-format-title"),
            "a nested title key must stay in the template"
        );
        assert!(template.contains("embed-resources: false"));
        assert!(!template.contains("embed-resources: true"));
        assert!(template.contains("slide-number: true"));
    }

    #[test]
    fn the_slide_template_drops_multiline_title_blocks() {
        let master = "---\ntitle: |\n  A long title\nsubtitle: Sub\nauthor:\n  - Alice\n  - Bob\nformat: revealjs\n---\n";
        let template = slide_template(master);
        assert!(!template.contains("A long title"));
        assert!(!template.contains("Alice"));
        assert!(!template.contains("Bob"));
        assert!(template.contains("format: revealjs"));
    }

    #[test]
    fn the_slide_template_adds_the_required_keys() {
        let template = slide_template("---\nformat: revealjs\n---\n");
        assert!(template.contains("format: revealjs"));
        assert!(template.contains("embed-resources: false"));
    }

    #[test]
    fn slides_are_complete_documents_with_the_master_template() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        let master = "---\ntitle: My deck\nsubtitle: A talk\nauthor: CERFACS\nformat:\n  revealjs:\n    theme: dark\n    css: custom.css\nembed-resources: true\nslide-number: true\n---\n\n{{< include present-slides-1.qmd >}}\n\n{{< include present-slides-2.qmd >}}\n";
        write_deck(&chapter, &deck_json(master)).unwrap();
        let site = site_dir(&chapter).unwrap();
        for file in ["present-slides-1.qmd", "present-slides-2.qmd"] {
            let qmd = fs::read_to_string(site.join(file)).unwrap();
            assert!(qmd.starts_with("---\n"), "{file} has no frontmatter");
            assert!(qmd.contains("theme: dark"), "{file} lost the theme");
            assert!(qmd.contains("css: custom.css"), "{file} lost the CSS");
            assert!(
                qmd.contains("slide-number: true"),
                "{file} lost a reveal option"
            );
            assert!(
                qmd.contains("embed-resources: false"),
                "{file} would inline its resources"
            );
            assert!(
                !qmd.lines().any(|line| line.starts_with("title:")),
                "{file} would override the deck title"
            );
            assert!(
                qmd.contains("## One") || qmd.contains("## Two"),
                "{file} lost its body"
            );
        }
    }

    #[test]
    fn sync_slide_templates_keeps_the_body_and_updates_the_template() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        let master = "---\ntitle: My deck\nformat: revealjs\nembed-resources: true\n---\n\n{{< include present-slides-1.qmd >}}\n\n{{< include present-slides-2.qmd >}}\n";
        write_deck(&chapter, &deck_json(master)).unwrap();
        let site = site_dir(&chapter).unwrap();
        let files = vec![
            "present-slides-1.qmd".to_string(),
            "present-slides-2.qmd".to_string(),
        ];

        let updated = "---\ntitle: My deck\nformat: revealjs\nembed-resources: true\ntheme: dark\n---\n\n{{< include present-slides-1.qmd >}}\n\n{{< include present-slides-2.qmd >}}\n";
        sync_slide_templates(&site, &slide_template(updated), &files).unwrap();
        for file in files {
            let qmd = fs::read_to_string(site.join(&file)).unwrap();
            assert!(qmd.contains("theme: dark"), "{file} did not get the theme");
            assert!(
                qmd.contains("Hello **world**.") || qmd.contains("- a\n- b"),
                "{file} lost its body"
            );
        }
    }

    #[test]
    fn an_absolute_theme_and_an_escaping_css_are_pointed_at_site_local_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        let site = tmp.path().join("_site").join("chapter-01");
        fs::create_dir_all(&site).unwrap();
        let themes = tmp.path().join("templates");
        fs::create_dir_all(&themes).unwrap();
        let theme = themes.join("cerfacs.scss");
        fs::write(&theme, "/* theme */").unwrap();
        let css = themes.join("deck.css");
        fs::write(&css, "/* deck */").unwrap();

        let frontmatter = format!(
            "format: revealjs\ntheme: [default, {}]\ncss: [../../templates/deck.css]\n",
            theme.display()
        );
        let localised = localise_theme_paths(&site, &frontmatter);
        assert!(
            !localised.contains(&theme.display().to_string()),
            "the absolute theme path survived: {localised}"
        );
        assert!(
            !localised.contains("../../templates/deck.css"),
            "the escaping css path survived: {localised}"
        );
        assert!(localised.contains("theme: [default, numtac-asset-"), "{localised}");
        assert!(localised.contains("css: [numtac-asset-"), "{localised}");
        let names: Vec<&str> = localised
            .lines()
            .filter(|line| line.starts_with("theme:") || line.starts_with("css:"))
            .map(|line| line.split("numtac-asset-").nth(1).unwrap())
            .map(|rest| rest.split(|c| c == ']' || c == ',' || c == ' ').next().unwrap())
            .collect();
        assert_eq!(names.len(), 2);
        for name in names {
            let link = site.join(format!("numtac-asset-{name}"));
            assert!(link.exists(), "the site-local asset symlink is missing: {name}");
        }

        let master = format!("---\ntitle: Talk\n{frontmatter}---\n\n## A\n");
        let render = render_master_text(&site, &master, &[]).unwrap();
        assert!(render.contains("numtac-asset-"), "{render}");
    }

    #[test]
    fn the_pdf_export_refuses_a_non_loopback_url() {
        let err = export_pdf(Path::new("/tmp"), None, "http://example.com").unwrap_err();
        assert_eq!(err.code, "badBaseUrl");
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
