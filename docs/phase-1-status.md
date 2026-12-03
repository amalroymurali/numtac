# Phase 1 — status report

Date: 2026-12-03 · Build: 0.1.0 · Schema revision: 1

Scope: read-only studio — CodeMirror 6, live preview, plot server, chapter and
stage switching without losing state.

## Implemented

| Item | Where |
| ---- | ----- |
| CodeMirror 6, read-only, Markdown + Quarto highlighting | `src/lib/components/QmdEditor.svelte`, `src/lib/editor/quarto.ts` |
| Quarto decorations: frontmatter, `{{< >}}`, `#|`, `:::`, `$…$` | `src/lib/editor/quarto.ts` |
| Live preview: KaTeX inline/display maths | `src/lib/markdown/math.ts` |
| Quarto callouts with titles and per-kind colours | `src/lib/markdown/callout.ts` |
| Pandoc figure attributes, `plots/*.html` → sandboxed `<iframe>` | `src/lib/markdown/render.ts` |
| HTML sanitisation before `{@html}` | DOMPurify, same file |
| Loopback plot server (axum), `/plots/{chapter}/{*path}` | `src-tauri/src/preview_server.rs` |
| Path-traversal and symlink escape protection | `preview_server::resolve_plot` |
| Stage-file reads (UTF-8 only, no lossy conversion) | `fs_guard::read_stage_file` |
| Per-document cache: text, editor state, scroll position | `src/lib/docs.svelte.ts`, `QmdEditor.svelte` |
| Plots pane: file list + live iframe | `src/lib/components/PlotsPanel.svelte` |

## Design notes

- **Preview is a pure derived view.** `renderQmd(text)` → HTML; nothing is
  written back, and no Pandoc or AST round-trip is involved.
- **Sanitisation is not optional.** Study files may come from collaborators and,
  in phase 4, from an agent. The preview strips `<script>`, event handlers and
  any tag outside the HTML/MathML profiles; `<iframe>` is re-allowed only with a
  `sandbox` that withholds same-origin access.
- **The plot server never leaves `plots/`.** Every request is canonicalised and
  checked against the chapter's `plots` folder; `..`, absolute paths, symlinks
  pointing outside and unknown chapters are refused (403/404).
- **Switching loses nothing.** Documents are cached per `chapter::stage`; the
  editor swaps `EditorState` instead of rebuilding the view, so selection, undo
  history and scroll position survive stage and chapter changes.
- **Frontmatter, chunk options and figure attributes** are handled the way
  Quarto handles them: hidden from the rendered output, not deleted from the
  source.

## Deviations

None from the instruction set. Two documented choices:

- `@codemirror/language-data` was dropped: it pulls every language mode into the
  bundle (~1 MB of chunks) and phase 1 only requires Markdown + Quarto.
- The browser harness (`demo.html`) has a dev-only plots fallback in
  `api.ts::listPlots` and a matching Vite middleware. Both are inert inside the
  Tauri webview, where the Rust command is used.

## Verification

```sh
cd numtac-app/src-tauri && cargo test    # 29 tests
cd numtac-app && npm run check           # svelte-check: 0 errors, 0 warnings
cd numtac-app && npm run tauri build     # release .app
```

Observed on this machine (2026-12-03):

- `cargo test` → 22 unit + 2 fixture + 5 HTTP tests pass. The HTTP tests open a
  real socket and assert status codes, `Content-Type` and body bytes, including
  a percent-encoded traversal attempt that must return 403.
- `npm run check` → 0 errors, 0 warnings.
- Rendered states inspected from the real backend payload and the real sample
  files: draft (maths, callout, table, code chunk with hidden `#|` options),
  results (figure embedded through the plot server), plots pane (file list +
  iframe), and the invalid chapter from phase 0.

Manual check:

1. Open `samples/demo-study`, select `chapter-01`.
2. `Draft`: the source pane highlights frontmatter, `{{< var >}}`, `:::`, `#|`
   and maths; the preview renders display/inline maths, the note callout, the
   table and the warning callout.
3. `Results`: the figure renders as an embedded plot; the `Plots` tab lists
   `velocity-profile.html` and shows it in the iframe.
4. Switch between chapters and stages, then back: the scroll position and
   selection of each document are preserved.
