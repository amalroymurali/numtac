//! `preview_server` — a loopback HTTP server for chapter `plots/` assets.
//!
//! Instruction Set §2/§5: a Rust (axum) server inside the Tauri backend serves
//! interactive plot HTML to an `<iframe>`. It must never expose anything
//! outside `<study>/<chapter>/plots`, so every request is canonicalised and
//! checked against that folder before a byte is read.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use axum::{
    extract::{Path as AxumPath, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use serde::Serialize;
use tokio::sync::oneshot;

use crate::error::{AppError, AppResult};
use crate::fs_guard::DASHBOARD_FILE;
use crate::present;

/// Tauri-managed state: at most one preview server per app instance.
#[derive(Default)]
pub struct PreviewServer {
    running: Mutex<Option<Running>>,
}

struct Running {
    port: u16,
    root: PathBuf,
    shutdown: Option<oneshot::Sender<()>>,
}

struct ServerState {
    root: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewInfo {
    pub port: u16,
    /// e.g. `http://127.0.0.1:51234`
    pub base_url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlotEntry {
    /// Path relative to `plots/`, with forward slashes.
    pub name: String,
    pub bytes: u64,
    pub modified_at_ms: u64,
}

/// Intrinsic page size declared by a standalone HTML plot's body CSS.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlotDimensions {
    pub width: u32,
    pub height: u32,
}

/// The artifact chosen for one requested visual plot destination.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlotArtifact {
    /// Path relative to `plots/` of the chosen file.
    pub name: String,
    /// Destination the caller asked for.
    pub requested: String,
    /// Destination actually served (may be a fallback).
    pub resolved_destination: String,
    /// True when the chosen artifact is not the requested destination.
    pub fallback: bool,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

fn base_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

impl PreviewServer {
    /// Starts (or reuses) the server for `root` on an ephemeral loopback port.
    pub async fn start(&self, root: &Path) -> AppResult<PreviewInfo> {
        let root = root.canonicalize().map_err(|err| {
            AppError::new("io", format!("cannot resolve {}: {err}", root.display()))
        })?;

        {
            let guard = self
                .running
                .lock()
                .map_err(|_| AppError::new("internal", "preview server lock poisoned"))?;
            if let Some(running) = guard.as_ref() {
                if running.root == root {
                    return Ok(PreviewInfo {
                        port: running.port,
                        base_url: base_url(running.port),
                    });
                }
            }
        }

        let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .map_err(|err| AppError::new("io", format!("cannot bind preview server: {err}")))?;
        let port = listener
            .local_addr()
            .map_err(|err| {
                AppError::new("io", format!("cannot read preview server address: {err}"))
            })?
            .port();

        let (shutdown, signal) = oneshot::channel::<()>();
        let served_root = root.clone();
        tauri::async_runtime::spawn(async move {
            let stopped = serve(listener, served_root, async move {
                let _ = signal.await;
            })
            .await;
            if let Err(err) = stopped {
                eprintln!("NumTacStudio preview server stopped: {err}");
            }
        });

        let mut guard = self
            .running
            .lock()
            .map_err(|_| AppError::new("internal", "preview server lock poisoned"))?;
        let previous = guard.replace(Running {
            port,
            root,
            shutdown: Some(shutdown),
        });
        drop(guard);

        if let Some(mut previous) = previous {
            if let Some(sender) = previous.shutdown.take() {
                let _ = sender.send(());
            }
        }

        Ok(PreviewInfo {
            port,
            base_url: base_url(port),
        })
    }

    pub fn stop(&self) -> AppResult<()> {
        let mut guard = self
            .running
            .lock()
            .map_err(|_| AppError::new("internal", "preview server lock poisoned"))?;
        if let Some(mut running) = guard.take() {
            if let Some(sender) = running.shutdown.take() {
                let _ = sender.send(());
            }
        }
        Ok(())
    }

    pub fn current(&self) -> Option<PreviewInfo> {
        let guard = self.running.lock().ok()?;
        let running = guard.as_ref()?;
        Some(PreviewInfo {
            port: running.port,
            base_url: base_url(running.port),
        })
    }
}

/// Serves `root` on an already-bound listener until `shutdown` resolves.
///
/// Split out from [`PreviewServer::start`] so the HTTP surface can be tested
/// without a Tauri runtime.
pub async fn serve(
    listener: tokio::net::TcpListener,
    root: PathBuf,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let app = Router::new()
        .route("/health", get(health))
        .route("/plots/{chapter}/{*path}", get(plot))
        .route("/dashboard/{chapter}", get(dashboard))
        .route("/present/{chapter}/{*path}", get(present_file))
        .with_state(Arc::new(ServerState { root }));

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await
}

async fn health() -> &'static str {
    "ok"
}

async fn dashboard(
    State(state): State<Arc<ServerState>>,
    AxumPath(chapter): AxumPath<String>,
    request: HeaderMap,
) -> Response {
    let file = match resolve_dashboard(&state.root, &chapter) {
        Ok(file) => file,
        Err(status) => return status.into_response(),
    };

    match tokio::fs::read(&file).await {
        Ok(bytes) => file_response(&file, bytes, &request),
        Err(err) => (
            StatusCode::NOT_FOUND,
            format!("cannot read dashboard: {err}"),
        )
            .into_response(),
    }
}

/// Resolves `<root>/<chapter>/dashboard.html`; the chapter name is a single
/// safe segment and the resolved file must stay inside that chapter folder.
pub fn resolve_dashboard(root: &Path, chapter: &str) -> Result<PathBuf, StatusCode> {
    if !is_safe_segment(chapter) {
        return Err(StatusCode::BAD_REQUEST);
    }

    let folder = root.join(chapter).canonicalize().map_err(|_| StatusCode::NOT_FOUND)?;
    let candidate = folder
        .join(DASHBOARD_FILE)
        .canonicalize()
        .map_err(|_| StatusCode::NOT_FOUND)?;

    if !candidate.starts_with(&folder) {
        return Err(StatusCode::FORBIDDEN);
    }
    if !candidate.is_file() {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(candidate)
}

/// A manual/agent `quarto render` overwrites the app's bridge-injected HTML.
/// Inject it on the way out so the full deck can always be navigated.
fn present_bytes(path: &str, bytes: Vec<u8>) -> Vec<u8> {
    if path != present::MASTER_HTML {
        return bytes;
    }
    match String::from_utf8(bytes) {
        Ok(html) => present::ensure_reveal_bridge(&html).into_bytes(),
        Err(err) => err.into_bytes(),
    }
}

/// Serves the generated Present deck from `_site/<chapter>/`.
async fn present_file(
    State(state): State<Arc<ServerState>>,
    AxumPath((chapter, path)): AxumPath<(String, String)>,
    request: HeaderMap,
) -> Response {
    let file = match resolve_present(&state.root, &chapter, &path) {
        Ok(file) => file,
        Err(status) => return status.into_response(),
    };

    match tokio::fs::read(&file).await {
        Ok(bytes) => file_response(&file, present_bytes(&path, bytes), &request),
        Err(err) => (
            StatusCode::NOT_FOUND,
            format!("cannot read present file: {err}"),
        )
            .into_response(),
    }
}

/// Resolves `<root>/_site/<chapter>/<path>` and proves it stays inside that
/// generated folder. The chapter's own `plots/` are served by [`resolve_plot`];
/// this route only exposes the generated deck and its assets.
pub fn resolve_present(root: &Path, chapter: &str, relative: &str) -> Result<PathBuf, StatusCode> {
    if !is_safe_segment(chapter) {
        return Err(StatusCode::BAD_REQUEST);
    }

    let site = root
        .join("_site")
        .join(chapter)
        .canonicalize()
        .map_err(|_| StatusCode::NOT_FOUND)?;

    let candidate = site.join(relative);
    let candidate = candidate.canonicalize().map_err(|_| StatusCode::NOT_FOUND)?;

    if !candidate.starts_with(&site) {
        return Err(StatusCode::FORBIDDEN);
    }
    if !candidate.is_file() {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(candidate)
}

async fn plot(
    State(state): State<Arc<ServerState>>,
    AxumPath((chapter, path)): AxumPath<(String, String)>,
    request: HeaderMap,
) -> Response {
    let file = match resolve_plot(&state.root, &chapter, &path) {
        Ok(file) => file,
        Err(status) => return status.into_response(),
    };

    match tokio::fs::read(&file).await {
        Ok(bytes) => file_response(&file, bytes, &request),
        Err(err) => (
            StatusCode::NOT_FOUND,
            format!("cannot read plot: {err}"),
        )
            .into_response(),
    }
}

/// Serves a file with a validator so WebKit can reuse the parsed document and
/// decoded images. `no-cache` forces a revalidation, but an unchanged file
/// answers `304` instead of re-downloading megabytes.
fn file_response(file: &Path, bytes: Vec<u8>, request: &HeaderMap) -> Response {
    let etag = etag_for(file);
    if request
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        == Some(etag.as_str())
    {
        let mut response = StatusCode::NOT_MODIFIED.into_response();
        let headers = response.headers_mut();
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        if let Ok(value) = HeaderValue::from_str(&etag) {
            headers.insert(header::ETAG, value);
        }
        return response;
    }

    let mut response = bytes.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type(file)),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    if let Ok(value) = HeaderValue::from_str(&etag) {
        headers.insert(header::ETAG, value);
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn etag_for(file: &Path) -> String {
    let metadata = std::fs::metadata(file).ok();
    let len = metadata.as_ref().map(|meta| meta.len()).unwrap_or(0);
    let modified = metadata
        .as_ref()
        .and_then(|meta| meta.modified().ok())
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    format!("\"{len:x}-{modified:x}\"")
}

/// Resolves `<root>/<chapter>/plots/<path>` and proves it stays inside that
/// plots folder. Symlinks are followed by `canonicalize`, then the resolved
/// path is checked, so a link cannot smuggle a file in from elsewhere.
pub fn resolve_plot(root: &Path, chapter: &str, relative: &str) -> Result<PathBuf, StatusCode> {
    if !is_safe_segment(chapter) {
        return Err(StatusCode::BAD_REQUEST);
    }

    let plots = root.join(chapter).join("plots");
    let plots = plots.canonicalize().map_err(|_| StatusCode::NOT_FOUND)?;

    let candidate = plots.join(relative);
    let candidate = candidate.canonicalize().map_err(|_| StatusCode::NOT_FOUND)?;

    if !candidate.starts_with(&plots) {
        return Err(StatusCode::FORBIDDEN);
    }
    if !candidate.is_file() {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(candidate)
}

/// Resolves `<chapter>/plots/<relative>` for a desktop action such as
/// revealing the file in Finder. The same canonicalise-and-contain check as
/// the HTTP route applies, so a symlink cannot escape `plots/`.
pub fn resolve_chapter_plot(chapter: &Path, relative: &str) -> AppResult<PathBuf> {
    let plots = chapter.join("plots");
    let plots = plots.canonicalize().map_err(|_| {
        AppError::new("notFound", format!("{} does not exist", plots.display()))
    })?;
    let candidate = plots.join(relative);
    let candidate = candidate.canonicalize().map_err(|_| {
        AppError::new("notFound", format!("plot {} does not exist", relative))
    })?;
    if !candidate.starts_with(&plots) {
        return Err(AppError::new(
            "forbidden",
            "the plot must stay inside plots/",
        ));
    }
    if !candidate.is_file() {
        return Err(AppError::new(
            "notFound",
            format!("plot {} is not a file", relative),
        ));
    }
    Ok(candidate)
}

/// Reads the fixed `width`/`height` a Bokeh-style HTML plot declares on its
/// `<body>` or `body { ... }` CSS rule. Returns `None` for responsive pages
/// (e.g. Plotly with `height: 100%`), which then rely on the Markdown size.
pub fn plot_dimensions(chapter: &Path, relative: &str) -> AppResult<Option<PlotDimensions>> {
    let path = resolve_chapter_plot(chapter, relative)?;
    plot_dimensions_file(&path)
}

fn plot_dimensions_file(path: &Path) -> AppResult<Option<PlotDimensions>> {
    if !path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
        .unwrap_or(false)
    {
        return Ok(None);
    }
    let file = std::fs::File::open(path)
        .map_err(|err| AppError::new("io", format!("cannot read {}: {err}", path.display())))?;
    use std::io::Read;
    let mut buffer = Vec::new();
    file.take(128 * 1024)
        .read_to_end(&mut buffer)
        .map_err(|err| AppError::new("io", format!("cannot read {}: {err}", path.display())))?;
    let text = String::from_utf8_lossy(&buffer);
    Ok(parse_body_dimensions(&text))
}

pub fn positive_plot_destination(destination: &str) -> AppResult<&'static [&'static str]> {
    match destination {
        "publication" => Ok(&["publication"]),
        "slide" => Ok(&["slide", "publication"]),
        "screen" => Ok(&["screen", "slide", "publication"]),
        "pdf" => Ok(&["pdf", "publication"]),
        _ => Err(AppError::new(
            "badDestination",
            format!("unknown plot destination {destination}"),
        )),
    }
}

fn artifact_name(base: &str, destination: &str) -> String {
    if destination == "publication" {
        return base.to_string();
    }
    let path = Path::new(base);
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or(base);
    let name = if destination == "pdf" {
        format!("{stem}.pdf")
    } else {
        match path.extension().and_then(|value| value.to_str()) {
            Some(ext) if !ext.is_empty() => format!("{stem}.{destination}.{ext}"),
            _ => format!("{stem}.{destination}"),
        }
    };
    if parent.as_os_str().is_empty() {
        name
    } else {
        format!("{}/{}", parent.to_string_lossy().replace('\\', "/"), name)
    }
}

/// Resolves a plot destination with publication as the terminal fallback.
///
/// The publication artifact (`name` itself) must exist and be non-empty.
/// Screen tries screen, slide, publication; slide tries slide, publication;
/// pdf tries pdf, publication. A derivative older than publication is stale
/// and skipped.
pub fn resolve_plot_artifact(
    chapter: &Path,
    name: &str,
    destination: &str,
) -> AppResult<PlotArtifact> {
    let chain = positive_plot_destination(destination)?;
    let base_path = resolve_chapter_plot(chapter, name).map_err(|_| {
        AppError::new(
            "notFound",
            format!("publication-quality plot {name} does not exist"),
        )
    })?;
    let base_meta = std::fs::metadata(&base_path)
        .map_err(|err| AppError::new("io", format!("cannot stat {}: {err}", base_path.display())))?;
    if !base_meta.is_file() || base_meta.len() == 0 {
        return Err(AppError::new(
            "notFound",
            format!("publication-quality plot {name} is empty"),
        ));
    }
    let base_modified = base_meta.modified().ok();

    for candidate in chain {
        let relative = artifact_name(name, candidate);
        let path = if *candidate == "publication" {
            base_path.clone()
        } else {
            match resolve_chapter_plot(chapter, &relative) {
                Ok(path) => path,
                Err(_) => continue,
            }
        };
        let metadata = match std::fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() && metadata.len() > 0 => metadata,
            _ => continue,
        };
        if *candidate != "publication" {
            if let (Some(base), Some(modified)) = (base_modified, metadata.modified().ok()) {
                if modified < base {
                    continue;
                }
            }
        }
        let dimensions = if *candidate == "pdf" {
            None
        } else {
            plot_dimensions_file(&path).ok().flatten()
        };
        return Ok(PlotArtifact {
            name: relative,
            requested: destination.to_string(),
            resolved_destination: (*candidate).to_string(),
            fallback: *candidate != destination,
            width: dimensions.as_ref().map(|size| size.width),
            height: dimensions.as_ref().map(|size| size.height),
        });
    }
    unreachable!("publication is the last and guaranteed valid artifact")
}

fn css_px(block: &str, property: &str) -> Option<u32> {
    let lower = block.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(property) {
        let start = from + at;
        let before = lower[..start].chars().next_back();
        let after = lower[start + property.len()..].chars().next();
        let boundary = |ch: Option<char>| {
            ch.map(|value| !(value.is_ascii_alphanumeric() || value == '-' || value == '_'))
                .unwrap_or(true)
        };
        from = start + property.len();
        if !boundary(before) || !boundary(after) {
            continue;
        }
        let rest = block[from..].trim_start();
        let Some(rest) = rest.strip_prefix(':') else {
            continue;
        };
        let value = rest.trim_start();
        let digits: String = value
            .chars()
            .take_while(|ch| ch.is_ascii_digit() || *ch == '.')
            .collect();
        let number = digits.parse::<f64>().ok()?;
        if number > 0.0 {
            return Some(number.round() as u32);
        }
    }
    None
}

fn parse_body_dimensions(html: &str) -> Option<PlotDimensions> {
    let lower = html.to_ascii_lowercase();
    // Walk every `{ ... }` block and keep the selector text just before it;
    // only rules whose selector mentions `body` can carry the page size.
    let bytes = lower.as_bytes();
    let mut selector_start = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'{' => {
                let selector = &lower[selector_start..index];
                if let Some(end_rel) = lower[index + 1..].find('}') {
                    let end = index + 1 + end_rel;
                    if selector.contains("body") {
                        let block = &html[index + 1..end];
                        if let (Some(width), Some(height)) =
                            (css_px(block, "width"), css_px(block, "height"))
                        {
                            return Some(PlotDimensions { width, height });
                        }
                    }
                    index = end + 1;
                    selector_start = index;
                    continue;
                }
                break;
            }
            b'}' => {
                selector_start = index + 1;
            }
            _ => {}
        }
        index += 1;
    }
    None
}

/// The platform command that selects `path` in the file manager.
fn reveal_command(path: &Path) -> Command {
    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new("open");
        command.arg("-R").arg(path);
        command
    }
    #[cfg(target_os = "windows")]
    {
        let mut command = Command::new("explorer");
        command.arg(format!("/select,{}", path.display()));
        command
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut command = Command::new("xdg-open");
        command.arg(path.parent().unwrap_or(path));
        command
    }
    #[cfg(not(any(unix, target_os = "windows")))]
    {
        let _ = path;
        Command::new("true")
    }
}

/// Reveals a chapter plot in the OS file manager, returning its absolute path.
pub fn reveal_plot(chapter: &Path, relative: &str) -> AppResult<String> {
    let path = resolve_chapter_plot(chapter, relative)?;
    reveal_command(&path).spawn().map_err(|err| {
        AppError::new(
            "io",
            format!("cannot reveal {} in the file manager: {err}", path.display()),
        )
    })?;
    Ok(path.to_string_lossy().into_owned())
}

fn is_safe_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && !segment.contains('/')
        && !segment.contains('\\')
        && !segment.contains('\0')
}

fn content_type(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase());

    match extension.as_deref() {
        Some("html") | Some("htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("pdf") => "application/pdf",
        Some("csv") => "text/csv; charset=utf-8",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("txt") | Some("md") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Lists every regular file under `<chapter>/plots`, recursively (depth 3).
pub fn list_plots(chapter: &Path) -> AppResult<Vec<PlotEntry>> {
    let plots = chapter.join("plots");
    let plots = plots.canonicalize().map_err(|_| {
        AppError::new("notFound", format!("{} does not exist", plots.display()))
    })?;

    let mut entries = Vec::new();
    walk(&plots, &plots, 0, &mut entries)?;
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<PlotEntry>) -> AppResult<()> {
    if depth > 3 {
        return Ok(());
    }

    let entries = std::fs::read_dir(dir)
        .map_err(|err| AppError::new("io", format!("cannot list {}: {err}", dir.display())))?;

    for entry in entries {
        let entry =
            entry.map_err(|err| AppError::new("io", format!("cannot read entry: {err}")))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }

        let path = entry.path();
        let kind = entry.file_type().map_err(|err| {
            AppError::new("io", format!("cannot stat {}: {err}", path.display()))
        })?;

        if kind.is_dir() {
            walk(root, &path, depth + 1, out)?;
        } else if kind.is_file() {
            let metadata = entry.metadata().ok();
            out.push(PlotEntry {
                name: path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/"),
                bytes: metadata.as_ref().map(|meta| meta.len()).unwrap_or(0),
                modified_at_ms: metadata
                    .as_ref()
                    .and_then(|meta| meta.modified().ok())
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|elapsed| elapsed.as_millis() as u64)
                    .unwrap_or(0),
            });
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn study_with_plot() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let plots = tmp.path().join("chapter-01").join("plots");
        std::fs::create_dir_all(plots.join("nested")).unwrap();
        std::fs::write(plots.join("figure.html"), "<html>ok</html>").unwrap();
        std::fs::write(plots.join("nested").join("data.csv"), "a,b\n").unwrap();
        std::fs::create_dir_all(tmp.path().join("chapter-01").join("data")).unwrap();
        std::fs::write(tmp.path().join("chapter-01").join("data").join("secret.csv"), "x").unwrap();
        tmp
    }

    #[test]
    fn injects_the_reveal_bridge_into_the_master_deck() {
        let html = b"<html><body><p>x</p></body></html>".to_vec();
        let out = present_bytes(present::MASTER_HTML, html);
        assert!(String::from_utf8(out)
            .unwrap()
            .contains("numtac-reveal-bridge"));

        let with =
            b"<html><body><script id=\"numtac-reveal-bridge\"></script></body></html>".to_vec();
        assert_eq!(present_bytes(present::MASTER_HTML, with.clone()), with);

        let other = b"<html><body></body></html>".to_vec();
        assert_eq!(present_bytes("present-slides-1.html", other.clone()), other);
    }

    #[test]
    fn resolves_the_chapter_dashboard() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        std::fs::create_dir_all(&chapter).unwrap();
        std::fs::write(chapter.join("dashboard.html"), "<html></html>").unwrap();

        let resolved = resolve_dashboard(tmp.path(), "chapter-01").unwrap();
        assert!(resolved.ends_with("dashboard.html"));
    }

    #[test]
    fn resolves_the_generated_present_deck() {
        let tmp = tempfile::tempdir().unwrap();
        let site = tmp.path().join("_site").join("chapter-01");
        std::fs::create_dir_all(&site).unwrap();
        std::fs::write(site.join("present-master.html"), "<html></html>").unwrap();

        let resolved = resolve_present(tmp.path(), "chapter-01", "present-master.html").unwrap();
        assert!(resolved.ends_with("present-master.html"));
    }

    #[test]
    fn refuses_present_traversal_and_missing_files() {
        let tmp = tempfile::tempdir().unwrap();
        let site = tmp.path().join("_site").join("chapter-01");
        std::fs::create_dir_all(&site).unwrap();
        std::fs::write(site.join("present-master.html"), "<html></html>").unwrap();
        std::fs::write(tmp.path().join("_site").join("secret.txt"), "secret").unwrap();

        assert_eq!(
            resolve_present(tmp.path(), "chapter-01", "../secret.txt").unwrap_err(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            resolve_present(tmp.path(), "..", "present-master.html").unwrap_err(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            resolve_present(tmp.path(), "chapter-01", "missing.html").unwrap_err(),
            StatusCode::NOT_FOUND
        );
    }

    #[test]
    fn refuses_a_traversing_dashboard_chapter() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(resolve_dashboard(tmp.path(), "..").is_err());
        assert!(resolve_dashboard(tmp.path(), "chapter/../x").is_err());
    }

    #[test]
    fn serves_a_file_inside_plots() {
        let tmp = study_with_plot();
        let resolved = resolve_plot(tmp.path(), "chapter-01", "figure.html").unwrap();
        assert!(resolved.ends_with("figure.html"));
        assert_eq!(content_type(&resolved), "text/html; charset=utf-8");
    }

    #[test]
    fn serves_nested_files_inside_plots() {
        let tmp = study_with_plot();
        let resolved = resolve_plot(tmp.path(), "chapter-01", "nested/data.csv").unwrap();
        assert_eq!(content_type(&resolved), "text/csv; charset=utf-8");
    }

    #[test]
    fn rejects_traversal_out_of_plots() {
        let tmp = study_with_plot();
        assert_eq!(
            resolve_plot(tmp.path(), "chapter-01", "../data/secret.csv").unwrap_err(),
            StatusCode::FORBIDDEN
        );
    }

    #[test]
    fn rejects_absolute_paths_and_bad_chapters() {
        let tmp = study_with_plot();
        assert_eq!(
            resolve_plot(tmp.path(), "chapter-01", "/etc/hosts").unwrap_err(),
            StatusCode::FORBIDDEN
        );
        for chapter in ["..", ".", "", "chapter/01"] {
            assert_eq!(
                resolve_plot(tmp.path(), chapter, "figure.html").unwrap_err(),
                StatusCode::BAD_REQUEST
            );
        }
    }

    #[test]
    fn rejects_unknown_chapters_and_missing_files() {
        let tmp = study_with_plot();
        assert_eq!(
            resolve_plot(tmp.path(), "chapter-09", "figure.html").unwrap_err(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            resolve_plot(tmp.path(), "chapter-01", "nope.html").unwrap_err(),
            StatusCode::NOT_FOUND
        );
    }

    #[test]
    fn lists_plot_files_recursively_and_skips_hidden() {
        let tmp = study_with_plot();
        std::fs::write(
            tmp.path().join("chapter-01").join("plots").join(".DS_Store"),
            "junk",
        )
        .unwrap();

        let chapter = tmp.path().join("chapter-01");
        let entries = list_plots(&chapter).unwrap();
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["figure.html", "nested/data.csv"]);
        assert!(entries[0].bytes > 0);
    }

    #[test]
    fn resolves_a_plot_for_reveal_and_rejects_escape() {
        let tmp = study_with_plot();
        let chapter = tmp.path().join("chapter-01");
        let resolved = resolve_chapter_plot(&chapter, "nested/data.csv").unwrap();
        assert!(resolved.ends_with("nested/data.csv"));
        assert_eq!(
            resolve_chapter_plot(&chapter, "../data/secret.csv")
                .unwrap_err()
                .code,
            "forbidden"
        );
        assert_eq!(
            resolve_chapter_plot(&chapter, "missing.html")
                .unwrap_err()
                .code,
            "notFound"
        );
    }

    #[test]
    fn reads_fixed_body_dimensions_from_html_plots() {
        let tmp = study_with_plot();
        let chapter = tmp.path().join("chapter-01");
        let plot = chapter.join("plots").join("fixed.html");
        std::fs::write(
            &plot,
            "<style>body { margin: 0; width: 1100px; height: 1612px; overflow: auto; }</style>",
        )
        .unwrap();
        assert_eq!(
            plot_dimensions(&chapter, "fixed.html").unwrap(),
            Some(PlotDimensions {
                width: 1100,
                height: 1612
            })
        );
        std::fs::write(&plot, "<style>html, body {height: 100%;}</style>").unwrap();
        assert_eq!(plot_dimensions(&chapter, "fixed.html").unwrap(), None);
    }

    #[test]
    fn resolves_plot_destinations_with_publication_fallback() {
        let tmp = study_with_plot();
        let chapter = tmp.path().join("chapter-01");
        let plots = chapter.join("plots");
        let base = plots.join("figure.html");
        std::fs::write(&base, "<html>pub</html>").unwrap();

        // no variants -> screen/slide/pdf all fall back to publication
        let slide = resolve_plot_artifact(&chapter, "figure.html", "slide").unwrap();
        assert_eq!(slide.name, "figure.html");
        assert_eq!(slide.resolved_destination, "publication");
        assert!(slide.fallback);

        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(plots.join("figure.slide.html"), "<html>slide</html>").unwrap();
        let screen = resolve_plot_artifact(&chapter, "figure.html", "screen").unwrap();
        assert_eq!(screen.name, "figure.slide.html");
        assert_eq!(screen.resolved_destination, "slide");
        assert!(screen.fallback);

        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(plots.join("figure.screen.html"), "<html>screen</html>").unwrap();
        let screen = resolve_plot_artifact(&chapter, "figure.html", "screen").unwrap();
        assert_eq!(screen.name, "figure.screen.html");
        assert_eq!(screen.resolved_destination, "screen");
        assert!(!screen.fallback);

        // newer publication makes the older screen variant stale
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&base, "<html>pub v2</html>").unwrap();
        let screen = resolve_plot_artifact(&chapter, "figure.html", "screen").unwrap();
        assert_eq!(screen.name, "figure.html");
        assert_eq!(screen.resolved_destination, "publication");
        assert!(screen.fallback);

        // missing publication errors even if a derivative exists
        std::fs::remove_file(&base).unwrap();
        assert_eq!(
            resolve_plot_artifact(&chapter, "figure.html", "slide")
                .unwrap_err()
                .code,
            "notFound"
        );

        assert_eq!(
            resolve_plot_artifact(&chapter, "figure.html", "billboard")
                .unwrap_err()
                .code,
            "badDestination"
        );
    }

    #[test]
    fn maps_known_content_types() {
        assert_eq!(content_type(Path::new("a.png")), "image/png");
        assert_eq!(content_type(Path::new("a.JSON")), "application/json");
        assert_eq!(content_type(Path::new("a.unknown")), "application/octet-stream");
        assert_eq!(content_type(Path::new("noext")), "application/octet-stream");
    }
}
