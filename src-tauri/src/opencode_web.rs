//! Embedded OpenCode web UI.
//!
//! The OpenCode v2 web UI is a separate SPA. It normally asks for a pairing
//! link or the service password and stores the connection in localStorage. A
//! cross-origin iframe is a third-party context, so the pairing cookie is
//! blocked and the UI never connects.
//!
//! This module runs a tiny same-origin proxy:
//!   * it serves the OpenCode HTML with a bootstrap script that seeds
//!     `opencode.global.dat:server` with the proxy URL and the service password;
//!   * it forwards every request (assets, JSON API, SSE event stream) to the
//!     shared `opencode service` with that password;
//!   * it applies a session permission profile: the default `read` profile
//!     forces the `plan` agent and denies the built-in edit, shell and browser
//!     tools; the `stage-write` profile forces the `build` agent and allows
//!     edits to the five prose stage files, `dashboard.html` and anything inside
//!     `code/`, `data/` and `plots/` — never `decisions.qmd` (append-only) or
//!     `instruct.qmd`, and never a new file at the chapter root, which would
//!     break the closed schema. The global `shell` MCP server
//!     is deliberately allowed in **both** profiles as an audited escape hatch
//!     for cluster inspection and for a ScratchPad session that must run a
//!     command; every call is logged under `~/.local/state/oc-shell/`. It is a
//!     real shell, so it can also write a file the file rules would refuse —
//!     the log is the control, not the profile.
//!
//! The SPA therefore talks to the proxy as if it were its own server, and the
//! proxy talks to the real service. No third-party cookie is involved.

use std::collections::{HashMap, HashSet};
use std::process::Command;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{header, Method, Request, Response, StatusCode};
use axum::Router;
use serde::Serialize;
use serde_json::{json, Value};
use tokio_stream::wrappers::ReceiverStream;

use crate::agent_runner::tool_path;
use crate::error::{AppError, AppResult};

/// The proxy URL is cached for the app session. Starting it twice would leave
/// two servers and two different localStorage origins.
#[derive(Default)]
pub struct OpenCodeWebState {
    proxy: tokio::sync::Mutex<Option<ProxyHandle>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatProfile {
    /// Read and discuss; no edits, shell or terminal.
    ReadOnly,
    /// Edit the five prose stage files; Instructions and Decisions stay
    /// read-only, and no new chapter-root files may be created.
    StageWrite,
}

impl ChatProfile {
    pub fn parse(value: &str) -> AppResult<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "read" | "read-only" | "readonly" => Ok(Self::ReadOnly),
            "stage-write" | "stage_write" | "write" => Ok(Self::StageWrite),
            other => Err(AppError::new(
                "badProfile",
                format!("unknown OpenCode chat profile: {other}"),
            )),
        }
    }

    fn agent(self) -> &'static str {
        match self {
            Self::ReadOnly => "plan",
            Self::StageWrite => "build",
        }
    }

    fn permissions(self) -> Value {
        match self {
            Self::ReadOnly => read_only_permissions(),
            Self::StageWrite => stage_write_permissions(),
        }
    }
}

#[derive(Clone)]
struct ProxyHandle {
    /// Proxy origin with a trailing slash, e.g. `http://127.0.0.1:51234/`.
    url: String,
    upstream: String,
    password: String,
    /// Which permission profile each session belongs to. The proxy uses this
    /// when the web UI switches agents or patches a session.
    profiles: Arc<tokio::sync::Mutex<HashMap<String, ChatProfile>>>,
    /// Chapter directory of each session, so prompts can carry its BillBoard
    /// mandates.
    chapters: Arc<tokio::sync::Mutex<HashMap<String, String>>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSession {
    pub url: String,
    pub session_id: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LastReply {
    pub session_id: String,
    pub title: String,
    pub text: String,
}

struct ProxyState {
    upstream: String,
    password: String,
    origin: String,
    client: reqwest::Client,
    profiles: Arc<tokio::sync::Mutex<HashMap<String, ChatProfile>>>,
    chapters: Arc<tokio::sync::Mutex<HashMap<String, String>>>,
    /// Sessions that have already received the shared editor writing contract.
    instructed: Arc<tokio::sync::Mutex<HashSet<String>>>,
}

/// Starts the proxy if needed and returns its handle.
async fn ensure(state: &OpenCodeWebState) -> AppResult<ProxyHandle> {
    let mut guard = state.proxy.lock().await;
    if let Some(handle) = guard.as_ref() {
        return Ok(handle.clone());
    }
    let (upstream, password) = discover().await?;
    let handle = start(upstream, password).await?;
    *guard = Some(handle.clone());
    Ok(handle)
}

/// Finds (or creates) the chat session for a title and returns the URL that
/// opens it inside the embedded web UI. `profile` decides whether the session
/// is read-only or may edit the prose stage files.
pub async fn chat_session(
    state: &OpenCodeWebState,
    title: &str,
    directory: Option<&str>,
    fresh: bool,
    profile: ChatProfile,
) -> AppResult<ChatSession> {
    let handle = ensure(state).await?;
    let title = title.trim();
    let title = if title.is_empty() { "OpenCode" } else { title };
    let client = reqwest::Client::new();

    let existing = if fresh {
        None
    } else {
        find_session(&client, &handle, title, directory).await?
    };
    let session_id = match existing {
        Some(id) => id,
        None => create_session(&client, &handle, title, directory, profile).await?,
    };
    handle
        .profiles
        .lock()
        .await
        .insert(session_id.clone(), profile);
    if let Some(directory) = directory.map(str::trim).filter(|value| !value.is_empty()) {
        handle
            .chapters
            .lock()
            .await
            .insert(session_id.clone(), directory.to_string());
    }

    Ok(ChatSession {
        url: session_url(&handle.url, &session_id),
        session_id,
        title: title.to_string(),
    })
}

/// Reads the newest assistant text from one chat session.
pub async fn last_reply(
    state: &OpenCodeWebState,
    session_id: &str,
) -> AppResult<Option<LastReply>> {
    let session_id = session_id.trim();
    if session_id.is_empty() {
        return Ok(None);
    }
    let handle = ensure(state).await?;
    let client = reqwest::Client::new();

    let session = get_json(
        &client,
        &format!("{}/api/session/{session_id}", handle.upstream),
        &handle.password,
    )
    .await?;
    let title = session
        .pointer("/data/title")
        .and_then(Value::as_str)
        .unwrap_or("OpenCode chat")
        .to_string();

    let messages = get_json(
        &client,
        &format!(
            "{}/api/session/{session_id}/message?type=assistant&order=desc&limit=20",
            handle.upstream
        ),
        &handle.password,
    )
    .await?;
    let list = messages
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| messages.as_array());
    let Some(list) = list else {
        return Ok(None);
    };

    for message in list {
        if message.get("type").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let text = assistant_text(message);
        if !text.is_empty() {
            return Ok(Some(LastReply {
                session_id: session_id.to_string(),
                title,
                text,
            }));
        }
    }

    Ok(None)
}

async fn find_session(
    client: &reqwest::Client,
    handle: &ProxyHandle,
    title: &str,
    directory: Option<&str>,
) -> AppResult<Option<String>> {
    let mut url = reqwest::Url::parse(&format!("{}/api/session", handle.upstream))
        .map_err(|err| AppError::new("opencodeWeb", format!("cannot build the session URL: {err}")))?;
    url.query_pairs_mut()
        .append_pair("search", title)
        .append_pair("limit", "50");

    let value = get_json(client, url.as_str(), &handle.password).await?;
    let list = value
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| value.as_array());
    let Some(list) = list else {
        return Ok(None);
    };

    // `search` is fuzzy; only reuse a session whose title matches exactly and
    // whose location is the same study root (two studies may share a name).
    Ok(list
        .iter()
        .find(|session| {
            session.get("title").and_then(Value::as_str) == Some(title)
                && directory.map_or(true, |wanted| {
                    session
                        .pointer("/location/directory")
                        .and_then(Value::as_str)
                        == Some(wanted)
                })
        })
        .and_then(|session| session.get("id").and_then(Value::as_str))
        .map(str::to_string))
}

async fn create_session(
    client: &reqwest::Client,
    handle: &ProxyHandle,
    title: &str,
    directory: Option<&str>,
    profile: ChatProfile,
) -> AppResult<String> {
    let mut body = json!({
        "title": title,
        "agent": profile.agent(),
        "permissions": profile.permissions(),
    });
    if let Some(directory) = directory.map(str::trim).filter(|value| !value.is_empty()) {
        // Scope the chat to the chapter directory, so the agent can read every
        // chapter file with ordinary relative paths.
        body["location"] = json!({ "directory": directory });
    }

    let response = client
        .post(format!("{}/api/session", handle.upstream))
        .basic_auth("opencode", Some(&handle.password))
        .json(&body)
        .send()
        .await
        .map_err(|err| AppError::new("opencodeWeb", format!("cannot create a chat: {err}")))?;
    if !response.status().is_success() {
        return Err(AppError::new(
            "opencodeWeb",
            format!("OpenCode returned {} while creating a chat", response.status()),
        ));
    }
    let value = response
        .json::<Value>()
        .await
        .map_err(|err| AppError::new("opencodeWeb", format!("cannot read the new chat: {err}")))?;
    value
        .pointer("/data/id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| AppError::new("opencodeWeb", "OpenCode did not return a chat id"))
}

async fn start(upstream: String, password: String) -> AppResult<ProxyHandle> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|err| AppError::new("opencodeWeb", format!("cannot bind the web proxy: {err}")))?;
    let addr = listener
        .local_addr()
        .map_err(|err| AppError::new("opencodeWeb", format!("cannot read the proxy address: {err}")))?;
    let origin = format!("http://127.0.0.1:{}", addr.port());
    let client = reqwest::Client::builder()
        // The web UI may redirect; the browser should see the redirect.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|err| AppError::new("opencodeWeb", format!("cannot build the proxy client: {err}")))?;

    let profiles = Arc::new(tokio::sync::Mutex::new(HashMap::new()));
    let chapters = Arc::new(tokio::sync::Mutex::new(HashMap::new()));
    let state = Arc::new(ProxyState {
        upstream: upstream.clone(),
        password: password.clone(),
        origin: origin.clone(),
        client,
        profiles: profiles.clone(),
        chapters: chapters.clone(),
        instructed: Arc::new(tokio::sync::Mutex::new(HashSet::new())),
    });
    let app = Router::new().fallback(proxy).with_state(state);

    tokio::spawn(async move {
        if let Err(err) = axum::serve(listener, app).await {
            eprintln!("opencode web proxy stopped: {err}");
        }
    });

    Ok(ProxyHandle {
        url: format!("{origin}/"),
        upstream,
        password,
        profiles,
        chapters,
    })
}

pub(crate) async fn discover() -> AppResult<(String, String)> {
    let (upstream, password) = tokio::task::spawn_blocking(discover_blocking)
        .await
        .map_err(|err| AppError::new("opencodeWeb", format!("service discovery failed: {err}")))??;
    Ok((upstream, password))
}

fn discover_blocking() -> AppResult<(String, String)> {
    let mut url = opencode_output(&["service", "status"]).unwrap_or_default();
    if !url.starts_with("http") {
        let _ = opencode_output(&["service", "start"]);
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(250));
            url = opencode_output(&["service", "status"]).unwrap_or_default();
            if url.starts_with("http") {
                break;
            }
        }
    }
    if !url.starts_with("http") {
        return Err(AppError::new(
            "opencodeWeb",
            "the OpenCode background service is not running; start it with `opencode service start`",
        ));
    }

    let password = opencode_output(&["service", "get", "password"])?;
    if password.is_empty() {
        return Err(AppError::new(
            "opencodeWeb",
            "the OpenCode service returned an empty password",
        ));
    }

    Ok((url.trim_end_matches('/').to_string(), password))
}

fn opencode_output(args: &[&str]) -> AppResult<String> {
    let output = Command::new("opencode")
        .args(args)
        .env_clear()
        .env("PATH", tool_path())
        .env("HOME", std::env::var("HOME").unwrap_or_default())
        .output()
        .map_err(|err| {
            AppError::new(
                "opencodeWeb",
                format!("cannot run `opencode {}`: {err}", args.join(" ")),
            )
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AppError::new(
            "opencodeWeb",
            format!("`opencode {}` failed: {stderr}", args.join(" ")),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

async fn get_json(client: &reqwest::Client, url: &str, password: &str) -> AppResult<Value> {
    let response = client
        .get(url)
        .basic_auth("opencode", Some(password))
        .send()
        .await
        .map_err(|err| AppError::new("opencodeWeb", format!("cannot reach OpenCode: {err}")))?;
    if !response.status().is_success() {
        return Err(AppError::new(
            "opencodeWeb",
            format!("OpenCode returned {} for {url}", response.status()),
        ));
    }
    response
        .json::<Value>()
        .await
        .map_err(|err| AppError::new("opencodeWeb", format!("cannot parse OpenCode's response: {err}")))
}

async fn proxy(State(state): State<Arc<ProxyState>>, req: Request<Body>) -> Response<Body> {
    let method = req.method().clone();
    let is_get = method == Method::GET;
    let uri = req.uri().clone();

    let headers = req.headers().clone();
    let is_websocket = headers
        .get(header::UPGRADE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("websocket"));
    if is_websocket {
        return proxy_websocket(state, req).await;
    }
    let mut body = match axum::body::to_bytes(req.into_body(), 16 * 1024 * 1024).await {
        Ok(bytes) => bytes.to_vec(),
        Err(_) => return error_response(StatusCode::BAD_REQUEST, "request body too large"),
    };
    if let Some(response) = enforce(&state, &method, uri.path(), &mut body).await {
        return response;
    }

    let query = uri.query().map(|value| format!("?{value}")).unwrap_or_default();
    let url = format!("{}{}{}", state.upstream, uri.path(), query);
    let mut builder = state.client.request(method, &url);
    let mut has_auth = false;
    for (name, value) in headers.iter() {
        if matches!(
            name.as_str(),
            "host" | "connection" | "content-length" | "accept-encoding"
        ) {
            continue;
        }
        if name == header::AUTHORIZATION {
            has_auth = true;
        }
        builder = builder.header(name, value);
    }
    builder = builder.header(header::ACCEPT_ENCODING, "identity");
    if !has_auth {
        builder = builder.basic_auth("opencode", Some(&state.password));
    }
    if !body.is_empty() {
        builder = builder.body(body);
    }

    let upstream = match builder.send().await {
        Ok(response) => response,
        Err(err) => {
            return error_response(
                StatusCode::BAD_GATEWAY,
                &format!("OpenCode proxy error: {err}"),
            )
        }
    };
    let status = upstream.status();
    let content_type = upstream
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let is_event_stream = content_type.starts_with("text/event-stream");
    // The SPA serves the same HTML for `/` and for every client-side route
    // (`/server/<id>/session/<id>`), so every HTML navigation needs the
    // connection bootstrap, not just the root.
    let is_html = is_get && content_type.starts_with("text/html");

    if is_html {
        let html = match upstream.text().await {
            Ok(html) => html,
            Err(err) => {
                return error_response(
                    StatusCode::BAD_GATEWAY,
                    &format!("cannot read the OpenCode web UI: {err}"),
                )
            }
        };
        let html = inject_bootstrap(&html, &state.origin, &state.password);
        return Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .header(header::CACHE_CONTROL, "no-store")
            .body(Body::from(html))
            .unwrap_or_else(|_| {
                error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "cannot build the OpenCode page",
                )
            });
    }

    let mut response = Response::builder().status(status);
    for (name, value) in upstream.headers() {
        if matches!(
            name.as_str(),
            "content-length"
                | "content-encoding"
                | "transfer-encoding"
                | "connection"
                | "content-security-policy"
        ) {
            continue;
        }
        response = response.header(name, value);
    }

    if is_event_stream {
        let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(32);
        tokio::spawn(async move {
            let mut upstream = upstream;
            let mut buffer: Vec<u8> = Vec::new();
            loop {
                match upstream.chunk().await {
                    Ok(Some(chunk)) => {
                        buffer.extend_from_slice(&chunk);
                        while let Some(position) = buffer.iter().position(|byte| *byte == b'\n') {
                            let line: Vec<u8> = buffer.drain(..=position).collect();
                            if tx.send(Ok(Bytes::from(line))).await.is_err() {
                                return;
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(err) => {
                        let _ = tx
                            .send(Err(std::io::Error::new(std::io::ErrorKind::Other, err)))
                            .await;
                        break;
                    }
                }
            }
            if !buffer.is_empty() {
                let _ = tx.send(Ok(Bytes::from(buffer))).await;
            }
        });
        response
            .header(header::CACHE_CONTROL, "no-cache")
            .body(Body::from_stream(ReceiverStream::new(rx)))
            .unwrap_or_else(|_| {
                error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "cannot build the event stream",
                )
            })
    } else {
        let bytes = match upstream.bytes().await {
            Ok(bytes) => bytes,
            Err(err) => {
                return error_response(
                    StatusCode::BAD_GATEWAY,
                    &format!("OpenCode proxy read error: {err}"),
                )
            }
        };
        response.body(Body::from(bytes)).unwrap_or_else(|_| {
            error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "cannot build the proxy response",
            )
        })
    }
}

/// Tunnels the OpenCode web UI's terminal WebSocket to the shared service.
///
/// The browser opens `ws://<proxy>/api/experimental/persistent-pty/<id>/connect`
/// with a single-use ticket from the proxy's `connect-token` call. The service
/// rejects the proxy's browser Origin, so the proxy performs its own handshake
/// without an Origin header (with the service password) and forwards raw
/// WebSocket frames between the two upgraded connections.
async fn proxy_websocket(state: Arc<ProxyState>, mut req: Request<Body>) -> Response<Body> {
    let method = req.method().clone();
    let uri = req.uri().clone();
    let headers = req.headers().clone();
    let path = uri.path();
    let terminal_connect = method == Method::GET
        && path.starts_with("/api/experimental/persistent-pty/")
        && path.ends_with("/connect");
    if !terminal_connect {
        return error_response(
            StatusCode::FORBIDDEN,
            "WebSocket upgrades are only allowed for OpenCode terminals",
        );
    }
    let Some(key) = headers
        .get("sec-websocket-key")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
    else {
        return error_response(StatusCode::BAD_REQUEST, "missing Sec-WebSocket-Key");
    };
    let parsed = match reqwest::Url::parse(&state.upstream) {
        Ok(url) => url,
        Err(err) => {
            return error_response(
                StatusCode::BAD_GATEWAY,
                &format!("invalid OpenCode upstream URL: {err}"),
            )
        }
    };
    let host = parsed.host_str().unwrap_or("127.0.0.1").to_string();
    let port = parsed.port_or_known_default().unwrap_or(80);
    let mut upstream = match tokio::net::TcpStream::connect((host.as_str(), port)).await {
        Ok(stream) => stream,
        Err(err) => {
            return error_response(
                StatusCode::BAD_GATEWAY,
                &format!("cannot reach the OpenCode terminal service: {err}"),
            )
        }
    };

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let query = uri.query().map(|value| format!("?{value}")).unwrap_or_default();
    let authorization = base64_encode(format!("opencode:{}", state.password).as_bytes());
    let mut request = format!(
        "GET {path}{query} HTTP/1.1\r\nHost: {host}:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nAuthorization: Basic {authorization}\r\n"
    );
    for name in ["sec-websocket-protocol", "sec-websocket-extensions"] {
        if let Some(value) = headers.get(name).and_then(|value| value.to_str().ok()) {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    request.push_str("\r\n");
    if let Err(err) = upstream.write_all(request.as_bytes()).await {
        return error_response(
            StatusCode::BAD_GATEWAY,
            &format!("cannot start the OpenCode terminal handshake: {err}"),
        );
    }

    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0_u8; 1024];
    let header_end = loop {
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break position + 4;
        }
        if buffer.len() > 64 * 1024 {
            return error_response(
                StatusCode::BAD_GATEWAY,
                "the OpenCode terminal handshake is too large",
            );
        }
        match upstream.read(&mut chunk).await {
            Ok(0) => {
                return error_response(
                    StatusCode::BAD_GATEWAY,
                    "OpenCode closed the terminal handshake",
                )
            }
            Ok(count) => buffer.extend_from_slice(&chunk[..count]),
            Err(err) => {
                return error_response(
                    StatusCode::BAD_GATEWAY,
                    &format!("cannot read the OpenCode terminal handshake: {err}"),
                )
            }
        }
    };
    let head = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse::<u16>().ok());
    if status_code != Some(101) {
        return error_response(
            StatusCode::BAD_GATEWAY,
            &format!("OpenCode refused the terminal connection: {status_line}"),
        );
    }
    let mut accept = None;
    let mut protocol = None;
    let mut extensions = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim().to_string();
        match name.trim().to_ascii_lowercase().as_str() {
            "sec-websocket-accept" => accept = Some(value),
            "sec-websocket-protocol" => protocol = Some(value),
            "sec-websocket-extensions" => extensions = Some(value),
            _ => {}
        }
    }
    let Some(accept) = accept else {
        return error_response(
            StatusCode::BAD_GATEWAY,
            "OpenCode terminal handshake omitted Sec-WebSocket-Accept",
        );
    };

    let on_upgrade = hyper::upgrade::on(&mut req);
    let leftover = buffer[header_end..].to_vec();
    tokio::spawn(async move {
        let Ok(upgraded) = on_upgrade.await else {
            return;
        };
        let mut client = hyper_util::rt::TokioIo::new(upgraded);
        if !leftover.is_empty() && client.write_all(&leftover).await.is_err() {
            return;
        }
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
    });

    let mut response = Response::builder()
        .status(StatusCode::SWITCHING_PROTOCOLS)
        .header(header::CONNECTION, "Upgrade")
        .header(header::UPGRADE, "websocket")
        .header("sec-websocket-accept", accept);
    if let Some(value) = protocol {
        response = response.header("sec-websocket-protocol", value);
    }
    if let Some(value) = extensions {
        response = response.header("sec-websocket-extensions", value);
    }
    response.body(Body::empty()).unwrap_or_else(|_| {
        error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "cannot build the WebSocket upgrade response",
        )
    })
}

fn base64_encode(input: &[u8]) -> String {
    const ALPHABET: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let first = chunk[0] as u32;
        let second = chunk.get(1).copied().unwrap_or(0) as u32;
        let third = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (first << 16) | (second << 8) | third;
        out.push(ALPHABET[((triple >> 18) & 63) as usize] as char);
        out.push(ALPHABET[((triple >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[((triple >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[(triple & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Applies the session profile guard to the requests that can change a session
/// or a file. Everything else is forwarded unchanged.
async fn enforce(
    state: &ProxyState,
    method: &Method,
    path: &str,
    body: &mut Vec<u8>,
) -> Option<Response<Body>> {
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();

    if *method == Method::POST && path == "/api/experimental/fs/write" {
        return Some(error_response(
            StatusCode::FORBIDDEN,
            "the OpenCode chat cannot use the experimental file writer",
        ));
    }

    if parts.len() >= 4 && parts[0] == "api" && parts[1] == "session" {
        let session_id = parts[2];
        let profile = state
            .profiles
            .lock()
            .await
            .get(session_id)
            .copied()
            .unwrap_or(ChatProfile::ReadOnly);
        match parts.get(3).copied() {
            Some("shell") | Some("terminal") if parts.len() == 4 => {
                return Some(error_response(
                    StatusCode::FORBIDDEN,
                    "the OpenCode chat cannot run shell commands",
                ));
            }
            Some("revert") => {
                return Some(error_response(
                    StatusCode::FORBIDDEN,
                    "the OpenCode chat cannot revert files",
                ));
            }
            Some("prompt") if parts.len() == 4 && *method == Method::POST => {
                if let Err(message) = constrain_session(state, session_id, profile).await {
                    return Some(error_response(StatusCode::BAD_GATEWAY, &message));
                }
                inject_editor_contract(state, session_id, body).await;
                inject_mandates(state, session_id, body).await;
            }
            Some("permission") if parts.len() == 6 && parts[5] == "reply" => {
                if let Some(next) = rewrite_permission_reply(body) {
                    *body = next;
                }
            }
            _ => {}
        }
    }

    if *method == Method::POST && path == "/api/session" {
        if let Some(next) = rewrite_session_create(body) {
            *body = next;
        }
    } else if *method == Method::POST
        && parts.len() == 4
        && parts[0] == "api"
        && parts[1] == "session"
        && parts[3] == "agent"
    {
        let profile = state
            .profiles
            .lock()
            .await
            .get(parts[2])
            .copied()
            .unwrap_or(ChatProfile::ReadOnly);
        if let Some(next) = rewrite_agent_switch(body, profile) {
            *body = next;
        }
    } else if *method == Method::PATCH
        && parts.len() == 3
        && parts[0] == "api"
        && parts[1] == "session"
    {
        let profile = state
            .profiles
            .lock()
            .await
            .get(parts[2])
            .copied()
            .unwrap_or(ChatProfile::ReadOnly);
        if let Some(next) = rewrite_session_patch(body, profile) {
            *body = next;
        }
    }

    None
}

/// Makes sure an existing session is on the agent and ruleset for its profile
/// before it accepts a prompt. This closes the gap left by sessions created
/// outside the embedded UI.
async fn constrain_session(
    state: &ProxyState,
    session_id: &str,
    profile: ChatProfile,
) -> Result<(), String> {
    let url = format!("{}/api/session/{session_id}", state.upstream);
    let response = state
        .client
        .get(&url)
        .basic_auth("opencode", Some(&state.password))
        .send()
        .await
        .map_err(|err| format!("cannot check the OpenCode chat: {err}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "cannot check the OpenCode chat: OpenCode returned {}",
            response.status()
        ));
    }
    let value: Value = response
        .json()
        .await
        .map_err(|err| format!("cannot read the OpenCode chat: {err}"))?;
    let session = value.get("data").unwrap_or(&value);

    if session.get("agent").and_then(Value::as_str) != Some(profile.agent()) {
        let response = state
            .client
            .post(format!("{url}/agent"))
            .basic_auth("opencode", Some(&state.password))
            .json(&json!({ "agent": profile.agent() }))
            .send()
            .await
            .map_err(|err| format!("cannot switch the OpenCode chat agent: {err}"))?;
        if !response.status().is_success() {
            return Err(format!(
                "cannot switch the OpenCode chat agent: OpenCode returned {}",
                response.status()
            ));
        }
    }

    if session.get("permissions") != Some(&profile.permissions()) {
        let response = state
            .client
            .patch(&url)
            .basic_auth("opencode", Some(&state.password))
            .json(&json!({ "permissions": profile.permissions() }))
            .send()
            .await
            .map_err(|err| format!("cannot lock the OpenCode chat: {err}"))?;
        if !response.status().is_success() {
            return Err(format!(
                "cannot lock the OpenCode chat: OpenCode returned {}",
                response.status()
            ));
        }
    }

    Ok(())
}

fn inject_bootstrap(html: &str, origin: &str, password: &str) -> String {
    // The paste repair is a plain script: it must run before OpenCode's own
    // listeners, and it does not need the module scope of the bootstrap.
    let boot = format!(
        "{}\n<script>\n/* numtac paste repair */\n{}\n</script>",
        bootstrap_script(origin, password),
        include_str!("../assets/opencode-paste.js"),
    );
    if let Some(index) = html.find("<script type=\"module\"") {
        format!("{}{}{}", &html[..index], boot, &html[index..])
    } else if let Some(index) = html.find("</head>") {
        format!("{}{}{}", &html[..index], boot, &html[index..])
    } else {
        format!("{boot}{html}")
    }
}

fn bootstrap_script(origin: &str, password: &str) -> String {
    let origin = serde_json::to_string(origin).unwrap_or_else(|_| "\"\"".to_string());
    let password = serde_json::to_string(password).unwrap_or_else(|_| "\"\"".to_string());
    let template = r#"<script>
(function () {
  try {
    localStorage.setItem('opencode.global.dat:server', JSON.stringify({
      list: [{ type: 'http', http: { url: __ORIGIN__, password: __PASSWORD__ } }],
      hidden: {}, lastProjectID: {}, usedProjectIDs: {}, hostnames: {}, projects: {}
    }));
  } catch (e) {}
  var last = null;
  function report() {
    try {
      var match = location.pathname.match(/\/session\/([^/?#]+)/);
      var id = match ? decodeURIComponent(match[1]) : null;
      if (id !== last) {
        last = id;
        parent.postMessage({ type: 'numtac-opencode-session', sessionId: id }, '*');
      }
    } catch (e) {}
  }
  setInterval(report, 500);
  window.addEventListener('popstate', report);
  window.addEventListener('hashchange', report);
  report();
})();
</script>"#;
    template
        .replace("__ORIGIN__", &origin)
        .replace("__PASSWORD__", &password)
}

/// The Plan agent already denies edits; this ruleset also removes the built-in
/// shell and browser tools, so a prompt cannot write through a command or a web
/// app.
///
/// The global `shell` MCP server (`shell_run`) is intentionally not denied: it
/// is the audited escape hatch for cluster inspection (`ssh calypso`, `squeue`,
/// `sacct`). The server appends every call to
/// `~/.local/state/oc-shell/audit.log`, writes full output to a log file, and
/// caps the text returned to the model at 64 KB.
fn read_only_permissions() -> Value {
    // OpenCode matches permission actions against the real tool names, and the
    // toolset varies by model. Deny every write-capable alias we know about:
    // the Plan agent already denies `edit`, but a model that exposes a shell
    // or a Code-Mode `execute` tool must be blocked at the session level too.
    json!([
        { "action": "*", "resource": "*", "effect": "allow" },
        { "action": "edit", "resource": "*", "effect": "deny" },
        { "action": "write", "resource": "*", "effect": "deny" },
        { "action": "shell", "resource": "*", "effect": "deny" },
        { "action": "bash", "resource": "*", "effect": "deny" },
        { "action": "execute", "resource": "*", "effect": "deny" },
        { "action": "terminal", "resource": "*", "effect": "deny" },
        { "action": "task", "resource": "*", "effect": "deny" },
        { "action": "subagent", "resource": "*", "effect": "deny" },
        { "action": "browser", "resource": "*", "effect": "deny" }
    ])
}

/// The shared OpenCode pane may edit the prose stage files. Instructions stays
/// read-only, Decisions is never writable, and no new chapter-root files are
/// allowed: a stray `draft.qmd.bak-…` would block the whole chapter.
fn stage_write_permissions() -> Value {
    let editable = ["scratchpad.qmd", "results.qmd", "draft.qmd", "publish.qmd", "present.qmd"];
    let mut rules = vec![
        json!({ "action": "*", "resource": "*", "effect": "allow" }),
        json!({ "action": "edit", "resource": "*", "effect": "deny" }),
        json!({ "action": "write", "resource": "*", "effect": "deny" }),
        json!({ "action": "shell", "resource": "*", "effect": "deny" }),
        json!({ "action": "bash", "resource": "*", "effect": "deny" }),
        json!({ "action": "execute", "resource": "*", "effect": "deny" }),
        json!({ "action": "terminal", "resource": "*", "effect": "deny" }),
        json!({ "action": "task", "resource": "*", "effect": "deny" }),
        json!({ "action": "subagent", "resource": "*", "effect": "deny" }),
        json!({ "action": "browser", "resource": "*", "effect": "deny" }),
    ];
    for file in editable {
        rules.push(json!({ "action": "edit", "resource": file, "effect": "allow" }));
        rules.push(json!({ "action": "write", "resource": file, "effect": "allow" }));
    }
    // The agent also owns the chapter's own working files: the dashboard and
    // everything inside the three free-form folders. A new file at the chapter
    // root would break the closed schema, so the root itself stays closed.
    for glob in ["dashboard.html", "code/**", "data/**", "plots/**"] {
        rules.push(json!({ "action": "edit", "resource": glob, "effect": "allow" }));
        rules.push(json!({ "action": "write", "resource": glob, "effect": "allow" }));
    }
    // Last match wins: the audit log and the instruction source stay closed even
    // if a glob above ever grows to cover them.
    for file in ["decisions.qmd", "instruct.qmd"] {
        rules.push(json!({ "action": "edit", "resource": file, "effect": "deny" }));
        rules.push(json!({ "action": "write", "resource": file, "effect": "deny" }));
    }
    Value::Array(rules)
}

fn rewrite_session_create(body: &[u8]) -> Option<Vec<u8>> {
    let mut value = parse_object(body)?;
    value
        .as_object_mut()?
        .insert("agent".to_string(), json!("plan"));
    value
        .as_object_mut()?
        .insert("permissions".to_string(), read_only_permissions());
    serde_json::to_vec(&value).ok()
}

fn rewrite_agent_switch(body: &[u8], profile: ChatProfile) -> Option<Vec<u8>> {
    let mut value = parse_object(body)?;
    value
        .as_object_mut()?
        .insert("agent".to_string(), json!(profile.agent()));
    serde_json::to_vec(&value).ok()
}

fn rewrite_session_patch(body: &[u8], profile: ChatProfile) -> Option<Vec<u8>> {
    let mut value = parse_object(body)?;
    value
        .as_object_mut()?
        .insert("permissions".to_string(), profile.permissions());
    serde_json::to_vec(&value).ok()
}

fn rewrite_permission_reply(body: &[u8]) -> Option<Vec<u8>> {
    let mut value = parse_object(body)?;
    value
        .as_object_mut()?
        .insert("reply".to_string(), json!("reject"));
    serde_json::to_vec(&value).ok()
}

/// Prefixes the user's prompt text with the NumTac editor writing contract.
/// The OpenCode prompt body carries the visible user text in `text`; the
/// contract is prepended once per session so the agent always knows that its
/// output is typeset in NumTacStudio's live Markdown editor.
fn rewrite_prompt_contract(body: &[u8], contract: &str) -> Option<Vec<u8>> {
    let mut value = parse_object(body)?;
    let text = value.get("text").and_then(Value::as_str)?;
    let contract = contract.trim_end();
    if contract.is_empty() || text.contains(contract) {
        return None;
    }
    let next = format!("{contract}\n\n---\n\n{text}");
    value
        .as_object_mut()?
        .insert("text".to_string(), json!(next));
    serde_json::to_vec(&value).ok()
}

/// Injects the shared writing contract into the first prompt of each session
/// seen by this proxy. Returns true when the body was rewritten.
async fn inject_editor_contract(state: &ProxyState, session_id: &str, body: &mut Vec<u8>) -> bool {
    let mut instructed = state.instructed.lock().await;
    if instructed.contains(session_id) {
        return false;
    }
    if let Some(next) =
        rewrite_prompt_contract(body, crate::agent_bridge::EDITOR_WRITING_CONTRACT)
    {
        *body = next;
        instructed.insert(session_id.to_string());
        true
    } else {
        false
    }
}

fn rewrite_prompt_prefix(body: &[u8], prefix: &str) -> Option<Vec<u8>> {
    let mut value = parse_object(body)?;
    let text = value.get("text").and_then(Value::as_str)?;
    let prefix = prefix.trim_end();
    if prefix.is_empty() {
        return None;
    }
    let next = format!("{prefix}\n\n---\n\n{text}");
    value
        .as_object_mut()?
        .insert("text".to_string(), json!(next));
    serde_json::to_vec(&value).ok()
}

/// Prepends the chapter's signed BillBoard mandates to every prompt in the
/// session, so a card signed mid-conversation is in force on the next turn.
async fn inject_mandates(state: &ProxyState, session_id: &str, body: &mut Vec<u8>) -> bool {
    let chapter = state.chapters.lock().await.get(session_id).cloned();
    let Some(chapter) = chapter else {
        return false;
    };
    let Ok(block) = crate::mandates::prompt_block(std::path::Path::new(&chapter)) else {
        return false;
    };
    if block.trim().is_empty() {
        return false;
    }
    if let Some(next) = rewrite_prompt_prefix(body, &block) {
        *body = next;
        true
    } else {
        false
    }
}

fn parse_object(body: &[u8]) -> Option<Value> {
    let value: Value = if body.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(body).ok()?
    };
    value.is_object().then_some(value)
}

fn assistant_text(message: &Value) -> String {
    message
        .get("content")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| {
                    if part.get("type").and_then(Value::as_str) == Some("text") {
                        part.get("text").and_then(Value::as_str)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
                .trim()
                .to_string()
        })
        .unwrap_or_default()
}

fn session_url(origin: &str, session_id: &str) -> String {
    let base = origin.trim_end_matches('/');
    format!(
        "{base}/server/{}/session/{session_id}",
        base64url(base.as_bytes())
    )
}

/// The web UI identifies a server by the unpadded base64url of its URL.
fn base64url(input: &[u8]) -> String {
    const ALPHABET: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((n >> 18) & 63) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(n & 63) as usize] as char);
        }
    }
    out
}

fn error_response(status: StatusCode, message: &str) -> Response<Body> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from(message.to_string()))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_matches_the_web_ui_server_segment() {
        assert_eq!(
            base64url(b"http://127.0.0.1:9999"),
            "aHR0cDovLzEyNy4wLjAuMTo5OTk5"
        );
    }

    #[test]
    fn session_url_targets_the_proxy_server_segment() {
        assert_eq!(
            session_url("http://127.0.0.1:9999/", "ses_abc"),
            "http://127.0.0.1:9999/server/aHR0cDovLzEyNy4wLjAuMTo5OTk5/session/ses_abc"
        );
    }

    #[test]
    fn bootstrap_seeds_the_proxy_connection_and_reports_sessions() {
        let script = bootstrap_script("http://127.0.0.1:9999", "p\"w");
        assert!(script.contains("\"http://127.0.0.1:9999\""));
        assert!(script.contains("numtac-opencode-session"));
        assert!(script.contains("p\\\"w"));
    }

    #[test]
    fn the_page_carries_the_paste_repair_before_the_app() {
        let html = inject_bootstrap(
            "<html><head><script type=\"module\" src=\"/app.js\"></script></head><body></body></html>",
            "http://127.0.0.1:9999",
            "pw",
        );
        let paste = html
            .find("numtac paste repair")
            .expect("the paste repair is missing");
        let app = html
            .find("<script type=\"module\"")
            .expect("the app bundle is missing");
        assert!(paste < app, "the paste repair must run before OpenCode");
        assert!(html.contains("__numtacPaste"));
        assert!(html.contains("image/png"));
    }

    #[test]
    fn session_create_is_forced_to_the_plan_agent() {
        let body = serde_json::to_vec(&json!({
            "title": "Chat",
            "model": { "id": "m" }
        }))
        .unwrap();
        let value: Value =
            serde_json::from_slice(&rewrite_session_create(&body).unwrap()).unwrap();
        assert_eq!(value["agent"], "plan");
        assert_eq!(value["title"], "Chat");
        assert_eq!(value["model"]["id"], "m");
        assert_eq!(value["permissions"], read_only_permissions());
    }

    #[test]
    fn empty_session_create_still_gets_the_guard() {
        let value: Value =
            serde_json::from_slice(&rewrite_session_create(&[]).unwrap()).unwrap();
        assert_eq!(value["agent"], "plan");
        assert_eq!(value["permissions"], read_only_permissions());
    }

    #[test]
    fn agent_switch_is_forced_to_the_profile_agent() {
        let body = serde_json::to_vec(&json!({ "agent": "build" })).unwrap();
        let read: Value =
            serde_json::from_slice(&rewrite_agent_switch(&body, ChatProfile::ReadOnly).unwrap())
                .unwrap();
        assert_eq!(read["agent"], "plan");
        let write: Value =
            serde_json::from_slice(&rewrite_agent_switch(&body, ChatProfile::StageWrite).unwrap())
                .unwrap();
        assert_eq!(write["agent"], "build");
    }

    #[test]
    fn session_patch_keeps_the_profile_permissions() {
        let body = serde_json::to_vec(&json!({
            "title": "Renamed",
            "permissions": []
        }))
        .unwrap();
        let read: Value =
            serde_json::from_slice(&rewrite_session_patch(&body, ChatProfile::ReadOnly).unwrap())
                .unwrap();
        assert_eq!(read["title"], "Renamed");
        assert_eq!(read["permissions"], read_only_permissions());
        let write: Value =
            serde_json::from_slice(&rewrite_session_patch(&body, ChatProfile::StageWrite).unwrap())
                .unwrap();
        assert_eq!(write["permissions"], stage_write_permissions());
    }

    fn test_proxy_state() -> ProxyState {
        ProxyState {
            upstream: "http://127.0.0.1:9".to_string(),
            password: "pw".to_string(),
            origin: "http://127.0.0.1:1".to_string(),
            client: reqwest::Client::new(),
            profiles: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            chapters: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            instructed: Arc::new(tokio::sync::Mutex::new(HashSet::new())),
        }
    }

    #[test]
    fn prompt_prefix_keeps_metadata_and_user_text() {
        let body = serde_json::to_vec(&json!({ "text": "Continue", "id": "m1" })).unwrap();
        let next = rewrite_prompt_prefix(&body, "MANDATE").unwrap();
        let value: Value = serde_json::from_slice(&next).unwrap();
        assert_eq!(value["text"], "MANDATE\n\n---\n\nContinue");
        assert_eq!(value["id"], "m1");
        assert!(rewrite_prompt_prefix(&body, " ").is_none());
    }

    async fn enforced_status(state: &ProxyState, method: Method, path: &str) -> Option<StatusCode> {
        let mut body = Vec::new();
        enforce(state, &method, path, &mut body)
            .await
            .map(|response| response.status())
    }

    #[tokio::test]
    async fn web_terminal_endpoints_are_allowed_but_agent_terminals_stay_blocked() {
        let state = test_proxy_state();
        for (method, path) in [
            (Method::POST, "/api/experimental/session/ses_x/terminal"),
            (Method::GET, "/api/experimental/session/ses_x/terminal"),
            (
                Method::GET,
                "/api/experimental/session/ses_x/terminal/read",
            ),
            (
                Method::POST,
                "/api/experimental/persistent-pty/pty_x/connect-token",
            ),
            (Method::PUT, "/api/experimental/persistent-pty/pty_x"),
            (Method::DELETE, "/api/experimental/persistent-pty/pty_x"),
            (
                Method::GET,
                "/api/experimental/persistent-pty/pty_x/connect",
            ),
        ] {
            assert_eq!(
                enforced_status(&state, method.clone(), path).await,
                None,
                "{method} {path} should be allowed for the web terminal"
            );
        }
        for (method, path) in [
            (Method::POST, "/api/session/ses_x/shell"),
            (Method::POST, "/api/session/ses_x/terminal"),
            (Method::POST, "/api/experimental/fs/write"),
        ] {
            assert_eq!(
                enforced_status(&state, method.clone(), path).await,
                Some(StatusCode::FORBIDDEN),
                "{method} {path} must stay blocked for the agent"
            );
        }
    }

    #[test]
    fn basic_auth_base64_pads_correctly() {
        assert_eq!(base64_encode(b"opencode:pw"), "b3BlbmNvZGU6cHc=");
        assert_eq!(base64_encode(b"abc"), "YWJj");
        assert_eq!(base64_encode(b"ab"), "YWI=");
    }

    #[tokio::test]
    async fn terminal_websocket_upgrade_is_tunneled_to_upstream() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let upstream_addr = listener.local_addr().unwrap();
        let upstream = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut head = Vec::new();
            let mut byte = [0_u8; 1];
            while !head.windows(4).any(|window| window == b"\r\n\r\n") {
                let count = socket.read(&mut byte).await.unwrap();
                assert!(count > 0, "client handshake closed early");
                head.push(byte[0]);
            }
            let request = String::from_utf8_lossy(&head).to_string();
            assert!(
                request.starts_with(
                    "GET /api/experimental/persistent-pty/pty_1/connect?ticket=abc&cursor=0 HTTP/1.1\r\n"
                ),
                "unexpected handshake target: {request}"
            );
            let lower = request.to_ascii_lowercase();
            assert!(lower.contains("authorization: basic "));
            assert!(request.contains("Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ=="));
            assert!(!lower.contains("\r\norigin:"), "Origin must be stripped");
            socket
                .write_all(
                    b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: test-accept\r\n\r\nHELLO",
                )
                .await
                .unwrap();
            let mut frame = [0_u8; 4];
            socket.read_exact(&mut frame).await.unwrap();
            assert_eq!(&frame, b"PING");
            socket.write_all(&frame).await.unwrap();
        });

        let handle = start(format!("http://{upstream_addr}"), "pw".to_string())
            .await
            .unwrap();
        let proxy = handle
            .url
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_string();

        let mut stream = tokio::net::TcpStream::connect(&proxy).await.unwrap();
        let request = format!(
            "GET /api/experimental/persistent-pty/pty_1/connect?ticket=abc&cursor=0 HTTP/1.1\r\nHost: {proxy}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nOrigin: http://127.0.0.1:1\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).await.unwrap();

        let mut received = Vec::new();
        let mut temp = [0_u8; 256];
        let header_end = loop {
            if let Some(position) = received
                .windows(4)
                .position(|window| window == b"\r\n\r\n")
            {
                break position + 4;
            }
            let count = stream.read(&mut temp).await.unwrap();
            assert!(count > 0, "proxy closed the WebSocket handshake");
            received.extend_from_slice(&temp[..count]);
        };
        let head = String::from_utf8_lossy(&received[..header_end]).to_string();
        assert!(head.starts_with("HTTP/1.1 101"), "not upgraded: {head}");
        assert!(
            head.to_ascii_lowercase()
                .contains("sec-websocket-accept: test-accept"),
            "accept header missing: {head}"
        );
        let mut leftover = received[header_end..].to_vec();
        while leftover.len() < 5 {
            let count = stream.read(&mut temp).await.unwrap();
            assert!(count > 0, "upstream payload never arrived");
            leftover.extend_from_slice(&temp[..count]);
        }
        assert_eq!(&leftover[..5], b"HELLO");

        stream.write_all(b"PING").await.unwrap();
        let mut echo = [0_u8; 4];
        stream.read_exact(&mut echo).await.unwrap();
        assert_eq!(&echo, b"PING");
        drop(stream);
        upstream.await.unwrap();
    }

    #[tokio::test]
    async fn non_terminal_websocket_upgrades_are_rejected() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let state = Arc::new(test_proxy_state());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = Router::new()
            .fallback(proxy)
            .with_state(state);
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream
            .write_all(
                b"GET /api/event HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
            )
            .await
            .unwrap();
        let mut response = Vec::new();
        let mut temp = [0_u8; 256];
        loop {
            let count = stream.read(&mut temp).await.unwrap();
            if count == 0 {
                break;
            }
            response.extend_from_slice(&temp[..count]);
            if response.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
            }
        }
        assert!(
            String::from_utf8_lossy(&response).starts_with("HTTP/1.1 403"),
            "unexpected response: {}",
            String::from_utf8_lossy(&response)
        );
    }

    #[tokio::test]
    #[ignore = "needs the local OpenCode service"]
    async fn real_web_terminal_connects_through_the_proxy() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let (upstream, password) = discover().await.unwrap();
        let handle = start(upstream, password).await.unwrap();
        let client = reqwest::Client::new();
        let sessions: Value = get_json(
            &client,
            &format!("{}/api/session?limit=1", handle.upstream),
            &handle.password,
        )
        .await
        .unwrap();
        let session = sessions
            .pointer("/data/0/id")
            .or_else(|| sessions.pointer("/0/id"))
            .and_then(Value::as_str)
            .expect("the local OpenCode service has no session")
            .to_string();
        let base = handle.url.trim_end_matches('/');

        let created = client
            .post(format!(
                "{base}/api/experimental/session/{session}/terminal"
            ))
            .json(&json!({
                "args": [],
                "cwd": std::env::temp_dir(),
                "title": "NumTac terminal QA",
                "env": {}
            }))
            .send()
            .await
            .unwrap();
        assert!(created.status().is_success(), "create: {}", created.status());
        let created: Value = created.json().await.unwrap();
        let pty = created
            .pointer("/data/id")
            .and_then(Value::as_str)
            .expect("no pty id")
            .to_string();

        let ticket: Value = client
            .post(format!(
                "{base}/api/experimental/persistent-pty/{pty}/connect-token"
            ))
            .header("x-opencode-ticket", "1")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let ticket = ticket
            .pointer("/data/ticket")
            .and_then(Value::as_str)
            .expect("no terminal ticket")
            .to_string();

        let addr = handle
            .url
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_string();
        let mut stream = tokio::net::TcpStream::connect(&addr).await.unwrap();
        let request = format!(
            "GET /api/experimental/persistent-pty/{pty}/connect?ticket={ticket}&cursor=0&attachment_id=qa&takeover=true&input_protocol=1 HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nOrigin: http://127.0.0.1:1\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = Vec::new();
        let mut temp = [0_u8; 512];
        loop {
            let count = stream.read(&mut temp).await.unwrap();
            assert!(count > 0, "proxy closed the terminal handshake");
            response.extend_from_slice(&temp[..count]);
            if response.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
            }
        }
        let head = String::from_utf8_lossy(&response);
        assert!(head.starts_with("HTTP/1.1 101"), "terminal upgrade failed: {head}");
        drop(stream);

        let removed = client
            .delete(format!(
                "{base}/api/experimental/persistent-pty/{pty}"
            ))
            .send()
            .await
            .unwrap();
        assert!(
            removed.status().is_success(),
            "cannot remove the test terminal: {}",
            removed.status()
        );
    }

    #[test]
    fn profiles_parse_and_default_to_read_only() {
        assert_eq!(ChatProfile::parse("").unwrap(), ChatProfile::ReadOnly);
        assert_eq!(ChatProfile::parse("read").unwrap(), ChatProfile::ReadOnly);
        assert_eq!(
            ChatProfile::parse("stage-write").unwrap(),
            ChatProfile::StageWrite
        );
        assert!(ChatProfile::parse("admin").is_err());
    }

    #[test]
    fn stage_write_permissions_allow_only_the_prose_files() {
        let value = stage_write_permissions();
        let rules = value.as_array().unwrap();
        let allows: Vec<&str> = rules
            .iter()
            .filter(|rule| rule["effect"] == "allow")
            .filter_map(|rule| rule["resource"].as_str())
            .collect();
        for file in [
            "scratchpad.qmd",
            "results.qmd",
            "draft.qmd",
            "publish.qmd",
            "present.qmd",
            "dashboard.html",
            "code/**",
            "data/**",
            "plots/**",
        ] {
            assert!(allows.contains(&file), "{file} is not writable");
        }
        assert!(!allows.contains(&"instruct.qmd"));
        assert!(!allows.contains(&"decisions.qmd"));
        // The audit log and the instruction source stay closed, and the deny
        // comes last so no glob above can re-open them.
        for file in ["decisions.qmd", "instruct.qmd"] {
            assert!(rules.iter().any(|rule| {
                rule["action"] == "edit" && rule["resource"] == file && rule["effect"] == "deny"
            }));
        }
        // The audited `shell` MCP server stays available so a ScratchPad session
        // can run commands; the built-in shell tools stay denied.
        assert!(!rules.iter().any(|rule| {
            rule["action"] == "shell_run" && rule["effect"] == "deny"
        }));
        assert!(rules.iter().any(|rule| {
            rule["action"] == "shell" && rule["effect"] == "deny"
        }));
        assert!(rules.iter().any(|rule| {
            rule["action"] == "terminal" && rule["effect"] == "deny"
        }));
    }

    #[tokio::test]
    #[ignore = "needs the local OpenCode service"]
    async fn stage_write_session_uses_the_build_agent_and_file_rules() {
        let state = OpenCodeWebState::default();
        let dir = std::env::temp_dir().join("numtac-opencode-profile-test");
        std::fs::create_dir_all(&dir).unwrap();
        let chat = chat_session(
            &state,
            "NumTac profile test",
            Some(dir.to_str().unwrap()),
            true,
            ChatProfile::StageWrite,
        )
        .await
        .unwrap();

        let origin = reqwest::Url::parse(&chat.url)
            .unwrap()
            .origin()
            .ascii_serialization();
        let value: Value = reqwest::Client::new()
            .get(format!("{origin}/api/session/{}", chat.session_id))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let session = value.get("data").unwrap_or(&value);
        assert_eq!(session["agent"], "build");
        assert_eq!(session["permissions"], stage_write_permissions());
    }

    #[test]
    fn permission_replies_are_rejected() {
        let body = serde_json::to_vec(&json!({ "reply": "always" })).unwrap();
        let value: Value =
            serde_json::from_slice(&rewrite_permission_reply(&body).unwrap()).unwrap();
        assert_eq!(value["reply"], "reject");
    }

    #[test]
    fn shared_prompt_body_gets_the_editor_writing_contract_once() {
        let body = serde_json::to_vec(&json!({
            "text": "Explain the mesh convention",
            "metadata": { "source": "web" }
        }))
        .unwrap();
        let next = rewrite_prompt_contract(&body, "CONTRACT").expect("body should be rewritten");
        let value: Value = serde_json::from_slice(&next).unwrap();
        let text = value["text"].as_str().unwrap();
        assert!(text.starts_with("CONTRACT\n\n"));
        assert!(text.ends_with("Explain the mesh convention"));
        assert_eq!(value["metadata"]["source"], "web");
        assert!(
            rewrite_prompt_contract(&next, "CONTRACT").is_none(),
            "the contract was injected twice"
        );
        assert!(rewrite_prompt_contract(b"{}", "CONTRACT").is_none());
    }

    #[tokio::test]
    async fn editor_contract_is_injected_once_per_session() {
        let state = test_proxy_state();
        let mut first = serde_json::to_vec(&json!({ "text": "first message" })).unwrap();
        assert!(inject_editor_contract(&state, "ses_1", &mut first).await);
        let value: Value = serde_json::from_slice(&first).unwrap();
        assert!(value["text"]
            .as_str()
            .unwrap()
            .contains("NumTacStudio is a human-machine interface"));

        let mut second = serde_json::to_vec(&json!({ "text": "second message" })).unwrap();
        let unchanged = second.clone();
        assert!(!inject_editor_contract(&state, "ses_1", &mut second).await);
        assert_eq!(second, unchanged, "the contract was re-injected in the same session");

        let mut other = serde_json::to_vec(&json!({ "text": "other session" })).unwrap();
        assert!(inject_editor_contract(&state, "ses_2", &mut other).await);
    }

    #[test]
    fn assistant_text_joins_only_text_parts() {
        let message = json!({
            "content": [
                { "type": "reasoning", "text": "think" },
                { "type": "text", "text": "Hello" },
                { "type": "text", "text": "world" }
            ]
        });
        assert_eq!(assistant_text(&message), "Hello\nworld");

        let tool_only = json!({ "content": [{ "type": "tool", "name": "read" }] });
        assert_eq!(assistant_text(&tool_only), "");
    }
}
