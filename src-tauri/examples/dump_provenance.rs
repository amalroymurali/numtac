//! Dumps the provenance report for a chapter.
//!
//! Usage: cargo run --example dump_provenance -- ../samples/demo-study/chapter-01
//!
//! The output is exactly what `check_provenance` returns, so it doubles as the
//! fixture for the dev-only `demo.html` page.

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("usage: cargo run --example dump_provenance -- <chapter-dir>");

    match numtacstudio_lib::provenance::check(std::path::Path::new(&path)) {
        Ok(report) => println!(
            "{}",
            serde_json::to_string_pretty(&report).expect("report serialises")
        ),
        Err(err) => {
            eprintln!("{}: {}", err.code, err.message);
            std::process::exit(1);
        }
    }
}
