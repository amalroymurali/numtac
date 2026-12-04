# The eight panels

The studio shows one chapter at a time and eight panels, in this order:

| Panel | File | Surface |
| ----- | ---- | ------- |
| Instructions | `instruct.qmd` | live Markdown editor |
| Decisions | `decisions.qmd` | surprise/decision tables, composer, read-only log |
| ScratchPad | `scratchpad.qmd` | live Markdown editor |
| Dashboard | `dashboard.html` | `dashboard.html` in an iframe |
| Results | `results.qmd` | live Markdown editor + provenance report |
| Draft | `draft.qmd` | split source editor + preview |
| Publish | `publish.qmd` | split source editor + preview |
| Present | `present.qmd` | split source editor + preview |

## Live editor panels

Instructions, ScratchPad and Results share `ProseStage`:

- Markdown is styled in place; the caret's line reveals its source.
- Maths is rendered with KaTeX. Click an equation to edit its LaTeX in a
  popover with an inline/display toggle.
- **Plot…** inserts a `plots/` figure at the cursor as
  `![caption](plots/file.html){#fig-id}`.
- **✦ Agent at cursor** (⌘⏎) drafts a snippet into the buffer. Nothing reaches
  disk until ⌘S.
- Results adds a provenance report on the right: every figure, its plot file,
  the data dump named in the caption, and the problems found. The divider is
  the same editor/preview split used by Draft and Publish.

## Decisions

The panel groups **Surprises above Decisions**, both read from the same
append-only `decisions.qmd`:

- A surprise can be signed. A decision additionally gets Sign / Reject / Defer /
  Postpone.
- The composer writes a surprise or a decision, signs it and appends it. The
  agent can draft one line with **✦ Ask agent**, but the scientist must press
  **Sign & add**.
- **RUN** is enabled only for a signed, verified decision; surprises cannot run.
- The log below the composer renders the whole file read-only.

## Dashboard

The panel loads `/dashboard/<chapter>` from the loopback preview server. The
page is ordinary HTML and may embed plots from `/plots/<chapter>/…`. It is
built or changed by the agent in ScratchPad, or edited directly on disk.

## Draft, Publish, Present

These keep the split source editor + Quarto preview. Their panels are ordinary
`.qmd` stage files; publish and present remain authoring surfaces until the
render pipeline lands.
