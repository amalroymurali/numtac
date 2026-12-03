//! End-to-end check of chapter discovery against the shipped sample study.
//!
//! `samples/demo-study` is the fixture a human opens first, so it must keep
//! exercising all three outcomes: two legal chapters and one rejected chapter.

use std::path::PathBuf;

use numtacstudio_lib::chapter_index::{open_study, ChapterStatus};
use numtacstudio_lib::fs_guard::ViolationKind;

fn demo_study() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../samples/demo-study")
}

#[test]
fn demo_study_indexes_two_valid_chapters_and_one_rejected() {
    let index = open_study(demo_study().to_str().expect("utf-8 path")).expect("demo study opens");

    assert_eq!(index.name, "demo-study");
    let ids: Vec<&str> = index.chapters.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["chapter-01", "chapter-02", "chapter-03"]);

    assert!(matches!(index.chapters[0].status, ChapterStatus::Valid));
    assert!(matches!(index.chapters[1].status, ChapterStatus::Valid));

    assert_eq!(
        index.chapters[0].title.as_deref(),
        Some("Turbulent channel flow — friction Reynolds sweep")
    );
    assert_eq!(
        index.chapters[1].title.as_deref(),
        Some("Solver convergence study")
    );

    match &index.chapters[2].status {
        ChapterStatus::Invalid { violations } => {
            assert!(
                violations
                    .iter()
                    .any(|v| v.path == "README.txt" && v.kind == ViolationKind::UnexpectedEntry),
                "the stray README.txt must be reported: {violations:?}"
            );
            assert!(
                violations
                    .iter()
                    .any(|v| v.path == "plots" && v.kind == ViolationKind::MissingDir),
                "the missing plots/ folder must be reported: {violations:?}"
            );
        }
        ChapterStatus::Valid => panic!("chapter-03 is deliberately broken and must be rejected"),
    }
}

#[test]
fn demo_study_has_no_root_level_warnings() {
    let index = open_study(demo_study().to_str().expect("utf-8 path")).expect("demo study opens");
    assert!(index.warnings.is_empty(), "warnings: {:?}", index.warnings);
}
