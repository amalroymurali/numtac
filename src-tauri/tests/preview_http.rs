//! End-to-end HTTP tests for the plot server: real socket, real request.

use std::net::SocketAddr;
use std::path::PathBuf;

use numtacstudio_lib::preview_server::serve;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::oneshot;

fn study() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let chapter = tmp.path().join("chapter-01");
    std::fs::create_dir_all(chapter.join("plots").join("nested")).unwrap();
    std::fs::create_dir_all(chapter.join("data")).unwrap();
    std::fs::write(chapter.join("plots").join("figure.html"), "<html>ok</html>").unwrap();
    std::fs::write(
        chapter.join("plots").join("nested").join("data.csv"),
        "a,b\n1,2\n",
    )
    .unwrap();
    std::fs::write(chapter.join("data").join("secret.csv"), "secret").unwrap();
    std::fs::write(
        chapter.join("dashboard.html"),
        "<html><title>dashboard</title></html>",
    )
    .unwrap();
    let site = tmp.path().join("_site").join("chapter-01");
    std::fs::create_dir_all(site.join("present-render_files").join("libs")).unwrap();
    std::fs::write(
        site.join("present-master.html"),
        "<html><title>deck</title></html>",
    )
    .unwrap();
    std::fs::write(
        site.join("present-render_files")
            .join("libs")
            .join("reveal.js"),
        "reveal",
    )
    .unwrap();
    tmp
}

async fn spawn_server(root: PathBuf) -> (SocketAddr, oneshot::Sender<()>) {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let (shutdown, signal) = oneshot::channel::<()>();

    tokio::spawn(async move {
        let _ = serve(listener, root, async move {
            let _ = signal.await;
        })
        .await;
    });

    (address, shutdown)
}

async fn get(address: SocketAddr, path: &str) -> String {
    get_with(address, path, &[]).await
}

async fn get_with(address: SocketAddr, path: &str, headers: &[(&str, &str)]) -> String {
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    let extra: String = headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n{extra}Connection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();

    let mut buffer = Vec::new();
    stream.read_to_end(&mut buffer).await.unwrap();
    String::from_utf8_lossy(&buffer).into_owned()
}

#[tokio::test]
async fn serves_the_chapter_dashboard() {
    let tmp = study();
    let (address, _shutdown) = spawn_server(tmp.path().to_path_buf()).await;

    let response = get(address, "/dashboard/chapter-01").await;
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(
        response.to_ascii_lowercase().contains("content-type: text/html"),
        "{response}"
    );
    assert!(response.contains("<title>dashboard</title>"), "{response}");
}

#[tokio::test]
async fn refuses_a_traversing_dashboard_chapter() {
    let tmp = study();
    let (address, _shutdown) = spawn_server(tmp.path().to_path_buf()).await;

    let response = get(address, "/dashboard/..").await;
    assert!(
        response.starts_with("HTTP/1.1 400") || response.starts_with("HTTP/1.1 404"),
        "{response}"
    );
}

#[tokio::test]
async fn serves_the_generated_present_deck() {
    let tmp = study();
    let (address, _shutdown) = spawn_server(tmp.path().to_path_buf()).await;

    let response = get(address, "/present/chapter-01/present-master.html").await;
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(
        response.to_ascii_lowercase().contains("content-type: text/html"),
        "{response}"
    );
    assert!(response.contains("<title>deck</title>"), "{response}");
}

#[tokio::test]
async fn serves_the_present_support_folder() {
    let tmp = study();
    let (address, _shutdown) = spawn_server(tmp.path().to_path_buf()).await;

    let response = get(
        address,
        "/present/chapter-01/present-render_files/libs/reveal.js",
    )
    .await;
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(
        response
            .to_ascii_lowercase()
            .contains("content-type: text/javascript"),
        "{response}"
    );
    assert!(response.ends_with("reveal"), "{response}");
}

#[tokio::test]
async fn revalidates_an_unchanged_present_file_with_an_etag() {
    let tmp = study();
    let (address, _shutdown) = spawn_server(tmp.path().to_path_buf()).await;

    let first = get(address, "/present/chapter-01/present-master.html").await;
    assert!(first.starts_with("HTTP/1.1 200 OK"), "{first}");
    assert!(
        first.to_ascii_lowercase().contains("cache-control: no-cache"),
        "{first}"
    );
    let etag = first
        .lines()
        .find(|line| line.to_ascii_lowercase().starts_with("etag:"))
        .and_then(|line| line.split_once(':').map(|(_, value)| value.trim().to_string()))
        .expect("the present file has no ETag");

    let second = get_with(
        address,
        "/present/chapter-01/present-master.html",
        &[("If-None-Match", &etag)],
    )
    .await;
    assert!(second.starts_with("HTTP/1.1 304"), "{second}");
}

#[tokio::test]
async fn refuses_present_traversal() {
    let tmp = study();
    let (address, _shutdown) = spawn_server(tmp.path().to_path_buf()).await;

    let response = get(address, "/present/chapter-01/../secret.txt").await;
    assert!(
        response.starts_with("HTTP/1.1 403") || response.starts_with("HTTP/1.1 404"),
        "{response}"
    );
}

#[tokio::test]
async fn serves_plot_html_with_the_right_content_type() {
    let tmp = study();
    let (address, _shutdown) = spawn_server(tmp.path().to_path_buf()).await;

    let response = get(address, "/plots/chapter-01/figure.html").await;
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(
        response.to_ascii_lowercase().contains("content-type: text/html"),
        "{response}"
    );
    assert!(response.ends_with("<html>ok</html>"), "{response}");
}

#[tokio::test]
async fn serves_nested_plot_assets() {
    let tmp = study();
    let (address, _shutdown) = spawn_server(tmp.path().to_path_buf()).await;

    let response = get(address, "/plots/chapter-01/nested/data.csv").await;
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(
        response.to_ascii_lowercase().contains("content-type: text/csv"),
        "{response}"
    );
    assert!(response.ends_with("a,b\n1,2\n"), "{response}");
}

#[tokio::test]
async fn refuses_percent_encoded_traversal() {
    let tmp = study();
    let (address, _shutdown) = spawn_server(tmp.path().to_path_buf()).await;

    let response = get(address, "/plots/chapter-01/%2e%2e/data/secret.csv").await;
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    assert!(!response.contains("secret"), "{response}");
}

#[tokio::test]
async fn answers_404_for_missing_files_and_chapters() {
    let tmp = study();
    let (address, _shutdown) = spawn_server(tmp.path().to_path_buf()).await;

    assert!(get(address, "/plots/chapter-01/nope.html")
        .await
        .starts_with("HTTP/1.1 404"));
    assert!(get(address, "/plots/chapter-09/figure.html")
        .await
        .starts_with("HTTP/1.1 404"));
}

#[tokio::test]
async fn health_endpoint_answers_ok() {
    let tmp = study();
    let (address, _shutdown) = spawn_server(tmp.path().to_path_buf()).await;

    let response = get(address, "/health").await;
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(response.ends_with("ok"), "{response}");
}
