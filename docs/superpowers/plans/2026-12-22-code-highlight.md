# Code-Highlight Colour Choice Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the Paper editor's inline-code and code-block highlight more prominent and choosable in Preferences as presets plus Custom colours.

**Architecture:** `ui.svelte.ts` owns resolved highlight CSS strings, localStorage preferences and `applyEditor()`. `SettingsDialog.svelte` adds the editor controls. A CDP QA script pins the visual/persistence behaviour in the demo harness.

**Tech Stack:** Svelte 5 runes, TypeScript, localStorage, CSS custom properties, CDP QA.

**Spec:** `docs/superpowers/specs/2026-12-22-code-highlight-design.md`

## Global Constraints

- Paper-only: other editor palettes keep the existing `source.codeBg` flat code style.
- Default highlight is more prominent than the old cream/amber wash for both inline code and fenced code blocks, while dark paper ink stays readable.
- Presets: Parchment (default), Sage, Sky, Rose, Lavender, Graphite; plus Custom with top/bottom colour pickers.
- Persist in localStorage and reset with Reset editor / Restore defaults.

## Review Focus

- Choosing a preset updates both `.cm-lp-code` (inline) and `.cm-lp-codeblock` immediately, without reopening Preferences.
- Switching away from Paper must restore the palette's flat `codeBg` and no gloss, not leak the Paper highlight.
- Invalid/missing saved values fall back to Parchment defaults instead of producing invalid CSS.
- Custom colours survive reload and Reset editor returns to Parchment.
- Preference controls stay accessible: select/input labels and keyboard focus work; no hard-coded colours outside `ui.svelte.ts` presets.

---

### Task 1: Highlight resolver, Preferences controls, QA

**Files:**
- Modify: `src/lib/ui.svelte.ts`
- Modify: `src/lib/components/SettingsDialog.svelte`
- Create: `tools/qa-code-highlight.mjs`
- Test: `tools/qa-code-highlight.mjs`

**Interfaces:**
- Produces in `ui.svelte.ts`:
  - `export type CodeHighlightId = 'parchment' | 'sage' | 'sky' | 'rose' | 'lavender' | 'graphite' | 'custom'`
  - `export const CODE_HIGHLIGHT_DEFAULT_TOP = '#fff6c9'`
  - `export const CODE_HIGHLIGHT_DEFAULT_BOTTOM = '#f5dd8f'`
  - `export const CODE_HIGHLIGHT_OPTIONS: { id: CodeHighlightId; label: string }[]`
  - `export interface ResolvedCodeHighlight { inline: string; block: string; gloss: string; border: string; blockShadow: string }`
  - `export function resolveCodeHighlight(id: CodeHighlightId, top: string, bottom: string): ResolvedCodeHighlight`
  - store fields/methods: `codeHighlight`, `codeHighlightTop`, `codeHighlightBottom`, `setCodeHighlight(value)`, `setCodeHighlightTop(value)`, `setCodeHighlightBottom(value)`, `resetCodeHighlight()`.
- Preset values: Parchment top `#fff6c9` bottom `#f5dd8f` border `rgba(132,92,24,0.38)` shadow `rgba(82,62,32,0.14)`; Sage `#f1f8e2` / `#cfe3b6` / `rgba(74,108,54,0.38)` / `rgba(50,70,35,0.14)`; Sky `#eef7ff` / `#bfdcf2` / `rgba(46,98,142,0.38)` / `rgba(35,60,85,0.14)`; Rose `#fff0f3` / `#f3c3cd` / `rgba(146,66,84,0.38)` / `rgba(90,40,50,0.13)`; Lavender `#f5f1ff` / `#d8c9f2` / `rgba(92,72,146,0.38)` / `rgba(60,45,90,0.13)`; Graphite `#f3f5f7` / `#cbd2da` / `rgba(70,82,96,0.38)` / `rgba(45,55,65,0.14)`; Custom uses picked top/bottom with border `rgba(108,88,56,0.38)` and shadow `rgba(70,55,35,0.14)`.
- Resolver formula: inline `linear-gradient(180deg, rgba(top,0.97) 0%, rgba(bottom,0.82) 100%)`; block `linear-gradient(180deg, rgba(top,0.99) 0%, rgba(bottom,0.86) 100%)`; gloss `inset 0 1px 0 rgba(255,255,255,0.82), inset 0 0 0 1px <border>, 0 1px 2px <shadow>`; block shadow `inset 0 1px 0 rgba(255,255,255,0.80), 0 2px 6px <shadow>`.
- Storage keys: `numtac.codeHighlight`, `numtac.codeHighlightTop`, `numtac.codeHighlightBottom`.

- [ ] **Step 1: Write the failing QA test**

Create `tools/qa-code-highlight.mjs` (CDP boilerplate like `tools/qa-preferences.mjs`) that:
1. Sets Paper background via Preferences (Background select `paper`) and saves a Results doc with `` `inline_code` `` and a fenced ```` ```python\nx = 1\n``` ````.
2. Waits for `.cm-lp-code` and `.cm-lp-codeblock`; asserts default `--cm-codeblock-bg` contains `rgba(255, 246, 201` or `rgba(255,246,201` / stronger Parchment and `.cm-lp-code` computed `backgroundImage` contains a gradient; screenshot at output path.
3. Opens Preferences, selects `Sage` in the `Code highlight` select; asserts root `--cm-codeblock-bg` and `--cm-inline-code-bg` contain the sage rgb (`241, 248, 226` / `207, 227, 182` or compact) and inline code computed background changed.
4. Selects `Custom`, sets Highlight top `#e8f0ff` and bottom `#b8ccff` via input events; asserts vars contain those rgb values.
5. Reloads page; asserts Custom + colours persisted and var still uses them.
6. Opens Preferences, clicks `Reset highlight`; asserts select returns `Parchment` and vars return to default Parchment gradient.
7. Switches Background to Studio (non-paper) and asserts `--cm-codeblock-bg` equals the palette `codeBg` (not the Paper gradient) and `--cm-code-gloss` is `none`.
8. Captures light/dark screenshots.

Run: `node tools/qa-code-highlight.mjs /tmp/qa-code-highlight.png`
Expected: FAIL because the `Code highlight` row/select does not exist.

- [ ] **Step 2: Implement resolver and store in `ui.svelte.ts`**

Add storage keys, `CodeHighlightId`, `CODE_HIGHLIGHT_OPTIONS`, defaults, preset table, `hexRgb`, `rgba`, `resolveCodeHighlight` (unknown id → parchment; invalid hex top/bottom → defaults; uppercase normalised). Add store state fields initialised from `readChoice`/`readColor`, initialise them in constructor, add setters that validate + persist + `applyEditor()`, `resetCodeHighlight()` (Parchment + default top/bottom, persist, apply), call `resetCodeHighlight()` from `resetEditor()`. In `applyEditor()` compute `const highlight = resolveCodeHighlight(this.codeHighlight, this.codeHighlightTop, this.codeHighlightBottom)` and on `paper` use `highlight.inline`, `highlight.block`, `highlight.gloss`, `highlight.border`, `highlight.blockShadow` for the five existing CSS variables; on non-paper keep existing `source.codeBg` / `none` / `source.border`.

Run: `npm run check` → 0 errors, 0 warnings.

- [ ] **Step 3: Implement Preferences controls in `SettingsDialog.svelte`**

Import `CODE_HIGHLIGHT_OPTIONS`, `resolveCodeHighlight`, `type CodeHighlightId`. Derive `let highlight = $derived(resolveCodeHighlight(ui.codeHighlight, ui.codeHighlightTop, ui.codeHighlightBottom))`. Add under Editor after Background:
- Row `Code highlight` with `<select aria-label="Code highlight">`, options, and swatch `<span class="swatch" style="background: {highlight.block}">`.
- When `ui.codeHighlight === 'custom'`: rows `Highlight top` and `Highlight bottom` with `<input type="color">` wired to `ui.setCodeHighlightTop` / `ui.setCodeHighlightBottom` and hex value text.
- Hint: `Applied to inline code and fenced code blocks on the Paper background.` with `Reset highlight` link button calling `ui.resetCodeHighlight()`.

Run: `node tools/qa-code-highlight.mjs /tmp/qa-code-highlight.png` → PASS. Run `node tools/qa-preferences.mjs /tmp/qa-preferences.png` → PASS.

- [ ] **Step 4: Commit**

```bash
git add src/lib/ui.svelte.ts src/lib/components/SettingsDialog.svelte tools/qa-code-highlight.mjs docs/superpowers/specs/2026-12-22-code-highlight-design.md docs/superpowers/plans/2026-12-22-code-highlight.md
git commit -m "feat: make Paper code highlighting stronger and choosable"
```

### Task 2: Verify and install

- [ ] **Step 1: Run full checks**

Run: `npm run check` → 0 errors/0 warnings; run relevant QA (`qa-code-highlight`, `qa-preferences`, `qa-table-br`, `qa-editor-scrollbar`).
Expected: all pass.

- [ ] **Step 2: Build and reinstall `NumTac v2`**

Run: `PATH=$HOME/.cargo/bin:$PATH npm run tauri build`; install `NumTacStudio.app` to `~/Applications/NumTac v2.app` with name/display `NumTac v2`, id `studio.numtac.desktop.v2`, clear quarantine, ad-hoc sign, relaunch. Verify process and bundle id. v1 bundle is rebuilt in place at `src-tauri/target/release/bundle/macos/NumTacStudio.app`.
