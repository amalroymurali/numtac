# Agent rules for NumTacStudio

## v1 / v2 parity

**v2 is the superset.** Every feature and fix that lands in v1 must be in v2,
unless a removal is explicitly requested.

- Both apps are built from `main`. Never keep a separate feature set for either,
  and never build v2 from an older commit than v1.
- v1 runs from `src-tauri/target/release/bundle/macos/NumTacStudio.app`, which
  `tauri build` rewrites in place.
- v2 is installed from that same bundle to `~/Applications/NumTac v2.app`, with
  `CFBundleName` / `CFBundleDisplayName` set to `NumTac v2` and
  `CFBundleIdentifier` set to `studio.numtac.desktop.v2`, then ad-hoc re-signed
  (`codesign --force --deep --sign -`).
- A preserved copy of the pre-change v1 is at
  `~/Applications/NumTacStudio (v1).app`.
- After a build, install v2 from the same HEAD and check both.

## Build and verification

- Build (macOS): `PATH=$HOME/.cargo/bin:$PATH npm run tauri build`
- Build (Ubuntu `.deb` + `AppImage`): `./scripts/linux/build-ubuntu.sh --arch arm64|amd64|all`
  (Colima/Docker; outputs in `dist-linux/<arch>/`; see `scripts/linux/README.md`)
- Tests: `PATH=$HOME/.cargo/bin:$PATH cargo test --lib --offline`
- Type check: `npm run check`
- QA: `node tools/qa-*.mjs` against the dev server on 1420 and headless Chrome
  on 9222.
- The `rust-objcopy` / `libLLVM.dylib` warnings during bundling are non-fatal.
- Never stage `samples/demo-study/*/decisions.qmd` or `instruct.qmd`,
  `docs/schema.md`, or `src-tauri/src/fs_guard.rs` — they carry the user's own
  work.
