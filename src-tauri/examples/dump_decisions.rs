//! Dumps the parsed decision blocks of a chapter's workbench log.
//!
//! Usage: cargo run --example dump_decisions -- ../samples/demo-study/chapter-01
//!
//! The output is exactly what `list_decisions` returns, so it doubles as the
//! fixture for the dev-only `demo.html` page.

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("usage: cargo run --example dump_decisions -- <chapter-dir>");

    match numtacstudio_lib::workbench_log::list_decisions(std::path::Path::new(&path)) {
        Ok(decisions) => println!(
            "{}",
            serde_json::to_string_pretty(&decisions).expect("decisions serialise")
        ),
        Err(err) => {
            eprintln!("{}: {}", err.code, err.message);
            std::process::exit(1);
        }
    }
}
