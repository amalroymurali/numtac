# Editor Paper Background and Table Alignment Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give the source editor an optional CERFACS notebook paper background and align Markdown pipe tables in the editor and on save.

**Architecture:** A pure TypeScript formatter (`formatTables`) handles Markdown table padding and is called from the save path and a toolbar button. The paper background reuses the existing editor preference/CSS-variable mechanism, with the CERFACS 80 px grain PNG bundled in `public/`.

**Tech Stack:** Svelte 5, TypeScript, CodeMirror 6, Vite, Node test runner.

**Spec:**
- `docs/superpowers/specs/2026-12-21-editor-paper-background-design.md`
- `docs/superpowers/specs/2026-12-21-markdown-table-alignment-design.md`

## Global Constraints

- v2 is always a superset of v1; build both from the same HEAD.
- Never stage `samples/demo-study/*/decisions.qmd`, `samples/demo-study/*/instruct.qmd`, `docs/schema.md` or `src-tauri/src/fs_guard.rs` unless explicitly asked; they carry user work.
- Preferences persist in `localStorage`; `Reset editor` and `Restore defaults` return them to defaults.
- Paper background must only affect the text editor, not the preview pane or app chrome.
- Table alignment must leave frontmatter, fenced code blocks and all non-table text byte-for-byte unchanged.
- Use the exact CERFACS paper tint `#f9f4e2` and the exact `--cq-grain` 80 px PNG from `~/Workspace/COLIBRI/Presentations/src/templates/quarto-cerfacs-notebook/_common/notebook.css`.

## Review Focus

- A table row whose cell contains an escaped pipe `\|` or an inline code pipe `` `a|b` `` must not be split into extra columns.
- Indented tables (inside a list/quote or with leading spaces) must keep their indentation instead of drifting left.
- A table with no outer pipes (`a | b` / `--- | ---`) should format without inventing broken syntax.
- Selecting Paper while the Dark palette is active must still show the paper surface and keep working; Reset editor returns both palette and background to defaults.
- Saving a document with no tables, or with already aligned tables, must not change its bytes or mark it dirty.

---

### Task 1: Pure Markdown table formatter and tests

**Files:**
- Create: `src/lib/editor/tableFormat.ts`
- Create: `tools/tableFormat.test.mjs`
- Test: `node --test tools/tableFormat.test.mjs`

**Interfaces:**
- Consumes: none.
- Produces: `export function formatTables(markdown: string): string`.

- [ ] **Step 1: Write failing tests in `tools/tableFormat.test.mjs`**

Use Node's `node:test` and `node:assert/strict`, importing `../src/lib/editor/tableFormat.ts` (Node 26 strips TypeScript types). Cover:
1. A simple table is padded so every pipe lines up; output is idempotent.
2. Separator alignment colons are preserved (`| :--- | ---: | :---: |`) and dashes fill the column width with at least three dashes.
3. Escaped pipes and inline code pipes stay in their cell.
4. Fenced code blocks and YAML frontmatter containing pipe-like lines are unchanged.
5. A document with no table is returned unchanged.
6. A table inside a blockquote/indented block keeps its leading indentation.
7. A borderless pipe table (`a | b` / `--- | ---`) is aligned without adding an outer pipe unless it already had one.

- [ ] **Step 2: Run tests and verify failure**

Run: `node --test tools/tableFormat.test.mjs`
Expected: FAIL because `tableFormat.ts` does not exist.

- [ ] **Step 3: Implement `formatTables(markdown: string): string` in `src/lib/editor/tableFormat.ts`**

Parse line by line; skip YAML frontmatter at the top and ` ``` `/`~~~` fences. Detect a table when a line containing `|` is followed by a separator line matching `/^\s*\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)*\|?\s*$/`. Include following non-blank lines containing `|`. Split each row on unescaped `|` outside backtick code spans; trim cells. Pad each column to its max code-point length; format separator as `:---`, `---:` or `:---:` padded with dashes to the column width. Rebuild rows with ` | ` separators, preserving outer pipes only when the table used them and preserving leading indentation.

- [ ] **Step 4: Run tests and verify pass**

Run: `node --test tools/tableFormat.test.mjs`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/lib/editor/tableFormat.ts tools/tableFormat.test.mjs
git commit -m "feat: format markdown tables into aligned columns"
```

### Task 2: Align tables on save and from the format bar

**Files:**
- Modify: `src/lib/docs.svelte.ts` (`save`)
- Modify: `src/lib/components/ProseStage.svelte` (imports, format bar, save button area)
- Modify: `src/lib/components/ShortcutsDialog.svelte` (Editor group)
- Modify: `docs/panels.md` (editor/format bar and shortcuts)
- Modify: `tools/qa-typing.mjs` (toolbar QA) or add `tools/qa-table-align.mjs`
- Test: `node --test tools/tableFormat.test.mjs`, `npm run check`

**Interfaces:**
- Consumes: `formatTables(markdown: string): string` from Task 1.
- Produces: no new exported signatures; `DocsStore.save` keeps its existing signature.

- [ ] **Step 1: Update `DocsStore.save` in `src/lib/docs.svelte.ts`**

Before `saveStageFile`, compute `const formatted = this.entries[key].stage === 'decisions' ? entry.buffer : formatTables(entry.buffer)`. Send `formatted` to `saveStageFile`. On success, set `buffer: outcome.file.text`, and bump `revision` by 1 only when `formatted !== entry.buffer`; keep `dirty: false`. On failure leave the existing error path and buffer unchanged. Do not change the fingerprint logic.

- [ ] **Step 2: Add the Format tables button in `src/lib/components/ProseStage.svelte`**

Import `formatTables`. Add `formatAllTables()` that reads `handle.text()`, computes `next = formatTables(doc)`, and if changed replaces the whole document through `handle.replaceRange(0, doc.length, next)` and restores the cursor clamped to `next.length`, then sets `notice = 'Tables aligned — ⌘S to save.'`; if unchanged set `notice = 'Tables are already aligned.'`. Add a format-bar button next to the existing Insert-table button with `title="Align Markdown tables"`, `aria-label="Align Markdown tables"`, glyph `▤`, disabled when `!canFormat`.

- [ ] **Step 3: Add shortcut/help text and QA**

Add `{ keys: ['⌥', '⇧', 'F'], what: 'Align Markdown tables' }` to the Editor group in `ShortcutsDialog.svelte`; implement `Alt-Shift-f` in `QmdEditor.svelte` keymap or the ProseStage key handler so it calls `formatAllTables()` and returns true. Document the save and button behavior in `docs/panels.md`. Extend `tools/qa-typing.mjs` (or add `tools/qa-table-align.mjs`) to open the demo Draft stage, insert a raw pipe table, click the Format tables button, and assert the editor lines have aligned `|` columns and the buffer becomes dirty.

- [ ] **Step 4: Verify**

Run: `node --test tools/tableFormat.test.mjs`
Run: `npm run check`
Run the QA against the dev server/Chrome; expected: no assertion failures and the table columns align.

- [ ] **Step 5: Commit**

```bash
git add src/lib/docs.svelte.ts src/lib/components/ProseStage.svelte src/lib/components/QmdEditor.svelte src/lib/components/ShortcutsDialog.svelte docs/panels.md tools/qa-typing.mjs tools/qa-table-align.mjs
git commit -m "feat: align markdown tables on save and from the format bar"
```

### Task 3: Paper background preference and asset

**Files:**
- Create: `public/paper-grain.png` (decoded from `--cq-grain` in the CERFACS notebook CSS)
- Modify: `src/lib/ui.svelte.ts`
- Modify: `src/app.css`
- Modify: `src/lib/editor/quarto.ts` (`studioTheme`)
- Modify: `src/lib/editor/livePreview.ts` (`livePreviewTheme`)
- Modify: `src/lib/components/QmdEditor.svelte` (`.editor-host` CSS)
- Modify: `src/lib/components/SettingsDialog.svelte`
- Modify: `docs/panels.md`
- Modify: `tools/qa-preferences.mjs`
- Test: `npm run check`, `node tools/qa-preferences.mjs`

**Interfaces:**
- Consumes: `EDITOR_PALETTES` and `readChoice`/`writeString` in `src/lib/ui.svelte.ts`.
- Produces: `EditorBackgroundId = 'palette' | 'paper'`, `BACKGROUND_DEFAULT = 'palette'`, `EDITOR_BACKGROUNDS`, `ui.editorBackground`, `ui.setEditorBackground(value: EditorBackgroundId)`.

- [ ] **Step 1: Extract the grain asset**

Run a one-off Python step to read `--cq-grain` from `~/Workspace/COLIBRI/Presentations/src/templates/quarto-cerfacs-notebook/_common/notebook.css`, base64-decode the PNG, and write `public/paper-grain.png`. Verify the file is a PNG (`file public/paper-grain.png`) and 80×80.

- [ ] **Step 2: Add the preference to `src/lib/ui.svelte.ts`**

Add `EDITOR_BACKGROUND_KEY = 'numtac.editorBackground'`, `export type EditorBackgroundId = 'palette' | 'paper'`, `export const BACKGROUND_DEFAULT: EditorBackgroundId = 'palette'`, `export const EDITOR_BACKGROUNDS: { id: EditorBackgroundId; label: string }[] = [{ id: 'palette', label: 'Palette' }, { id: 'paper', label: 'Paper (CERFACS)' }]`. Add `editorBackground = $state<EditorBackgroundId>(BACKGROUND_DEFAULT)`, read it in the constructor with `readChoice`, add `setEditorBackground(value)` that writes the key and calls `applyEditor()`, and reset it in `resetEditor()`. In `applyEditor()`, set `--cm-bg` to `'#f9f4e2'` when `editorBackground === 'paper'` else `palette.bg`, and set `--cm-bg-image` to `'url("/paper-grain.png")'` when paper else `'none'`.

- [ ] **Step 3: Apply the CSS surface**

Add `--cm-bg-image: none;` to `:root` in `src/app.css`. In `studioTheme` and `livePreviewTheme` add `backgroundImage: 'var(--cm-bg-image)'` and `backgroundRepeat: 'repeat'` beside the existing `backgroundColor: 'var(--cm-bg)'`. In `QmdEditor.svelte` `.editor-host` add `background-color: var(--cm-bg); background-image: var(--cm-bg-image); background-repeat: repeat;`.

- [ ] **Step 4: Add the Preferences control**

In `SettingsDialog.svelte` import `EDITOR_BACKGROUNDS`, `type EditorBackgroundId`. Add a row under **Editor** (beside Palette) labelled `Background` with a select `aria-label="Editor background"` bound to `ui.editorBackground`, calling `ui.setEditorBackground(text(event) as EditorBackgroundId)`. Show a swatch whose style uses `#f9f4e2` plus `url('/paper-grain.png')` when paper is selected, otherwise the palette swatch.

- [ ] **Step 5: Document and QA**

Document Preferences → Editor → Background in `docs/panels.md`. Extend `tools/qa-preferences.mjs` to select Paper (or a separate QA), assert `--cm-bg === '#f9f4e2'` and `--cm-bg-image` contains `paper-grain.png`, reload and assert persistence, then click Reset editor and assert `--cm-bg-image === 'none'`.

- [ ] **Step 6: Verify and commit**

Run: `npm run check`
Run: `node tools/qa-preferences.mjs`
Run: `PATH=$HOME/.cargo/bin:$PATH cargo test --lib --offline` if Rust files changed (they should not).
Commit:

```bash
git add public/paper-grain.png src/lib/ui.svelte.ts src/app.css src/lib/editor/quarto.ts src/lib/editor/livePreview.ts src/lib/components/QmdEditor.svelte src/lib/components/SettingsDialog.svelte docs/panels.md tools/qa-preferences.mjs
git commit -m "feat: add CERFACS paper background preference to the editor"
```

### Task 4: Final verification, build and v2 install

**Files:**
- No source files; verify only.
- Test: full check, QA, build, install.

- [ ] **Step 1: Run all checks**

Run: `node --test tools/tableFormat.test.mjs`
Run: `npm run check`
Run: `PATH=$HOME/.cargo/bin:$PATH cargo test --lib --offline`
Expected: all pass.

- [ ] **Step 2: Run QAs against dev server and headless Chrome**

Start/ensure dev server on 1420 and Chrome on 9222; run `node tools/qa-preferences.mjs` and the table-alignment QA. Expected: no assertion failures.

- [ ] **Step 3: Build and install v2**

Run: `cd numtac-app && PATH=$HOME/.cargo/bin:$PATH npm run tauri build`
Quit `NumTac v2`, copy the built bundle to `~/Applications/NumTac v2.app`, set `CFBundleName`/`CFBundleDisplayName` to `NumTac v2`, `CFBundleIdentifier` to `studio.numtac.desktop.v2`, clear quarantine, ad-hoc sign, and open it. Confirm both changes in the running app.

- [ ] **Step 4: Commit plan/spec updates if any and report**

Commit only the source/QA/docs changes; leave `samples/demo-study` edits unstaged. Report the exact commit, tests and QA output.
