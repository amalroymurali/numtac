# Instruct — live markdown editing

Date: 2026-12-04

The Instruct stage is a single, in-place editing surface. There is no source /
preview split: the Markdown is styled where it is written, and moving the caret
onto a line reveals that line's raw syntax so it stays editable.

## One buffer, no hidden model

The editor is still CodeMirror 6 over the exact `.qmd` text. Live preview is a
set of decorations computed from the document and the selection:

- headings grow (`## Problem` renders as a heading; the `##` appears when the
  caret is on that line);
- `**bold**`, `*italic*`, `~~strike~~`, `` `code` `` and `[links](…)` lose their
  markers and take their rendered style;
- bullets become `•`, block quotes get a rule, YAML front matter is dimmed;
- `$x$` and a single-line `$$…$$` are rendered with KaTeX.

Because it is a decoration layer, the buffer never diverges from the file:
saving writes exactly the bytes the editor holds, which is invariant 2.

## WYSIWYG maths

Maths is treated as a node, not as source. Every equation is rendered with
KaTeX **whether or not its line is active** — the way the Quarto visual editor
shows an equation — and clicking it opens an equation editor anchored at the
equation:

- a LaTeX field with a **live rendered preview** that updates as you type;
- an **inline / display** toggle; converting an inline equation to display gives
  it its own `$$` block;
- **Remove** deletes the whole equation.

**∑ Math** in the docbar (or **⇧⌘M**) creates a new equation; if text is
selected it becomes the initial LaTeX. A single-line `$$…$$` and a multi-line
`$$` block both render as display equations.

The equation is atomic in the editor: arrow keys step over it and
Backspace/Delete next to it removes the whole node, never a stray `$`. Adjacent
equations are kept apart so `$x$$y$` cannot be mistaken for a display delimiter.

## Figures and plots

**Plot…** in the docbar lists the files in the chapter's `plots/` folder and
inserts the chapter's figure syntax at the cursor:

```markdown
![Velocity profile](plots/velocity-profile.html){#fig-velocity-profile}
```

In the live editor that renders as an embedded plot (an `<iframe>` for an
`.html` plot, an `<img>` for PNG/SVG/WebP), with the caption underneath. The
plot is served by the same loopback server as the Results preview, so nothing is
copied or inlined. Hover a figure and press **✎** (or click the caption) to
reveal the markdown and edit the path or caption.

The agent's insertion brief also lists `plots/` and is told the figure syntax,
so *"insert the velocity profile plot"* at the cursor resolves to a real file
rather than an invented one.

## Agent at the cursor (removed)

The Agent-at-cursor popover has been removed; use the pinned shared OpenCode
pane instead. Historical description:

The docbar button **✦ Agent at cursor** (or **⌘⏎** inside the editor) opens a
small popover anchored under the caret. It is available on Instructions and
Results, but not in the ScratchPad, whose only LLM is the read-only chat. Type
an instruction, press **Insert**:

1. the caret is snapped to the end of the current block, so a paragraph is never
   split mid-sentence or mid-list-item (on a blank line it stays put);
2. `agent_insert` signs a decision and appends it to `decisions.qmd`;
3. the agent receives the chapter's prose documents, with
   `<!-- NUMTAC_INSERT -->` marking the insertion point;
4. it runs **without `--auto`** — the insertion agent can only answer with text,
   so it cannot edit files or call tools;
5. the reply is cleaned (a wrapping fence and an echoed marker are removed) and
   inserted into the buffer, selected for review;
6. the snippet is recorded in the decisions log under
   `### Agent … [insert ok]`, so the draft is auditable even if it is later
   edited.

Nothing is written to disk until **⌘S**. The editor is read-only while the agent
drafts, so the insertion offset cannot drift.

## Honest limitations

- The equation editor edits **LaTeX with a live preview**, not a LyX-style
  structured formula tree: there is no visual fraction builder inside the
  document, and the LaTeX source remains the truth (which is what keeps the
  `.qmd` byte-identical).
- Tables and images stay as raw Markdown in the live view; they are rendered in
  the Results/Draft preview panes.
- Revealing the source on the active line is deliberate, not a bug: a WYSIWYG
  document model would break the byte-identical guarantee.
- The live view is Instruct-only for now. The same extension can be enabled for
  the other prose stages, but their split view is still the default.
