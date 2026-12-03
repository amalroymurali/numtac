//! Dumps the `StudyIndex` JSON for a study root.
//!
//! Usage: cargo run --example dump_index -- ../samples/demo-study
//!
//! The output is the exact payload `open_study` returns to the frontend, so it
//! doubles as the documented example in docs/commands.md and as the fixture for
//! the dev-only `demo.html` page.

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("usage: cargo run --example dump_index -- <study-root>");

    match numtacstudio_lib::chapter_index::open_study(&path) {
        Ok(index) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&index).expect("index serialises")
            );
        }
        Err(err) => {
            eprintln!("{}: {}", err.code, err.message);
            std::process::exit(1);
        }
    }
}
