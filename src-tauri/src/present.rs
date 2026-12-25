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
const RENDER_SLIDE_PREFIX: &str = "present-render-slide-";
const RENDER_MASTER_FILE: &str = "present-render.qmd";
const FULL_MANIFEST_FILE: &str = "present-full.json";
const SITE_PROJECT_FILE: &str = "_quarto.yml";
const SITE_PROJECT: &str = "project:\n  type: default\n  output-dir: .\n  render:\n    - present-master.qmd\n";
const PREVIEW_CSS: &str = "<style id=\"numtac-slide-preview\">.reveal .controls,.reveal .progress,.reveal .slide-number{display:none!important}</style>";
const MAX_SLIDES: usize = 40;
const RENDER_TIMEOUT_SECONDS: u64 = 180;

/// The CERFACS template files copied into `_site/<chapter>/` as real files.
const CERFACS_ASSETS: [&str; 4] = [
    "deck_res2560x1440.css",
    "deck_res1280x720.css",
    "cerfacs_theme.css",
    "deck-head.html",
];

/// The generic theme files staged when no external CERFACS template exists.
const GENERIC_ASSETS: [&str; 5] = [
    "deck_res2560x1440.css",
    "deck_res1280x720.css",
    "deck.css",
    "generic.scss",
    "deck-head.html",
];

/// Brand-neutral fallback theme embedded in the binary (used on Linux installs
/// and any machine without the COLIBRI checkout).
const EMBEDDED_GENERIC_THEME: [(&str, &str); 5] = [
    (
        "deck_res2560x1440.css",
        include_str!("../resources/theme/deck_res2560x1440.css"),
    ),
    (
        "deck_res1280x720.css",
        include_str!("../resources/theme/deck_res1280x720.css"),
    ),
    ("deck.css", include_str!("../resources/theme/deck.css")),
    ("generic.scss", include_str!("../resources/theme/generic.scss")),
    (
        "deck-head.html",
        include_str!("../resources/theme/deck-head.html"),
    ),
];
const DECK_LOCAL_PATHS_FILE: &str = "deck-local-paths.html";
/// The file:// path shim shipped with the CERFACS profile. Over http it does
/// nothing; from disk it points `/plots/<chapter>/…` at the chapter plots.
const DECK_LOCAL_PATHS_SHIM: &str = r#"<script>
/* Open the deck from disk with its figures (NumTacStudio Render-Full writes
   src="/plots/chapter02/…" and "/plots/chapter03/…", which only the app's
   loopback server resolves). On file:// chapter-2 plots live at
   ../../chapter02/plots/… and chapter-3 plots at plots/… ; over http the
   paths are left untouched so the in-app preview keeps working. */
(function () {
  if (location.protocol !== 'file:') return;
  var rules = [
    ['/plots/chapter02/', '../../chapter02/plots/'],
    ['/plots/chapter03/', 'plots/']
  ];
  function rewrite(el, attr) {
    var v = el.getAttribute(attr);
    if (!v) return;
    for (var i = 0; i < rules.length; i++) {
      if (v.indexOf(rules[i][0]) === 0) {
        el.setAttribute(attr, rules[i][1] + v.slice(rules[i][0].length));
        return;
      }
    }
  }
  ['iframe', 'img', 'video', 'source', 'embed'].forEach(function (tag) {
    document.querySelectorAll(tag).forEach(function (el) {
      ['src', 'data-src', 'poster'].forEach(function (attr) { rewrite(el, attr); });
    });
  });
  document.querySelectorAll('a[href]').forEach(function (el) { rewrite(el, 'href'); });
})();
</script>
"#;

/// One generated source file exposed in the Present editor's Source tab.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentSourceFile {
    /// `master`, `title`, `slide:<file>` or `section:<index>`.
    pub id: String,
    pub title: String,
    /// `master`, `title`, `slide` or `section`.
    pub kind: String,
    /// The manifest slide file for a content slide, if any.
    pub slide: Option<String>,
    pub qmd: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentSource {
    pub master: String,
    pub template: String,
    pub files: Vec<PresentSourceFile>,
}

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
    // Build makes the deck viewable immediately: render the full deck and
    // every slide preview with Quarto (no extra model call). A render failure
    // leaves the deck written so Render-Full/Render slide can retry.
    let _ = render_after_build(chapter, &|_| {}, &|| false);
    let deck = load(chapter)?.unwrap_or(deck);
    Ok(PresentBuild {
        decision: decision.clone(),
        run,
        deck,
    })
}

/// Renders the full deck and every slide preview after a build, so the panel
/// does not open on old/stale HTML or an unrendered deck. Deterministic: it
/// does not call the model (that is Render-Full's master check).
pub fn render_after_build(
    chapter: &Path,
    progress: &dyn Fn(&str),
    cancelled: &dyn Fn() -> bool,
) -> AppResult<PresentDeck> {
    let deck = load(chapter)?
        .ok_or_else(|| AppError::new("noPresent", "build the Present deck first"))?;
    let site = site_dir(chapter)?;
    ensure_cerfacs_assets(chapter, &site)?;
    let enabled: Vec<String> = deck
        .slides
        .iter()
        .filter(|slide| slide.render)
        .map(|slide| slide.file.clone())
        .collect();
    if !enabled.is_empty() {
        progress("Rendering the full deck");
        run_quarto_with(&site, chapter, &enabled, progress, cancelled)?;
        let built_at_ms = file_ms(&site.join(MASTER_HTML));
        write_full_manifest(&site, &enabled, built_at_ms)?;
    }
    let count = deck.slides.len();
    for index in 0..count {
        if cancelled() {
            return Err(AppError::new("cancelled", "the render was cancelled"));
        }
        progress(&format!("Rendering slide {} of {count}", index + 1));
        render_slide_preview(chapter, index)?;
    }
    load(chapter)?.ok_or_else(|| AppError::new("noPresent", "build the Present deck first"))
}

/// Loads the last generated deck, without calling the model.
pub fn load(chapter: &Path) -> AppResult<Option<PresentDeck>> {
    let site = match site_dir(chapter) {
        Ok(site) => site,
        Err(_) => return Ok(None),
    };
    let Some(mut manifest) = read_manifest(&site)? else {
        return Ok(None);
    };
    if manifest.version != 1 {
        return Ok(None);
    }

    if manifest.master != MASTER_FILE {
        return Ok(None);
    }
    let mut master = fs::read_to_string(site.join(MASTER_FILE)).map_err(|err| {
        AppError::new("badPresent", format!("cannot read {MASTER_FILE}: {err}"))
    })?;
    if migrate_legacy_deck(&site, &mut master, &mut manifest)? {
        // The old master included separate slide files; it is now one qmd.
    }
    let _ = ensure_cerfacs_assets(chapter, &site);
    let template = localise_theme_paths(&site, &slide_template(&master));

    let mut slides = Vec::with_capacity(manifest.slides.len());
    for entry in &manifest.slides {
        let file = safe_slide_file(&entry.file)?;
        let section = extract_slide_section(&master, &entry.title, &file).unwrap_or_default();
        let qmd = slide_document(&template, &section);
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
    // Previews render an extracted temporary slide qmd, so Quarto writes
    // `present-render-slide-N_files`. Older previews used the slide file
    // (`present-slides-N_files`) or `present-preview-N.qmd`; accept any of
    // them when deciding whether an HTML file is self-contained.
    let embedded = !site
        .join(format!("{RENDER_SLIDE_PREFIX}{stem}_files"))
        .is_dir()
        && !site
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
    ensure_cerfacs_assets(chapter, &site)?;

    // A slide render extracts the slide's section from the single master and
    // prepends the deck template (title-slide keys removed). The section is
    // rendered from a temporary qmd under the site; there is no slide source
    // file on disk.
    let template = localise_theme_paths(&site, &slide_template(&master));
    let section = extract_slide_section(&master, &slide.title, &slide.file)
        .ok_or_else(|| {
            AppError::new(
                "badPresent",
                format!(
                    "the slide {} ({}) is not in {MASTER_FILE}",
                    slide_index + 1,
                    slide.title
                ),
            )
        })?;
    let qmd = slide_document(&template, &section);
    let fingerprint = preview_fingerprint(&template, &qmd);
    let (html_name, manifest_name) = preview_names(&slide.file)?;
    let html_path = site.join(&html_name);
    let manifest_path = site.join(&manifest_name);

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

    let stem = preview_stem(&slide.file)?;
    let input = format!("{RENDER_SLIDE_PREFIX}{stem}.qmd");
    atomic_write(&site.join(&input), qmd.as_bytes())?;
    ensure_site_project(&site)?;
    run_quarto_preview(&site, chapter, &input, &html_name)?;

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
            match normalise_checked_master(&answer, &deck.master, &site) {
                Ok(master) => {
                    atomic_write(&site.join(MASTER_FILE), master.as_bytes())?;
                    sync_manifest_from_master(&site, &master, &deck.title)?;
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

    ensure_cerfacs_assets(chapter, &site)?;

    // One presentation qmd on disk: the slide documents exist only in memory
    // and in the manifest; single-slide renders extract their section.
    atomic_write(&site.join(MASTER_FILE), master.as_bytes())?;
    // Remove any per-slide source files written by older builds.
    clean_old_slides(&site, &[])?;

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
    clean_all_previews(&site);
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

        let mut slide_title = llm
            .title
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_default();

        if !body.starts_with('#') {
            if slide_title.is_empty() {
                slide_title = format!("Slide {}", index + 1);
            }
            body = format!("## {slide_title}\n\n{body}");
        }
        // The section's own heading is the authoritative title: single-slide
        // renders and the manifest must agree on it.
        if let Some(heading) = heading_title(&body) {
            slide_title = heading;
        }
        if slide_title.is_empty() {
            slide_title = format!("Slide {}", index + 1);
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
    let (master_with_includes, order) =
        normalise_master(deck.master.as_deref().unwrap_or_default(), &title, &files)?;
    let site = site_dir(chapter)?;
    let _ = fs::create_dir_all(&site);
    ensure_cerfacs_assets(chapter, &site)?;

    // Keep the slide list in the same order as the master's includes.
    let mut ordered: Vec<(String, String)> = Vec::with_capacity(bodies.len());
    let mut by_file: std::collections::HashMap<String, (String, String)> =
        std::collections::HashMap::new();
    for (index, (slide_title, body)) in bodies.into_iter().enumerate() {
        by_file.insert(files[index].clone(), (slide_title, body));
    }
    for file in &order {
        if let Some(entry) = by_file.remove(file) {
            ordered.push(entry);
        }
    }
    if ordered.len() != files.len() {
        return Err(AppError::new(
            "badPresent",
            "the master does not include every slide exactly once",
        ));
    }

    // Inline every slide body into the master: one complete qmd on disk, no
    // include shortcodes and no per-slide source files.
    let (frontmatter, body) = split_frontmatter(&master_with_includes).ok_or_else(|| {
        AppError::new("badPresent", "the master has no frontmatter; nothing was written")
    })?;
    let localised = localise_theme_paths(&site, frontmatter);
    let single_body = inline_includes(body, &by_file_ordered(&order, &ordered))?;
    let master = format!("---\n{}\n---\n\n{}\n", localised.trim_end(), single_body.trim());
    let template = localise_theme_paths(&site, &slide_template(&master));

    let mut slides: Vec<PresentSlide> = Vec::with_capacity(ordered.len());
    for (file, (slide_title, body)) in order.iter().zip(ordered.into_iter()) {
        slides.push(PresentSlide {
            file: file.clone(),
            title: slide_title,
            qmd: slide_document(&template, &body),
            render: true,
            preview: None,
        });
    }

    Ok((title, master, slides))
}

/// The ordered `file -> body` map used to replace include lines.
fn by_file_ordered(
    order: &[String],
    ordered: &[(String, String)],
) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for (file, (_, body)) in order.iter().zip(ordered.iter()) {
        map.insert(file.clone(), body.clone());
    }
    map
}

/// Replaces each `{{< include present-slides-N.qmd >}}` line with the slide's
/// body, preserving the surrounding title/section slides.
fn inline_includes(
    body: &str,
    bodies: &std::collections::HashMap<String, String>,
) -> AppResult<String> {
    let mut out = String::new();
    for line in body.lines() {
        if let Some(file) = include_file(line) {
            let slide_body = bodies.get(&file).ok_or_else(|| {
                AppError::new(
                    "badPresent",
                    format!("the master includes {file}, which has no slide body"),
                )
            })?;
            out.push_str(slide_body.trim());
            out.push_str("\n\n");
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    Ok(out)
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

/// Removes every cached slide preview and its support folder, so a rebuild
/// never leaves an old HTML document displayed as the current deck.
fn clean_all_previews(site: &Path) {
    let Ok(entries) = fs::read_dir(site) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let preview = name.starts_with(PREVIEW_PREFIX) && !name.ends_with(".pdf");
        let slide_support = name.starts_with(SLIDE_PREFIX) && name.ends_with("_files");
        let render_slide = name.starts_with(RENDER_SLIDE_PREFIX);
        if preview || slide_support || render_slide {
            let path = entry.path();
            if path.is_dir() {
                let _ = fs::remove_dir_all(&path);
            } else {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

/// Upgrades an older deck whose master used `{{< include present-slides-N.qmd >}}`
/// plus separate slide qmds into the single presentation qmd: the slide bodies
/// are inlined, the master is rewritten and the slide source files removed.
/// Preview HTML/JSON stay (their fingerprint still matches the extracted
/// slide document).
fn migrate_legacy_deck(
    site: &Path,
    master: &mut String,
    manifest: &mut Manifest,
) -> AppResult<bool> {
    let Some((frontmatter, body)) = split_frontmatter(master.as_str()).map(|(f, b)| {
        (f.to_string(), b.to_string())
    }) else {
        return Ok(false);
    };
    if !body.lines().any(|line| include_file(line).is_some()) {
        return Ok(false);
    }
    let mut slides: Vec<(String, String)> = Vec::new();
    for entry in &manifest.slides {
        let file = safe_slide_file(&entry.file)?;
        let Ok(qmd) = fs::read_to_string(site.join(&file)) else {
            return Ok(false);
        };
        slides.push((file, slide_body(&qmd).to_string()));
    }
    let mut map = std::collections::HashMap::new();
    for (file, body) in &slides {
        map.insert(file.clone(), body.clone());
    }
    let Ok(inlined) = inline_includes(&body, &map) else {
        return Ok(false);
    };
    let next = format!("---\n{}\n---\n\n{}\n", frontmatter.trim_end(), inlined.trim());
    atomic_write(&site.join(MASTER_FILE), next.as_bytes())?;
    *master = next;
    for entry in &manifest.slides {
        let _ = fs::remove_file(site.join(&entry.file));
    }
    // Keep the manifest's titles and order; the slide files are identifiers.
    manifest.built_at_ms = manifest.built_at_ms.max(file_ms(&site.join(MASTER_FILE)));
    let json = serde_json::to_vec_pretty(&manifest)
        .map_err(|err| AppError::new("io", format!("cannot encode the present manifest: {err}")))?;
    atomic_write(&site.join(MANIFEST_FILE), &json)?;
    Ok(true)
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
    ensure_cerfacs_assets(chapter, site)?;
    let master = fs::read_to_string(site.join(MASTER_FILE)).map_err(|err| {
        AppError::new("badPresent", format!("cannot read {MASTER_FILE}: {err}"))
    })?;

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
///
/// The master is the single presentation qmd: filtering removes the sections
/// of disabled slides while keeping title/section slides. A legacy master with
/// `{{< include >}}` lines still filters those lines.
fn render_master_text(site: &Path, master: &str, enabled: &[String]) -> AppResult<String> {
    let (frontmatter, body) = split_frontmatter(master)
        .ok_or_else(|| AppError::new("badPresent", "the master has no frontmatter"))?;
    let body = if body.lines().any(|line| include_file(line).is_some()) {
        filter_body_includes(body, enabled)?
    } else {
        let manifest = read_manifest(site)?;
        filter_master_sections(body, manifest.as_ref(), enabled)
    };
    Ok(format!(
        "---\n{}\n---\n\n{}",
        localise_theme_paths(site, &embed_false(frontmatter)),
        body.trim_end()
    ))
}

/// One heading-delimited section of the presentation qmd.
#[derive(Debug, Clone)]
struct Section {
    level: usize,
    title: String,
    /// Heading line plus the body up to the next heading.
    text: String,
}

fn parse_heading_line(line: &str) -> Option<(usize, String)> {
    let trimmed = line.trim_start();
    let hashes = trimmed.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = trimmed[hashes..].strip_prefix(' ')?;
    let title = strip_heading_attrs(rest.trim());
    Some((hashes, title))
}

fn strip_heading_attrs(title: &str) -> String {
    let trimmed = title.trim();
    if let Some(open) = trimmed.rfind('{') {
        if trimmed.ends_with('}') {
            return trimmed[..open].trim().to_string();
        }
    }
    trimmed.to_string()
}

fn push_section(sections: &mut Vec<Section>, level: usize, title: String, lines: &mut Vec<&str>) {
    if lines.is_empty() {
        return;
    }
    let text = lines.join("\n").trim().to_string();
    if !text.is_empty() {
        sections.push(Section {
            level,
            title,
            text,
        });
    }
    lines.clear();
}

/// Splits the master body at top-level markdown headings (outside fenced
/// code). The preamble, if any, is a section with an empty title.
fn parse_sections(body: &str) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut current_level = 0usize;
    let mut current_title = String::new();
    let mut fence: Option<&str> = None;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if let Some(marker) = fence {
            current.push(line);
            if trimmed.starts_with(marker) {
                fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = Some(if trimmed.starts_with("```") { "```" } else { "~~~" });
            current.push(line);
            continue;
        }
        if let Some((level, title)) = parse_heading_line(line) {
            push_section(
                &mut sections,
                current_level,
                current_title.clone(),
                &mut current,
            );
            current_level = level;
            current_title = title;
            current.push(line);
        } else {
            current.push(line);
        }
    }
    push_section(&mut sections, current_level, current_title, &mut current);
    sections
}

fn normalise_title(value: &str) -> String {
    value
        .trim()
        .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ')')
        .trim()
        .replace(char::is_whitespace, " ")
        .to_ascii_lowercase()
}

fn slide_number_from_file(file: &str) -> Option<usize> {
    file.strip_prefix(SLIDE_PREFIX)?
        .strip_suffix(".qmd")?
        .parse::<usize>()
        .ok()
}

/// Extracts the slide's section from the single presentation qmd by title,
/// falling back to its position among `##` slides for a renamed heading.
fn extract_slide_section(master: &str, title: &str, file: &str) -> Option<String> {
    let body = split_frontmatter(master)
        .map(|(_, body)| body)
        .unwrap_or(master);
    let sections = parse_sections(body);
    let wanted = normalise_title(title);
    if let Some(section) = sections
        .iter()
        .find(|section| normalise_title(&section.title) == wanted)
    {
        return Some(section.text.clone());
    }
    let number = slide_number_from_file(file)?;
    let content: Vec<&Section> = sections
        .iter()
        .filter(|section| section.level == 2)
        .collect();
    content
        .get(number.saturating_sub(1))
        .map(|section| section.text.clone())
}

/// Keeps every non-slide section and only the enabled content slides.
fn filter_master_sections(body: &str, manifest: Option<&Manifest>, enabled: &[String]) -> String {
    let sections = parse_sections(body);
    let Some(manifest) = manifest else {
        return sections
            .iter()
            .map(|section| section.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");
    };
    let mut used = vec![false; manifest.slides.len()];
    let mut kept = Vec::new();
    for section in &sections {
        let wanted = normalise_title(&section.title);
        let matched = manifest
            .slides
            .iter()
            .enumerate()
            .find(|(index, slide)| {
                !used[*index] && !wanted.is_empty() && normalise_title(&slide.title) == wanted
            })
            .map(|(index, slide)| {
                used[index] = true;
                slide
            });
        match matched {
            Some(slide) => {
                if enabled.iter().any(|file| file == &slide.file) {
                    kept.push(section.text.as_str());
                }
            }
            None => kept.push(section.text.as_str()),
        }
    }
    kept.join("\n\n")
}

/// Rewrites the manifest from the sections of a single master, keeping the
/// render toggle of every slide that survives (matched by title).
pub(crate) fn sync_manifest_from_master(
    site: &Path,
    master: &str,
    title: &str,
) -> AppResult<()> {
    let previous = read_manifest(site).ok().flatten();
    let body = split_frontmatter(master)
        .map(|(_, body)| body)
        .unwrap_or(master);
    let sections = parse_sections(body);
    let existing = previous
        .as_ref()
        .map(|manifest| manifest.slides.clone())
        .unwrap_or_default();
    let mut used = vec![false; existing.len()];
    let mut slides: Vec<ManifestSlide> = Vec::new();
    let mut next_number = existing
        .iter()
        .filter_map(|slide| slide_number_from_file(&slide.file))
        .max()
        .unwrap_or(0)
        + 1;
    for section in &sections {
        let wanted = normalise_title(&section.title);
        if wanted.is_empty() {
            continue;
        }
        if let Some((index, old)) = existing.iter().enumerate().find(|(index, slide)| {
            !used[*index] && normalise_title(&slide.title) == wanted
        }) {
            used[index] = true;
            slides.push(ManifestSlide {
                file: old.file.clone(),
                title: section.title.clone(),
                render: old.render,
            });
            continue;
        }
        // A new `##` section becomes a new slide; `#` sections stay deck
        // title/section slides.
        if section.level == 2 {
            let file = format!("{SLIDE_PREFIX}{next_number}.qmd");
            next_number += 1;
            slides.push(ManifestSlide {
                file,
                title: section.title.clone(),
                render: true,
            });
        }
    }
    let manifest = Manifest {
        version: 1,
        title: title.to_string(),
        master: MASTER_FILE.to_string(),
        slides,
        built_at_ms: now_ms(),
    };
    let json = serde_json::to_vec_pretty(&manifest)
        .map_err(|err| AppError::new("io", format!("cannot encode the present manifest: {err}")))?;
    atomic_write(&site.join(MANIFEST_FILE), &json)?;
    Ok(())
}

/// Extracts the top-level block (key line + indented continuation lines) for
/// one YAML frontmatter key.
fn top_level_block(frontmatter: &str, key: &str) -> Option<Vec<String>> {
    let key_lower = key.to_ascii_lowercase();
    let mut block: Vec<String> = Vec::new();
    let mut active = false;
    for line in frontmatter.lines() {
        let trimmed = line.trim_start();
        let top_level = !trimmed.is_empty() && trimmed.len() == line.len();
        if top_level {
            if active {
                break;
            }
            let name = trimmed
                .split(':')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if name == key_lower {
                active = true;
                block.push(line.to_string());
            }
        } else if active {
            block.push(line.to_string());
        }
    }
    if active {
        Some(block)
    } else {
        None
    }
}

fn block_value_is_empty(block: &[String]) -> bool {
    let first = block.first().map(String::as_str).unwrap_or("");
    let rest = first.split_once(':').map(|(_, value)| value).unwrap_or("");
    let value = rest.trim().trim_matches(|c| c == '"' || c == '\'');
    if !value.is_empty() && value != "|" && value != ">" {
        return false;
    }
    let continuation = block[1..].join(" ").trim().to_string();
    continuation.is_empty()
}

/// Replaces (or removes, when `replacement` is None) one top-level block.
fn replace_top_level_block(frontmatter: &str, key: &str, replacement: Option<&[String]>) -> String {
    let key_lower = key.to_ascii_lowercase();
    let mut out: Vec<String> = Vec::new();
    let mut skipping = false;
    for line in frontmatter.lines() {
        let trimmed = line.trim_start();
        let top_level = !trimmed.is_empty() && trimmed.len() == line.len();
        if top_level {
            skipping = false;
            let name = trimmed
                .split(':')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if name == key_lower {
                if let Some(block) = replacement {
                    out.extend(block.iter().cloned());
                }
                skipping = true;
                continue;
            }
        }
        if !skipping {
            out.push(line.to_string());
        }
    }
    out.join("\n")
}

/// The title-slide keys whose values the master check must never blank.
const TITLE_SLIDE_KEYS: [&str; 5] = ["title", "subtitle", "author", "institute", "date"];

/// Validates the master returned by the model's check. It is a single qmd (no
/// `{{< include >}}`), the frontmatter values the scientist/build set are
/// preserved verbatim (a blanked subtitle or author is restored), and the path
/// localisation is applied again.
pub(crate) fn normalise_checked_master(answer: &str, previous: &str, site: &Path) -> AppResult<String> {
    let cleaned = answer.trim();
    let Some((frontmatter, body)) = split_frontmatter(cleaned) else {
        return Err(AppError::new(
            "badPresent",
            "the checked master has no frontmatter",
        ));
    };
    if !frontmatter.to_ascii_lowercase().contains("revealjs") {
        return Err(AppError::new(
            "badPresent",
            "the checked master is not revealjs",
        ));
    }
    if body.trim().is_empty() {
        return Err(AppError::new("badPresent", "the checked master is empty"));
    }
    if has_executable_chunk(body) {
        return Err(AppError::new(
            "badPresent",
            "the checked master contains an executable code chunk",
        ));
    }
    if body.lines().any(|line| include_file(line).is_some()) {
        return Err(AppError::new(
            "badPresent",
            "the checked master still uses include shortcodes",
        ));
    }
    let previous_frontmatter = split_frontmatter(previous.trim())
        .map(|(frontmatter, _)| frontmatter)
        .unwrap_or("");
    let mut frontmatter = embed_false(frontmatter);
    for key in TITLE_SLIDE_KEYS {
        let Some(prev_block) = top_level_block(previous_frontmatter, key) else {
            continue;
        };
        if block_value_is_empty(&prev_block) {
            continue;
        }
        let new_block = top_level_block(&frontmatter, key);
        let lost = match &new_block {
            None => true,
            Some(block) => block_value_is_empty(block),
        };
        if lost {
            frontmatter = replace_top_level_block(&frontmatter, key, Some(&prev_block));
        }
    }
    let frontmatter = localise_theme_paths(site, &frontmatter);
    Ok(format!(
        "---\n{}\n---\n\n{}\n",
        frontmatter.trim_end(),
        body.trim()
    ))
}

/// Quarto's revealjs resolves an absolute `theme:` path as a theme *name* under
/// `theme/` (it emits `theme/default/Users/.../x.scss.css`), so the deck loses
/// its theme. The preview server also only serves files whose real path is
/// inside `_site/<chapter>/`, so a `css:`/header file that escapes the site
/// 404s or is refused, and a symlink outside is refused too because it
/// canonicalises outside. Copy every external entry into the site as a REAL
/// file, copy the template assets it needs, and rewrite the entry to its local
/// relative name. `@import`s of a copied CSS are copied alongside it.
fn localise_theme_paths(site: &Path, frontmatter: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in frontmatter.lines() {
        let trimmed = line.trim_start();
        let indent = &line[..line.len() - trimmed.len()];
        let mut handled = false;
        for key in [
            "theme",
            "css",
            "include-in-header",
            "include-after-body",
            "include-before-body",
        ] {
            let prefix = format!("{key}:");
            if let Some(rest) = trimmed.strip_prefix(&prefix) {
                let value = rest.trim();
                if value.starts_with('[') && value.ends_with(']') {
                    let inner = &value[1..value.len() - 1];
                    let parts: Vec<String> = inner
                        .split(',')
                        .filter_map(|part| localise_asset_entry(site, key, part.trim()))
                        .collect();
                    if key == "theme"
                        && parts.len() == 1
                        && parts[0] == "default"
                        && site.join("generic.scss").is_file()
                        && !site.join("cerfacs_theme.css").is_file()
                    {
                        out.push(format!("{indent}{key}: [default, generic.scss]"));
                    } else if key == "theme" && parts.len() == 1 {
                        out.push(format!("{indent}{key}: {}", parts[0]));
                    } else {
                        out.push(format!("{indent}{key}: [{}]", parts.join(", ")));
                    }
                } else if let Some(localised) = localise_asset_entry(site, key, value) {
                    if key == "theme"
                        && localised == "default"
                        && site.join("generic.scss").is_file()
                        && !site.join("cerfacs_theme.css").is_file()
                    {
                        out.push(format!("{indent}{key}: [default, generic.scss]"));
                    } else {
                        out.push(format!("{indent}{key}: {localised}"));
                    }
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

fn localise_asset_entry(site: &Path, key: &str, entry: &str) -> Option<String> {
    let unquoted = entry.trim_matches(|c| c == '"' || c == '\'');
    if unquoted.is_empty() {
        return Some(entry.to_string());
    }
    let raw = Path::new(unquoted);
    // Files the app already staged into the site under their template name.
    if let Some(base) = raw.file_name().and_then(|name| name.to_str()) {
        if (CERFACS_ASSETS.contains(&base) || GENERIC_ASSETS.contains(&base))
            && site.join(base).is_file()
        {
            return Some(base.to_string());
        }
        if key == "theme" && base == "cerfacs.scss" && site.join("cerfacs_theme.css").is_file() {
            // The CERFACS look comes from the local deck CSS importing the
            // compiled cerfacs_theme.css; an absolute .scss theme path breaks.
            return None;
        }
        if base == DECK_LOCAL_PATHS_FILE && site.join(base).is_file() {
            return Some(base.to_string());
        }
    }
    let target = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        site.join(raw)
    };
    let Ok(resolved) = target.canonicalize() else {
        return Some(entry.to_string());
    };
    if !resolved.is_file() {
        return Some(entry.to_string());
    }
    let site_canon = site.canonicalize().unwrap_or_else(|_| site.to_path_buf());
    if resolved.starts_with(&site_canon) {
        return Some(entry.to_string());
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
    let dest = site.join(&name);
    let bytes = fs::read(&resolved).ok()?;
    let same = fs::read(&dest).map(|old| old == bytes).unwrap_or(false);
    if !same {
        let _ = atomic_write(&dest, &bytes);
    }
    if ext.eq_ignore_ascii_case("css") {
        copy_css_references(&resolved, site, "", 0);
    }
    Some(name)
}

/// Copies a CSS file's relative `@import`s, `url(...)` assets and nested CSS
/// into the site so the local copy can resolve them from its site URL.
fn copy_css_references(source: &Path, site: &Path, dest_dir: &str, depth: usize) {
    if depth > 4 {
        return;
    }
    let Ok(text) = fs::read_to_string(source) else {
        return;
    };
    let mut refs: Vec<String> = Vec::new();
    let rest = text.as_str();
    // Collect @import "x" and url("x").
    let mut index = 0;
    while let Some(pos) = rest[index..].find("url(") {
        let start = index + pos + 4;
        let after = &rest[start..];
        let Some(end) = after.find(')') else {
            break;
        };
        refs.push(after[..end].trim().trim_matches(|c| c == '"' || c == '\'').to_string());
        index = start + end + 1;
    }
    let mut index = 0;
    while let Some(pos) = rest[index..].find("@import") {
        let start = index + pos + 7;
        let after = rest[start..].trim_start();
        if let Some(quote) = after.chars().next().filter(|c| *c == '"' || *c == '\'') {
            let after_quote = &after[1..];
            if let Some(end) = after_quote.find(quote) {
                refs.push(after_quote[..end].trim().to_string());
            }
        }
        index = start;
    }
    for reference in refs {
        if reference.is_empty()
            || reference.starts_with("data:")
            || reference.starts_with("http:")
            || reference.starts_with("https:")
            || reference.starts_with("//")
            || reference.starts_with('/')
            || reference.starts_with('#')
        {
            continue;
        }
        let reference = reference.split(['?', '#']).next().unwrap_or("").to_string();
        if reference.is_empty() {
            continue;
        }
        let source_dir = source.parent().unwrap_or_else(|| Path::new("."));
        let dep_source = source_dir.join(&reference);
        let Ok(dep_resolved) = dep_source.canonicalize() else {
            continue;
        };
        if !dep_resolved.is_file() {
            continue;
        }
        let rel = normalize_relative(&reference);
        if rel.is_empty() {
            continue;
        }
        let base = if dest_dir.is_empty() {
            PathBuf::new()
        } else {
            PathBuf::from(dest_dir)
        };
        let dep_dest = site.join(&base).join(&rel);
        if let Some(parent) = dep_dest.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(bytes) = fs::read(&dep_resolved) {
            let same = fs::read(&dep_dest).map(|old| old == bytes).unwrap_or(false);
            if !same {
                let _ = atomic_write(&dep_dest, &bytes);
            }
        }
        let dep_rel_str = base.join(&rel).to_string_lossy().into_owned();
        if dep_resolved
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("css"))
            .unwrap_or(false)
        {
            let dir = Path::new(&dep_rel_str)
                .parent()
                .map(|parent| parent.to_string_lossy().into_owned())
                .unwrap_or_default();
            copy_css_references(&dep_resolved, site, &dir, depth + 1);
        }
    }
}

/// Collapses `a/../b` and drops a leading `./` so a copied asset cannot escape
/// the site directory.
fn normalize_relative(value: &str) -> String {
    let normalised = value.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for part in normalised.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// Copies the CERFACS template assets into the site as real files and writes
/// the file:// shim. The template source is resolved from
/// `NUMTAC_CERFACS_TEMPLATE`, then the study's sibling
/// `Presentations/src/templates/quarto-cerfacs/_common`, then the user's
/// COLIBRI checkout. Without a template source the existing site files are
/// left untouched.
fn cerfacs_template_dir(chapter: &Path) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(dir) = std::env::var("NUMTAC_CERFACS_TEMPLATE") {
        let dir = PathBuf::from(dir);
        candidates.push(dir.join("_common"));
        candidates.push(dir);
    }
    if let Ok(canon) = chapter.canonicalize() {
        if let Some(study) = canon.parent() {
            if let Some(root) = study.parent() {
                candidates.push(
                    root.join("Presentations/src/templates/quarto-cerfacs/_common"),
                );
            }
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(
            Path::new(&home)
                .join("Workspace/COLIBRI/Presentations/src/templates/quarto-cerfacs/_common"),
        );
    }
    candidates.into_iter().find(|dir| {
        CERFACS_ASSETS
            .iter()
            .any(|name| dir.join(name).is_file())
    })
}

fn ensure_cerfacs_assets_with(_chapter: &Path, site: &Path, template: Option<&Path>) -> AppResult<()> {
    fs::create_dir_all(site)
        .map_err(|err| AppError::new("io", format!("cannot create {}: {err}", site.display())))?;
    if let Some(template) = template {
        for name in CERFACS_ASSETS {
            let source = template.join(name);
            let Ok(bytes) = fs::read(&source) else {
                continue;
            };
            let dest = site.join(name);
            let same = fs::read(&dest).map(|old| old == bytes).unwrap_or(false);
            if !same {
                // Real file, never a symlink: the preview server refuses paths
                // that canonicalise outside the site.
                let _ = fs::remove_file(&dest);
                atomic_write(&dest, &bytes)?;
            }
        }
    } else {
        for (name, contents) in EMBEDDED_GENERIC_THEME {
            let dest = site.join(name);
            let bytes = contents.as_bytes();
            let same = fs::read(&dest).map(|old| old == bytes).unwrap_or(false);
            if !same {
                let _ = fs::remove_file(&dest);
                atomic_write(&dest, bytes)?;
            }
        }
    }
    let shim = site.join(DECK_LOCAL_PATHS_FILE);
    let current = fs::read_to_string(&shim).unwrap_or_default();
    if current != DECK_LOCAL_PATHS_SHIM {
        atomic_write(&shim, DECK_LOCAL_PATHS_SHIM.as_bytes())?;
    }
    Ok(())
}

fn ensure_cerfacs_assets(chapter: &Path, site: &Path) -> AppResult<()> {
    let template = cerfacs_template_dir(chapter);
    ensure_cerfacs_assets_with(chapter, site, template.as_deref())
}

/// After a Quarto render, copies the compiled theme CSS to the `default.css`
/// name the HTML links and the theme fonts into `site/fonts` (the local
/// cerfacs_theme.css imports `./fonts/...` from the site root).
fn sync_render_assets(site: &Path, input_stem: &str) {
    let support = site.join(format!("{input_stem}_files"));
    let theme_dir = support.join("libs/revealjs/dist/theme");
    if theme_dir.is_dir() {
        if !theme_dir.join("default.css").is_file() {
            if let Ok(entries) = fs::read_dir(&theme_dir) {
                let mut hashed: Vec<PathBuf> = entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| {
                        path.file_name()
                            .and_then(|name| name.to_str())
                            .map(|name| name.starts_with("quarto-") && name.ends_with(".css"))
                            .unwrap_or(false)
                    })
                    .collect();
                hashed.sort();
                if let Some(first) = hashed.first() {
                    let _ = fs::copy(first, theme_dir.join("default.css"));
                }
            }
        }
        let fonts = theme_dir.join("fonts");
        if fonts.is_dir() {
            let dest = site.join("fonts");
            if !font_trees_equal(&fonts, &dest) {
                let _ = fs::remove_dir_all(&dest);
                let _ = copy_dir_tree(&fonts, &dest);
            }
        }
    }
    // Also cover whichever support folder Quarto wrote for the output.
    let _ = sync_nested_theme_defaults(site);
}

fn sync_nested_theme_defaults(site: &Path) -> Option<()> {
    let entries = fs::read_dir(site).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let theme_dir = path.join("libs/revealjs/dist/theme");
        if !theme_dir.is_dir() {
            continue;
        }
        if !theme_dir.join("default.css").is_file() {
            let mut hashed: Vec<PathBuf> = fs::read_dir(&theme_dir)
                .ok()?
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .map(|name| name.starts_with("quarto-") && name.ends_with(".css"))
                        .unwrap_or(false)
                })
                .collect();
            hashed.sort();
            if let Some(first) = hashed.first() {
                let _ = fs::copy(first, theme_dir.join("default.css"));
            }
        }
    }
    Some(())
}

fn font_trees_equal(a: &Path, b: &Path) -> bool {
    let Ok(entries) = fs::read_dir(a) else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let left = entry.path();
        let right = b.join(&name);
        if left.is_dir() {
            if !font_trees_equal(&left, &right) {
                return false;
            }
        } else if fs::read(&left).ok() != fs::read(&right).ok() {
            return false;
        }
    }
    true
}

fn copy_dir_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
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
    let input_stem = Path::new(input)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("present");
    sync_render_assets(site, input_stem);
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
    if let Some(program) = open_program() {
        let _ = Command::new(program).arg(&pdf_path).spawn();
    }
    Ok(pdf_path.to_string_lossy().into_owned())
}

fn open_program() -> Option<&'static str> {
    #[cfg(target_os = "macos")]
    {
        Some("open")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Some("xdg-open")
    }
    #[cfg(not(unix))]
    {
        None
    }
}

fn pdf_python_candidates(home: &str) -> Vec<PathBuf> {
    let home = Path::new(home);
    vec![
        home.join("src/madhavam39/bin/python"),
        home.join(".venvs/numtac/bin/python"),
        home.join(".venvs/calypso-plots/bin/python"),
        home.join(".local/bin/python3"),
    ]
}

/// The Python that has Playwright. `NUMTAC_PDF_PYTHON` overrides it; common
/// virtualenv locations are tried next; `python3` is the fallback.
fn pdf_python() -> String {
    if let Ok(custom) = std::env::var("NUMTAC_PDF_PYTHON") {
        let custom = custom.trim();
        if !custom.is_empty() {
            return custom.to_string();
        }
    }
    let home = std::env::var("HOME").unwrap_or_default();
    for candidate in pdf_python_candidates(&home) {
        if candidate.is_file() {
            return candidate.to_string_lossy().into_owned();
        }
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
        .find_map(|line| parse_heading_line(line))
        .map(|(_, title)| title)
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

/// Builds the Source-tab file list from the single presentation qmd: the full
/// master, the title slide, and every heading section (content slides carry
/// the deck template; title/divider sections are editable the same way).
pub fn load_source(chapter: &Path) -> AppResult<Option<PresentSource>> {
    let Some(deck) = load(chapter)? else {
        return Ok(None);
    };
    let site = site_dir(chapter)?;
    ensure_cerfacs_assets(chapter, &site)?;
    let template = localise_theme_paths(&site, &slide_template(&deck.master));
    let (frontmatter, body) = split_frontmatter(&deck.master)
        .map(|(f, b)| (f, b))
        .unwrap_or(("", deck.master.as_str()));
    let mut files = Vec::new();
    files.push(PresentSourceFile {
        id: "master".to_string(),
        title: MASTER_FILE.to_string(),
        kind: "master".to_string(),
        slide: None,
        qmd: deck.master.clone(),
    });
    let title_fm: Vec<String> = TITLE_SLIDE_KEYS
        .iter()
        .filter_map(|key| top_level_block(frontmatter, key))
        .flatten()
        .collect();
    files.push(PresentSourceFile {
        id: "title".to_string(),
        title: "Title slide".to_string(),
        kind: "title".to_string(),
        slide: None,
        qmd: format!("---\n{}\n---\n", title_fm.join("\n")),
    });
    let sections = parse_sections(body);
    let mut used_slides = vec![false; deck.slides.len()];
    for (index, section) in sections.iter().enumerate() {
        let wanted = normalise_title(&section.title);
        let slide = deck
            .slides
            .iter()
            .enumerate()
            .find(|(slide_index, item)| {
                !used_slides[*slide_index] && normalise_title(&item.title) == wanted
            })
            .map(|(slide_index, item)| {
                used_slides[slide_index] = true;
                item
            });
        match slide {
            Some(item) => files.push(PresentSourceFile {
                id: format!("slide:{}", item.file),
                title: item.title.clone(),
                kind: "slide".to_string(),
                slide: Some(item.file.clone()),
                qmd: slide_document(&template, &section.text),
            }),
            None => files.push(PresentSourceFile {
                id: format!("section:{index}"),
                title: if section.title.is_empty() {
                    "Preamble".to_string()
                } else {
                    section.title.clone()
                },
                kind: "section".to_string(),
                slide: None,
                qmd: slide_document(&template, &section.text),
            }),
        }
    }
    Ok(Some(PresentSource {
        master: deck.master,
        template,
        files,
    }))
}

/// Saves one Source-tab view back into the single presentation qmd. A slide or
/// section view writes only its body back into that section; the title view
/// updates the title-slide keys; the master view replaces the whole qmd.
pub fn save_source(chapter: &Path, id: &str, text: &str) -> AppResult<PresentDeck> {
    let deck = load(chapter)?
        .ok_or_else(|| AppError::new("noPresent", "build the Present deck first"))?;
    let site = site_dir(chapter)?;
    ensure_cerfacs_assets(chapter, &site)?;
    let original = deck.master.clone();
    let (frontmatter, body) = split_frontmatter(&original)
        .ok_or_else(|| AppError::new("badPresent", "the presentation qmd has no frontmatter"))?;

    let next_master = match id {
        "master" => {
            let cleaned = text.trim();
            let Some((fm, body)) = split_frontmatter(cleaned) else {
                return Err(AppError::new(
                    "badMaster",
                    "the presentation qmd needs YAML frontmatter",
                ));
            };
            if !fm.to_ascii_lowercase().contains("revealjs") {
                return Err(AppError::new(
                    "badMaster",
                    "the presentation qmd frontmatter must contain format: revealjs",
                ));
            }
            if has_executable_chunk(body) {
                return Err(AppError::new(
                    "badMaster",
                    "the presentation qmd cannot contain executable code chunks",
                ));
            }
            if body.lines().any(|line| include_file(line).is_some()) {
                return Err(AppError::new(
                    "badMaster",
                    "the presentation qmd is one file; remove the include shortcodes",
                ));
            }
            let fm = localise_theme_paths(&site, &embed_false(fm));
            format!("---\n{}\n---\n\n{}\n", fm.trim_end(), body.trim())
        }
        "title" => {
            let title_fm = {
                let cleaned = text.trim();
                let fm = split_frontmatter(cleaned)
                    .map(|(fm, _)| fm)
                    .unwrap_or(cleaned);
                fm.to_string()
            };
            let mut fm = frontmatter.to_string();
            for key in TITLE_SLIDE_KEYS {
                let block = top_level_block(&title_fm, key);
                fm = replace_top_level_block(&fm, key, block.as_deref());
            }
            format!("---\n{}\n---\n\n{}\n", fm.trim_end(), body.trim())
        }
        other => {
            let sections = parse_sections(body);
            let index = if let Some(file) = other.strip_prefix("slide:") {
                let file = safe_slide_file(file)?;
                let title = deck
                    .slides
                    .iter()
                    .find(|slide| slide.file == file)
                    .map(|slide| slide.title.clone())
                    .unwrap_or_default();
                let wanted = normalise_title(&title);
                sections
                    .iter()
                    .position(|section| normalise_title(&section.title) == wanted)
                    .or_else(|| {
                        slide_number_from_file(&file)
                            .and_then(|number| number.checked_sub(1))
                            .and_then(|index| {
                                sections
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, section)| section.level == 2)
                                    .nth(index)
                                    .map(|(index, _)| index)
                            })
                    })
                    .ok_or_else(|| {
                        AppError::new(
                            "badSlide",
                            format!("the slide {file} is not in {MASTER_FILE}"),
                        )
                    })?
            } else if let Some(rest) = other.strip_prefix("section:") {
                rest.parse::<usize>().map_err(|_| {
                    AppError::new("badSource", format!("invalid source view {other}"))
                })?
            } else {
                return Err(AppError::new(
                    "badSource",
                    format!("unknown source view {other}"),
                ));
            };
            let target = sections.get(index).ok_or_else(|| {
                AppError::new("badSource", format!("source section {index} no longer exists"))
            })?;
            let mut new_text = strip_frontmatter(text.trim()).trim().to_string();
            if parse_heading_line(new_text.lines().next().unwrap_or("")).is_none() {
                // Keep the section's heading if the user edited only the body.
                if (target.level == 1 || target.level == 2)
                    && !target.title.is_empty()
                {
                    let hashes = "#".repeat(target.level);
                    new_text = format!("{hashes} {}\n\n{}", target.title, new_text);
                }
            }
            if new_text.is_empty() {
                return Err(AppError::new("badSource", "a slide cannot be empty"));
            }
            if has_executable_chunk(&new_text) {
                return Err(AppError::new(
                    "badSource",
                    "the slide cannot contain executable code chunks",
                ));
            }
            let mut rebuilt: Vec<String> = Vec::with_capacity(sections.len());
            for (section_index, section) in sections.iter().enumerate() {
                if section_index == index {
                    rebuilt.push(new_text.trim().to_string());
                } else {
                    rebuilt.push(section.text.clone());
                }
            }
            format!(
                "---\n{}\n---\n\n{}\n",
                frontmatter.trim_end(),
                rebuilt.join("\n\n")
            )
        }
    };

    atomic_write(&site.join(MASTER_FILE), next_master.as_bytes())?;
    sync_manifest_from_master(&site, &next_master, &deck.title)?;
    load(chapter)?
        .ok_or_else(|| AppError::new("badPresent", "the presentation qmd cannot be loaded back"))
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
        assert!(
            !master.contains("{{< include"),
            "the single master must inline slides, not include them: {master}"
        );
        assert!(master.contains("## One"));
        assert!(master.contains("## Two"));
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
        assert!(!master.contains("{{< include"));
        assert!(master.contains("## One"));
        assert!(master.contains("## Two"));
        assert!(master.contains("embed-resources: false"));
    }

    #[test]
    fn writes_and_loads_a_deck() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        let master = "---\ntitle: My deck\nformat: revealjs\nembed-resources: true\n---\n\n{{< include present-slides-1.qmd >}}\n\n{{< include present-slides-2.qmd >}}\n";
        let deck = write_deck(&chapter, &deck_json(master)).unwrap();
        assert_eq!(deck.slides.len(), 2);
        let site = site_dir(&chapter).unwrap();
        assert!(site.join("present-master.qmd").is_file());
        assert!(
            !site.join("present-slides-1.qmd").exists(),
            "single-qmd builds must not write slide source files"
        );
        let master_text = fs::read_to_string(site.join(MASTER_FILE)).unwrap();
        assert!(!master_text.contains("{{< include"));
        assert!(master_text.contains("## One"));
        assert!(master_text.contains("## Two"));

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
        let qmd = slide_document(&template, "## One\n\nHello **world**.");
        let fingerprint = preview_fingerprint(&template, &qmd);
        let (html_name, manifest_name) = preview_names("present-slides-1.qmd").unwrap();
        fs::create_dir_all(site.join("present-render-slide-1_files")).unwrap();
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

        // Editing the single master changes the extracted slide and its
        // fingerprint, so the cached preview becomes stale.
        let updated = master_text.replace("Hello **world**.", "Changed after the render.");
        fs::write(site.join(MASTER_FILE), updated).unwrap();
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
        let deck = write_deck(&chapter, &deck_json(master)).unwrap();
        let site = site_dir(&chapter).unwrap();
        for (index, file) in ["present-slides-1.qmd", "present-slides-2.qmd"]
            .iter()
            .enumerate()
        {
            let qmd = &deck.slides[index].qmd;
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
            assert!(!site.join(file).exists(), "{file} must not be a source file");
        }
    }

    #[test]
    fn editing_the_master_updates_every_extracted_slide_template() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        let master = "---\ntitle: My deck\nformat: revealjs\nembed-resources: true\n---\n\n{{< include present-slides-1.qmd >}}\n\n{{< include present-slides-2.qmd >}}\n";
        write_deck(&chapter, &deck_json(master)).unwrap();
        let site = site_dir(&chapter).unwrap();
        let current = fs::read_to_string(site.join(MASTER_FILE)).unwrap();
        let updated = current.replace("embed-resources: false", "theme: dark\nembed-resources: false");
        fs::write(site.join(MASTER_FILE), updated).unwrap();
        let loaded = load(&chapter).unwrap().unwrap();
        for (index, slide) in loaded.slides.iter().enumerate() {
            assert!(slide.qmd.contains("theme: dark"), "slide {index} did not get the theme");
            assert!(
                slide.qmd.contains("Hello **world**.") || slide.qmd.contains("- a\n- b"),
                "slide {index} lost its body"
            );
        }
    }

    #[test]
    fn source_views_edit_the_single_master_and_title_slide() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        let master = "---\ntitle: My deck\nsubtitle: A talk\nauthor: CERFACS\nformat: revealjs\nembed-resources: true\n---\n\n{{< include present-slides-1.qmd >}}\n\n{{< include present-slides-2.qmd >}}\n";
        write_deck(&chapter, &deck_json(master)).unwrap();
        let source = load_source(&chapter).unwrap().unwrap();
        assert_eq!(source.files[0].id, "master");
        assert_eq!(source.files[1].id, "title");
        assert!(source.files.iter().any(|file| file.kind == "slide"));
        let slide_file = source
            .files
            .iter()
            .find(|file| file.kind == "slide")
            .unwrap();
        let edited = slide_file.qmd.replace("Hello **world**.", "Edited from Source.");
        let deck = save_source(&chapter, &slide_file.id, &edited).unwrap();
        assert!(deck.master.contains("Edited from Source."));
        assert!(!deck.master.contains("Hello **world**."));

        let title_qmd = "---\ntitle: New title\nsubtitle: New subtitle\nauthor: CERFACS\n---\n";
        let deck = save_source(&chapter, "title", title_qmd).unwrap();
        assert!(deck.master.contains("title: New title"));
        assert!(deck.master.contains("subtitle: New subtitle"));
        assert!(deck.master.contains("author: CERFACS"));
    }

    #[test]
    fn the_master_check_preserves_title_slide_values_and_restores_a_blanked_subtitle() {
        let tmp = tempfile::tempdir().unwrap();
        let site = tmp.path().join("_site/chapter-01");
        fs::create_dir_all(&site).unwrap();
        let previous = "---\ntitle: Talk\nsubtitle: Chapter 3 — the fine case\nauthor: Amal, Paul\ndate: today\nformat: revealjs\n---\n\n## One\n\nBody\n";
        let answer = "---\ntitle: Talk\nsubtitle: \"\"\nauthor: Amal, Paul\ndate: today\nformat: revealjs\nembed-resources: true\n---\n\n## One\n\nBody\n";
        let checked = normalise_checked_master(answer, previous, &site).unwrap();
        assert!(checked.contains("subtitle: Chapter 3 — the fine case"), "{checked}");
        assert!(!checked.contains("subtitle: \"\""), "{checked}");
        assert!(checked.contains("embed-resources: false"));
    }

    #[test]
    fn legacy_master_with_includes_is_migrated_to_one_qmd() {
        let tmp = chapter();
        let chapter = tmp.path().join("chapter-01");
        let master = "---\ntitle: My deck\nformat: revealjs\nembed-resources: true\n---\n\n{{< include present-slides-1.qmd >}}\n\n{{< include present-slides-2.qmd >}}\n";
        write_deck(&chapter, &deck_json(master)).unwrap();
        let site = site_dir(&chapter).unwrap();
        let single = fs::read_to_string(site.join(MASTER_FILE)).unwrap();
        // Simulate an old deck: master with includes + slide source files.
        let legacy = "---\ntitle: My deck\nformat: revealjs\nembed-resources: false\n---\n\n{{< include present-slides-1.qmd >}}\n\n{{< include present-slides-2.qmd >}}\n";
        fs::write(site.join(MASTER_FILE), legacy).unwrap();
        fs::write(site.join("present-slides-1.qmd"), "---\nformat: revealjs\n---\n\n## One\n\nOld body.\n").unwrap();
        fs::write(site.join("present-slides-2.qmd"), "---\nformat: revealjs\n---\n\n## Two\n\nOld two.\n").unwrap();
        let loaded = load(&chapter).unwrap().unwrap();
        assert!(!loaded.master.contains("{{< include"));
        assert!(loaded.master.contains("## One"));
        assert!(loaded.master.contains("## Two"));
        assert!(!site.join("present-slides-1.qmd").exists());
        let _ = single;
    }

    #[test]
    fn template_assets_are_copied_as_real_files_and_css_imports_resolve() {
        let tmp = tempfile::tempdir().unwrap();
        let site = tmp.path().join("_site/chapter-01");
        fs::create_dir_all(&site).unwrap();
        let template = tmp.path().join("template/_common");
        fs::create_dir_all(template.join("fonts")).unwrap();
        for name in CERFACS_ASSETS {
            fs::write(template.join(name), format!("/* {name} */")).unwrap();
        }
        fs::write(
            template.join("deck_res2560x1440.css"),
            "@import url(\"cerfacs_theme.css\");\n/* 2560 */",
        )
        .unwrap();
        fs::write(
            template.join("cerfacs_theme.css"),
            "@import url(\"./fonts/source-sans-pro/source-sans-pro.css\");",
        )
        .unwrap();
        fs::write(template.join("fonts/source-sans-pro.css"), "/* font */").unwrap();
        let chapter = tmp.path().join("chapter-01");
        fs::create_dir_all(&chapter).unwrap();
        ensure_cerfacs_assets_with(&chapter, &site, Some(&template)).unwrap();
        for name in CERFACS_ASSETS {
            let path = site.join(name);
            assert!(path.is_file(), "{name} was not copied");
            let meta = fs::symlink_metadata(&path).unwrap();
            assert!(!meta.file_type().is_symlink(), "{name} must be a real file, not a symlink");
        }
        assert!(site.join(DECK_LOCAL_PATHS_FILE).is_file());
        // An escaping external CSS is copied (not symlinked) with its import.
        let external = tmp.path().join("external");
        fs::create_dir_all(&external).unwrap();
        let css = external.join("deck.css");
        fs::write(&css, "@import url(\"extra.css\");\n/* deck */").unwrap();
        fs::write(external.join("extra.css"), "/* extra */").unwrap();
        let frontmatter = format!(
            "format: revealjs\ntheme: [default, {}]\ncss: [{}]\n",
            external.join("cerfacs.scss").display(),
            css.display()
        );
        let localised = localise_theme_paths(&site, &frontmatter);
        assert!(localised.contains("numtac-asset-"), "{localised}");
        let css_name = localised
            .lines()
            .find(|line| line.starts_with("css:"))
            .and_then(|line| line.split("numtac-asset-").nth(1))
            .map(|rest| rest.split([']', ',', ' ']).next().unwrap().to_string())
            .unwrap();
        let copied = site.join(format!("numtac-asset-{css_name}"));
        assert!(copied.is_file(), "the external CSS was not copied into the site");
        assert!(!fs::symlink_metadata(&copied).unwrap().file_type().is_symlink());
        assert!(site.join("extra.css").is_file(), "the CSS @import was not copied locally");
    }

    #[test]
    fn embedded_generic_theme_is_staged_when_no_template_is_available() {
        let tmp = tempfile::tempdir().unwrap();
        let site = tmp.path().join("_site/chapter-01");
        fs::create_dir_all(&site).unwrap();
        ensure_cerfacs_assets_with(Path::new("/tmp"), &site, None).unwrap();
        for name in GENERIC_ASSETS {
            let path = site.join(name);
            assert!(path.is_file(), "{name} was not staged");
            assert!(
                !fs::symlink_metadata(&path).unwrap().file_type().is_symlink(),
                "{name} must be a real file, not a symlink"
            );
        }
        let frontmatter = "format: revealjs\ntheme: default\ncss: [deck.css]\ninclude-in-header: [deck-head.html]\ninclude-after-body: [deck-local-paths.html]\n";
        let localised = localise_theme_paths(&site, frontmatter);
        assert!(localised.contains("theme: [default, generic.scss]"), "{localised}");
        assert!(localised.contains("css: [deck.css]"), "{localised}");
        assert!(localised.contains("include-in-header: [deck-head.html]"), "{localised}");
        assert!(localised.contains("include-after-body: [deck-local-paths.html]"), "{localised}");

        let array_theme = localise_theme_paths(&site, "theme: [default]\n");
        assert!(
            array_theme.contains("theme: [default, generic.scss]"),
            "{array_theme}"
        );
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
            let copy = site.join(format!("numtac-asset-{name}"));
            assert!(copy.is_file(), "the site-local asset copy is missing: {name}");
            assert!(
                !fs::symlink_metadata(&copy).unwrap().file_type().is_symlink(),
                "the site-local asset must be a real file, not a symlink: {name}"
            );
        }

        let master = format!("---\ntitle: Talk\n{frontmatter}---\n\n## A\n");
        let render = render_master_text(&site, &master, &[]).unwrap();
        assert!(render.contains("numtac-asset-"), "{render}");
    }

    #[test]
    fn pdf_python_looks_in_portable_venv_locations() {
        let candidates: Vec<String> = pdf_python_candidates("/home/alice")
            .into_iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        assert!(candidates.iter().any(|p| p.ends_with("src/madhavam39/bin/python")));
        assert!(candidates.iter().any(|p| p.ends_with(".venvs/numtac/bin/python")));
        assert!(candidates.iter().any(|p| p.ends_with(".local/bin/python3")));
    }

    #[test]
    fn pdf_export_uses_the_platform_opener() {
        #[cfg(target_os = "macos")]
        assert_eq!(open_program(), Some("open"));
        #[cfg(all(unix, not(target_os = "macos")))]
        assert_eq!(open_program(), Some("xdg-open"));
        #[cfg(not(unix))]
        assert_eq!(open_program(), None);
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
