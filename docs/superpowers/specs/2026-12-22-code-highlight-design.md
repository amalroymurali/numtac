# Code-highlight colour choice

## Intent

On the Paper editor background, inline code and fenced code blocks currently
use one hard-coded warm cream/amber highlighter wash. The scientist wants that
highlighting colour combination to be better and selectable in Preferences.

## Goals

- Make the default Paper highlight **more prominent** than today: stronger
  tint and edge on both inline code and fenced code blocks, so inline code
  stands out clearly in the narrow editor pane while remaining readable.
- Add an **Editor → Code highlight** preference with curated named combinations
  and a **Custom** option for two colour pickers (highlight top and bottom).
- Apply the chosen combination to both inline code and fenced code blocks on
  the Paper background, without changing code styling on the other editor
  palettes.
- Persist the choice locally like the other editor preferences and reset it
  with **Reset editor** / **Restore defaults**.

## Non-goals

- Changing syntax colours, selection colour, or code styling on dark/light/
  sepia/nord non-Paper palettes.
- Per-language or per-code-block colours.
- A visual theme editor beyond the highlight preset/custom controls.

## Approaches considered

1. **Presets + custom two-stop tint (picked).** A short list of contrast-safe
   combinations — Parchment (current default), Sage, Sky, Rose, Lavender,
   Graphite — plus Custom with top/bottom colour pickers. Presets stay legible
   and consistent; Custom gives full control without exposing five separate
   border/gloss variables.
2. **Presets only.** Simplest, but would not let the scientist tune a colour
   they like.
3. **Custom colour pickers only.** Most flexible, but forces every user to
   choose colours from scratch and loses one-click good combinations.

## Design

- `ui.svelte.ts` owns the highlight preset list and resolution:
  - `codeHighlight` (`parchment` default, `sage`, `sky`, `rose`, `lavender`,
    `graphite`, `custom`), persisted under `numtac.codeHighlight`.
  - `codeHighlightTop` / `codeHighlightBottom` hex values persisted under
    `numtac.codeHighlightTop` / `numtac.codeHighlightBottom`.
  - `resolveCodeHighlight(id, top, bottom)` returns the inline/block gradients,
    border, gloss and block shadow strings. Presets use a stronger two-stop
    formula than today (high-opacity top, visibly tinted bottom, darker border
    and stronger inner edge/gloss); Parchment is the default stronger warm
    highlighter, and the other named combinations use the same formula with
    their own hue. Custom derives the gradients from the two picked colours
    with the same stronger treatment and a neutral warm border/gloss.
  - `applyEditor()` uses the resolved strings on Paper for
    `--cm-inline-code-bg`, `--cm-codeblock-bg`, `--cm-code-gloss`,
    `--cm-codeblock-border`, `--cm-codeblock-shadow`. Non-Paper palettes keep
    the existing `source.codeBg` behaviour.
- `SettingsDialog.svelte` adds the **Code highlight** row under Editor with a
  select, a live swatch (same gradient as the code block), a short hint that it
  applies on the Paper background, and — only when Custom is selected — colour
  inputs for **Highlight top** and **Highlight bottom** plus a **Reset
  highlight** link. `resetEditor()` resets the preference to Parchment and
  clears custom colours.
- QA: a new `tools/qa-code-highlight.mjs` switches Paper, verifies the default
  Parchment highlight is applied and more prominent than the old wash (inline
  and block computed backgrounds/edges), chooses Sage and sees both change,
  sets Custom colours, reloads to prove persistence, and resets to Parchment.

## Verification

- `npm run check`
- `node tools/qa-code-highlight.mjs` and existing `qa-preferences.mjs`.
- Rebuild and reinstall `NumTac v2`.
