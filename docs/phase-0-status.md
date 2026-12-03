# Phase 0 — status report

Date: 2026-12-03 · Build: 0.1.0 · Schema revision: 1

## Implemented

| Item | Where |
| ---- | ----- |
| Tauri v2 + Svelte 5 + Vite project, TypeScript strict | `package.json`, `vite.config.ts`, `src-tauri/` |
| Three-pane shell: chapter list (left), six stage tabs (top), stage workspace (centre) | `src/App.svelte`, `src/lib/components/` |
| Native macOS folder picker (`⌘O` or *Open Study…*) | `tauri-plugin-dialog`, `src/lib/api.ts` |
| Closed-schema validation, all violations reported | `src-tauri/src/fs_guard.rs` |
| Study discovery: chapters sorted by ordinal, invalid ones kept visible | `src-tauri/src/chapter_index.rs` |
| Typed command surface | `src-tauri/src/commands.rs`, `docs/commands.md` |
| Sample study: 2 valid chapters + 1 deliberately invalid | `samples/demo-study/` |
| App icon set generated from `assets/icon-source.png` | `tools/make_icon.py` |
| Dev-only UI harness (real components, captured backend payload) | `demo.html`, `src/demo.ts`, `src-tauri/examples/dump_index.rs` |

## Invariants

1. **Closed chapter schema — enforced.** `fs_guard::validate_chapter_schema`
   accepts exactly the six `.qmd` files and three folders; anything else is a
   violation. Symlinks are not followed. An invalid chapter is listed but
   cannot be opened.
2. **Append-only workbench — not yet enforced.** Phase 2. Nothing writes
   `workbench.qmd` today.
3. **Figure provenance — not yet enforced.** Phase 3.
4. **No hidden state — honoured.** Phase 0 only reads the study tree; it
   creates no files anywhere.
5. **Byte-identical round-trip — not applicable yet.** No editor in phase 0.

## Deviations

None from the instruction set. Three deliberate, documented choices:

- `csp: null` in `tauri.conf.json` (dev convenience); tighten in phase 6.
- `bundle.targets = ["app"]` — no DMG yet, to keep the build non-interactive.
- Bundle identifier `studio.numtac.desktop`.

## Verification

```sh
cd numtac-app/src-tauri && cargo test        # 13 tests, all passing
cd numtac-app && npm run check               # svelte-check: 0 errors, 0 warnings
cd numtac-app && npm run tauri build         # release .app bundle
open numtac-app/src-tauri/target/release/bundle/macos/NumTacStudio.app
```

Observed on this machine (2026-12-03):

- `cargo test` → 11 unit + 2 integration tests pass.
- `npm run check` → 0 errors, 0 warnings.
- `npm run tauri build` → `NumTacStudio.app`, 11.09 MiB, exit 0.
- The bundle launches (`Contents/MacOS/numtacstudio` stays resident) and the
  webview renders the three-pane shell.
- The loaded states were rendered from the real backend payload
  (`cargo run --example dump_index`) and inspected:
  two green chapters, one red chapter, and the violations panel listing
  `plots` (missing folder) and `README.txt` (unexpected entry).

Known cosmetic warning: the release link step reports
`stripping debug info with rust-objcopy failed` because the `minimal` Rust
toolchain profile has no `llvm-tools` component. The bundle is unaffected;
`rustup component add llvm-tools` silences it.

Manual check:

1. *Open Study…* → `numtac-app/samples/demo-study`.
2. Left pane lists `01 Turbulent channel flow…`, `02 Solver convergence study`,
   `03` (red dot, invalid).
3. Selecting `chapter-03` shows *Schema violation — chapter blocked* with
   `README.txt` (unexpected entry) and `plots` (missing folder).
4. The status bar shows `2 valid · 1 invalid`.
