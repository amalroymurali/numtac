# NumTacStudio

A local desktop application (macOS and Linux/Ubuntu) for managing long-running,
Quarto-based computational scientific studies.

Built to the *Complete Builder Agent Instruction Set* (`../NumTacStudio/Welcome.md`).
That document is authoritative; this README only records the state of the build.

> **Why `numtac-app/` and not `numtacstudio/`?** The folder next to this one is
> the Obsidian vault `NumTacStudio`. macOS APFS is case-insensitive by default,
> so a sibling named `numtacstudio` resolves to the *same* directory as the
> vault. `numtac-app` avoids the collision.

## Status

| Phase | Scope | State |
| ----- | ----- | ----- |
| 0 | Tauri v2 + Svelte 5 skeleton, three-pane shell, study root picker, strict chapter discovery | **complete** |
| 1 | Read-only studio: CodeMirror 6, live preview, preview server | **complete** |
| 2 | Lossless editing, `fs_guard` writes, append-only decisions log | **complete** |
| 3 | Figure provenance validation | **complete** |
| 4 | Decisions table, HMAC signing, RUN gate, restricted runner, SSH stub | **complete** |
| 5 | Draft / publish / present stages | not started |
| 5a | Eight-panel studio: Instructions, Decisions, ScratchPad, Dashboard, Results, Draft, Publish, Present | **complete** |
| 6 | Hardening and packaging | not started |

Product plans that are not part of the phase table live in
[`docs/roadmap.md`](docs/roadmap.md): v2 plans the Agent-at-cursor live thinking
window and one shared, collapsible OpenCode web UI pane for all prose stages,
and v3 reserves true streaming insertion into the buffer.

## Stack (locked)

- Tauri v2 (Rust backend, system WebView)
- Svelte 5 + Vite (TypeScript, strict)
- CodeMirror 6 + KaTeX (in use)
- axum preview server inside the Tauri backend (in use)
- `notify` filesystem watching (phase 2)
- HMAC-SHA256 surprise/decision signatures inside `decisions.qmd` (phase 4)

## Requirements

- macOS 11 or newer, Xcode Command Line Tools (macOS build)
- Ubuntu 22.04/24.04, x86_64 or arm64 (Linux build via Docker/Colima; see
  [`scripts/linux/README.md`](scripts/linux/README.md))
- Rust stable (`~/.cargo/bin` on `PATH`)
- Node 22+ and npm

This machine needed a one-time setup:

```sh
brew install node rustup
rustup toolchain install stable --profile minimal
rustup default stable
# Homebrew's rustup does not create the ~/.cargo/bin shims, so:
ln -sf ~/.rustup/toolchains/stable-aarch64-apple-darwin/bin/{cargo,rustc,rustdoc,rustfmt} ~/.cargo/bin/
```

Add `export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"` to `~/.zshrc`
so the terminal finds `cargo`.

## Run

```sh
npm install
npm run tauri dev      # dev window with HMR
npm run tauri build    # macOS release bundle: src-tauri/target/release/bundle/macos/NumTacStudio.app
```

### Ubuntu / Linux bundles

Build `.deb` and `.AppImage` packages in an Ubuntu 22.04 container via Colima:

```sh
./scripts/linux/build-ubuntu.sh --arch arm64   # or amd64, or all
```

Artifacts land in `dist-linux/<arch>/` with `SHA256SUMS`. External tools
(Quarto, OpenCode, Python + Playwright/Chromium) are installed on the Ubuntu
machine and are not bundled. Full build and runtime notes are in
[`scripts/linux/README.md`](scripts/linux/README.md).

Open `samples/demo-study` to see chapter discovery: two legal chapters and one
deliberately broken chapter that the backend refuses to open.

`npm run dev` also serves `demo.html`, a dev-only harness that mounts the real
components against a payload captured from the backend, so the loaded states can
be inspected in a plain browser:

```sh
cd src-tauri && cargo run --example dump_index -- ../samples/demo-study > ../samples/demo-index.json
npm run dev   # http://localhost:1420/demo.html?chapter=chapter-03
```

## Tests

```sh
cd src-tauri && cargo test     # fs_guard schema rules + chapter_index discovery
npm run check                  # svelte-check, strict TypeScript
```

## Layout

```
numtacstudio/
├── src/                       # Svelte 5 frontend (thin reactive view)
│   ├── App.svelte
│   └── lib/
│       ├── api.ts             # typed bridge to the Rust commands
│       ├── study.svelte.ts    # runes-based study store
│       ├── docs.svelte.ts     # per-chapter/per-stage document cache
│       ├── editor/            # CodeMirror 6 Quarto decorations + theme
│       ├── markdown/          # markdown-it + KaTeX + callouts + sanitising
│       └── components/
├── src-tauri/                 # Rust backend — all filesystem access lives here
│   └── src/
│       ├── fs_guard.rs        # closed chapter schema + stage-file reads
│       ├── chapter_index.rs   # study discovery + validation
│       ├── preview_server.rs  # loopback axum server for plots/ and dashboard.html
│       ├── provenance.rs      # figure → plot → data validation
│       ├── decision_log.rs    # surprise/decision parser, signing, append-only writer
│       ├── signing.rs         # HMAC-SHA256 entries + machine-local key
│       ├── agent_runner.rs    # gated, allow-listed subprocess runs
│       ├── ssh_bridge.rs      # sbatch submission stub
│       ├── agent_bridge.rs    # opencode/claude runs with tool-call logging
│       ├── opencode_web.rs    # read-only OpenCode web UI proxy for the ScratchPad
│       └── commands.rs        # Tauri command surface
├── samples/demo-study/        # fixture study (2 valid chapters + 1 invalid)
├── docs/
└── tools/make_icon.py         # regenerates assets/icon-source.png
```

## Preferences, editor and layout

The **⚙ Preferences** button in the titlebar opens one dialog with every
setting:

- **Document → Text size** — document text size for both editors and both
  previews (10–22 px). The **A− / 14 / A+** stepper is a shortcut for the same
  value; click the number to reset it.
- **Document → Editor width / Preview width** — each text column, 30–80 rem or
  **Full width**. The source editor centres the column with its line numbers;
  the live editor centres the prose.
- **Editor → Source font** — System mono, SF Mono, Menlo or Courier for the
  source editor (the live editor stays in the prose font).
- **Editor → Line height** — 1.20–2.10 for both editor modes.
- **Editor → Palette** — Studio (follows the app's light/dark theme), Light,
  Dark, Sepia or Nord. The palette drives the editor background, text, muted
  text, accents, selection, active line and code colours.
- **Editor → Cursor** — Line, Block or Underline; **Cursor colour** and
  **Selection** can override the palette (with **Follow palette** to return);
  **Blink the cursor** toggles the animation.
- **Editor → Line numbers / active line / wrap long lines** — the three
  structural toggles; word wrap reconfigures CodeMirror live.
- **Layout → Chapter list / Editor-preview / Outline** — the dividers can also
  be dragged directly. Double-click a divider to reset it, or focus it and use
  ← / →. **Show the chapter list** and **Show the heading outline** mirror the
  pane toggles.

Every preference is stored in the webview's `localStorage` and survives a
restart. **Reset document**, **Reset editor** and **Reset layout** restore one
section; **Restore defaults** resets all three.

## Invariants already enforced

1. **Closed chapter schema** — `fs_guard::validate_chapter_schema` accepts
   exactly eight files (`instruct.qmd`, `decisions.qmd`, `scratchpad.qmd`,
   `results.qmd`, `draft.qmd`, `publish.qmd`, `present.qmd`, `dashboard.html`)
   and exactly three folders; every deviation is reported, and the chapter is
   marked invalid instead of being opened.
2. **Byte-identical save** — the editor buffer is the file content; the backend
   writes those exact bytes, reads the file back and compares, and refuses a
   save whose fingerprint no longer matches the file on disk.
3. **Append-only decisions log** — `decisions.qmd` cannot be saved through the
   normal path; the only writer opens it in append mode and proves the previous
   bytes are still a prefix. Surprises and decisions are both signed, and the
   signature covers the block kind.
4. **No hidden state** — all state is in the `.qmd` files; the preview is a pure
   function of the buffer.
5. **Preview-server confinement** — `/plots/<chapter>/<file>` only serves files
   that canonicalise inside `<chapter>/plots`, and `/dashboard/<chapter>` only
   serves `<chapter>/dashboard.html`; traversal, absolute paths and escaping
   symlinks are refused.
6. **Figure provenance** — every figure in `results.qmd` is validated on save and
   on demand: the plot must resolve inside `plots/` and the caption must name an
   existing dump in `data/`.
7. **Signed entries gate execution** — a status transition is a new signed
   block (never a rewrite), and RUN re-verifies the HMAC before spawning
   anything. Only a signed, verified *decision* can run; surprises cannot. Only
   allow-listed executables run, in the chapter directory, with the result
   appended to the log.
8. **Prose is edited in place** — Instructions, ScratchPad Notes and Results
   share one live Markdown editor: headings, emphasis and lists are styled where
   they are written, and the raw syntax appears on the caret's line. Maths is
   always rendered; clicking an equation opens a live KaTeX editor with an
   inline/display toggle. **Plot…** inserts a `plots/` figure, rendered as an
   iframe in place. The buffer is still the file; **✦ Agent at cursor** drafts a
   snippet into the buffer without touching disk until ⌘S. It is not offered in
   the ScratchPad.
9. **Two agent modes, two gates** — the ScratchPad **Chat** is read-only: it
   signs a read-only decision, runs OpenCode's `plan` agent (never `--auto`),
   and verifies the chapter tree is unchanged before logging the turn. The
   **build** agent is only reachable from the Decisions panel; it may add an
   executed-code snippet to `scratchpad.qmd` under a `#### Progress` heading,
   the only stage file it may write. The panel
   proposes entries unsigned; an unsigned proposal can be deleted, but signing
   it makes the row permanent. The row's **Sign / Reject / Postpone** buttons
   append signed transitions, and **EXECUTE n** runs every signed, verified
   build decision with the build agent. Each run appends a `### Agent …`
   post-execute entry (tool calls and final update) under the row's **Exec**
   button, and the log is snapshotted before the run so an agent rewrite is
   refused. **✦ Ask agent** in the composer can draft a one-line surprise or
   decision, but only the scientist's **Add proposal** and **Sign** append it.
10. **Dashboard is a chapter page** — the Dashboard panel renders
   `<chapter>/dashboard.html` through `/dashboard/<chapter>`; the build agent
   can build it from the Decisions panel. It is a page, not a second editor.

Every invariant of the instruction set is now implemented except OS-level write
confinement for the runner (`sandbox: none` is recorded in each run block) and
the `draft`/`publish`/`present` surfaces (phase 5).
