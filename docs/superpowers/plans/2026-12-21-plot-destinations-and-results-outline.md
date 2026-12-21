# Plot Destinations and Results Outline Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Publication-first plot destination profiles with a publication fallback for every destination attempt, plus Results outline figure entries and removal of the Results Provenance panel.

**Architecture:** A stdlib-only Python destination module in the Bokeh templates defines publication/slide/screen specs, artifact naming, fallback chains and a destination-rendering wrapper. NumTac mirrors the naming and fallback rules in a Rust resolver command; live editors request the screen artifact and retain the publication iframe on any failure. Results drops its Provenance split and the outline tree gains figure entries at document order.

**Tech Stack:** Python 3 stdlib (templates), Rust/Tauri, TypeScript/Svelte 5, Node test runner, CDP QA scripts.

**Spec:** `docs/superpowers/specs/2026-12-21-plot-destinations-and-results-outline-design.md`

## Global Constraints

- Publication artifact (`plots/foo.html`) is mandatory and is the terminal fallback for every destination.
- Destination variants: `foo.screen.html`, `foo.slide.html`, `foo.pdf`; stale/empty/missing variants are skipped.
- Publication geometry: A4 width 210 mm, 16 mm margins, text width 178 mm, plot width `0.8 × 178 = 142.4 mm` (538 px), aspect `0.618`, print profile typography.
- Templates live at `~/Workspace/COLIBRI/Presentations/src/templates/quarto-cerfacs/bokeh_templates` (not a git repo here; do not commit there).
- Keep existing NumTac sample files byte-identical except deliberate test fixtures; never stage unrelated user edits.
- Results must not render `ProvenancePanel`; figure outline entries must not include headings inside fenced code blocks.

## Review Focus

- A screen variant older than the publication file must not be used.
- A missing publication file must error even if a screen/slide variant exists.
- A failed async artifact swap must leave the publication iframe displayed rather than blank.
- Figure captions with brackets/maths and raw `<iframe src="plots/...">` figures must both appear in the outline at the right section.
- Clicking a figure outline row must select its source offset without modifying the document.

---

### Task 1: Template destination module and gate

**Files:**
- Create: `~/Workspace/COLIBRI/Presentations/src/templates/quarto-cerfacs/bokeh_templates/_destinations.py`
- Create: `~/Workspace/COLIBRI/Presentations/src/templates/quarto-cerfacs/bokeh_templates/check_destinations.py`
- Modify: `bokehcontourplot_res1280x720.py` and `_res2560x1440.py` (add `ContourPanel.publication` classmethod using publication spec)

**Interfaces:**
- Produces: `publication_spec(kind, panels=1)`, `slide_spec(kind, canvas=(1280,720))`, `screen_spec(kind, viewport=None, canvas=(1280,720), panels=1)`, `destination_spec(destination, kind, ...)`, `fallback_chain(destination)`, `artifact_path(base, destination)`, `resolve_artifact(base, destination)`, `render_destinations(base, render, *, template, kind, ...)`.
- `render_destinations` calls `render(destination, spec, path)` for publication first; any derivative failure/missing/empty output is recorded as `fallback` in `foo.plot.json`, never raised.

- [x] Write `check_destinations.py` covering publication mm/px numbers, slide/screen profiles, every fallback chain ending publication, stale-variant rejection, missing-publication error, and failed derivative fallback in `render_destinations`.
- [x] Run `python3 check_destinations.py`; expect fail (missing module).
- [x] Implement `_destinations.py`, add `publication()` contour classmethod in both fork files symmetrically, and run gate to pass; run `~/src/madhavam39/bin/python check_profiles.py` to confirm profile gate still passes.

### Task 2: NumTac backend destination resolver

**Files:**
- Modify: `src-tauri/src/preview_server.rs`
- Modify: `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`
- Modify: `src/lib/api.ts`
- Modify: `src/demo.ts`
- Test: Rust unit tests in `preview_server.rs`

**Interfaces:**
- Produces Rust `resolve_plot_artifact(chapter: &Path, name: &str, destination: &str) -> AppResult<PlotArtifact>` with `PlotArtifact { name, requested, resolved_destination, fallback, width, height }`; Tauri command `resolve_plot_artifact`; TS `resolvePlotArtifact(chapterPath, name, destination)`.
- Chain: `screen -> screen, slide, publication`; `slide -> slide, publication`; `pdf -> pdf, publication`; `publication -> publication`.

- [x] Add failing Rust tests for screen→screen, screen→slide→publication, slide→publication, stale variant rejected, missing publication rejected, and PDF fallback.
- [x] Implement naming/resolution with canonical plot checks, non-empty files, mtime stale check, and dimension parsing.
- [x] Register command, add TS wrapper and demo mock; run `cargo test --lib --offline`.

### Task 3: Frontend artifact swap with publication fallback

**Files:**
- Modify: `src/lib/editor/livePreview.ts`
- Modify: `src/lib/components/ProseStage.svelte`
- Modify: `src/lib/components/QmdPreview.svelte`
- Modify: `src/lib/components/PreviewPane.svelte` (pass destination if needed)
- Create: `samples/demo-study/chapter-01/plots/velocity-profile.screen.html` (small QA fixture)
- Test: `tools/qa-plot-destinations.mjs`

**Interfaces:**
- Consumes `resolvePlotArtifact`.
- Figure iframes start from publication URL; async resolve requests `screen`; if resolved lexical path differs, swap `src`; on resolver rejection or iframe load failure keep/restore publication URL and clear overridden dimensions.

- [x] Write QA script asserting Results iframe uses `velocity-profile.screen.html` when present, falls back to publication when screen is absent/stale, and preserves fullscreen fit.
- [x] Implement swap + error fallback in `livePreview` and `QmdPreview`; set `screen` destination in ProseStage and preview pane.
- [x] Run `npm run check` and QA script.

### Task 4: Results outline figure entries and remove Provenance panel

**Files:**
- Modify: `src/lib/outline.ts` (add `FigureEntry`, `parseFigures`, `buildOutlineWithFigures`)
- Modify: `src/lib/components/OutlinePane.svelte` (render figure rows with plot/image glyph, click jump)
- Modify: `src/lib/components/ProseStage.svelte` (remove Results Provenance split/panel and split drag code)
- Modify: `src/lib/components/PreviewPane.svelte` (remove Provenance tab/import)
- Modify: `tools/qa-outline.mjs` and/or create `tools/qa-results-outline.mjs`

**Interfaces:**
- `parseFigures(text): FigureEntry[]` with `{ kind: 'plot'|'image', label, source, offset, line }`.
- Outline figure rows use `button.label.figure`, glyph `▣` plot / `▧` image, tooltip full label/source, click `onpick(offset)`.

- [x] Write unit tests in `tools/outline.test.mjs` for markdown plot/image figures, raw iframe plots, fenced-code skip, and tree placement under preceding heading.
- [x] Implement outline parsing/rendering and remove Results Provenance split.
- [x] QA: Results has no `.provenance`, editor is full width, outline shows figure rows in order and clicking selects the figure line; existing `qa-outline.mjs` still passes.

### Task 5: Docs, full verification, commit and install

- [x] Update `docs/panels.md` and `docs/commands.md` for destination fallback and Results outline.
- [x] Run `node --test tools/*.test.mjs`, `npm run check`, Rust full test suite, and all plot/outline/preferences/table QA sequentially.
- [x] Run template gates using `~/src/madhavam39/bin/python`.
- [x] Commit on `dev`, rebuild/install `NumTac v2`.
