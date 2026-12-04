# The eight panels

The studio shows one chapter at a time and eight panels, in this order:

| Panel | File | Surface |
| ----- | ---- | ------- |
| Instructions | `instruct.qmd` | live Markdown editor |
| Decisions | `decisions.qmd` | surprise/decision tables, composer, read-only log |
| ScratchPad | `scratchpad.qmd` | Notes live Markdown editor + read-only Chat |
| Dashboard | `dashboard.html` | `dashboard.html` in an iframe |
| Results | `results.qmd` | live Markdown editor + provenance report |
| Draft | `draft.qmd` | split source editor + preview |
| Publish | `publish.qmd` | split source editor + preview |
| Present | `present.qmd` | split source editor + preview |

## Live editor panels

Instructions and Results share `ProseStage`; the ScratchPad uses it for its
**Notes** tab only.

- Markdown is styled in place; the caret's line reveals its source.
- Maths is rendered with KaTeX. Click an equation to edit its LaTeX in a
  popover with an inline/display toggle.
- **Plot…** inserts a `plots/` figure at the cursor as
  `![caption](plots/file.html){#fig-id}`.
- **✦ Agent at cursor** (⌘⏎) drafts a snippet into the buffer. Nothing reaches
  disk until ⌘S. It is not offered in the ScratchPad.
- Results adds a provenance report on the right: every figure, its plot file,
  the data dump named in the caption, and the problems found. The divider is
  the same editor/preview split used by Draft and Publish.

## ScratchPad

Two tabs share the panel:

- **Notes** — the live Markdown editor for `scratchpad.qmd`.
- **Chat** — an OpenCode-style conversation with the chapter agent. It is
  **read-only**: the agent runs in OpenCode's `plan` mode, never gets
  `--auto`, and the chapter tree is verified unchanged before the turn is
  logged. Every message is signed as a read-only decision and appended to
  `decisions.qmd`; the transcript is rebuilt from those blocks.

## Decisions

The panel groups **Surprises above Decisions**, both read from the same
append-only `decisions.qmd`:

- **Propose an entry** writes an unsigned `PROPOSED` block. The row's
  **Sign / Reject / Postpone** buttons append a signed status transition; a
  surprise only gets **Sign**. Nothing enters the execute queue until it is
  signed and its signature verifies.
- **✦ Ask agent** in the composer drafts one line; the scientist reviews it,
  presses **Add proposal**, then signs the row.
- **EXECUTE n** runs every signed, verified build decision that has no
  successful agent execution yet. It calls the build agent sequentially, so
  each decision gets its own `### Agent …` post-execute entry with the tool
  calls and the final update. Execution stops on the first failure; the
  remaining decisions stay queued.
- **Exec** on each row shows the post-execute entries (`agent`, `run`, `chat`,
  `job`). Click it to expand the update, its tool calls and its output.
- **Run cmd** runs a decision's allow-listed shell command; **Submit** sends a
  job over SSH. These are separate from the LLM execute queue.
- **✦ Build…** opens the ad-hoc build agent. It is the only build-mode entry
  point outside the queue, and it still signs a decision before running.
- The log below the composer renders the whole file read-only.

## Dashboard

The panel loads `/dashboard/<chapter>` from the loopback preview server. The
page is ordinary HTML and may embed plots from `/plots/<chapter>/…`. It is
built or changed by the build agent in the Decisions panel, or edited directly
on disk.

## Draft, Publish, Present

These keep the split source editor + Quarto preview. Their panels are ordinary
`.qmd` stage files; publish and present remain authoring surfaces until the
render pipeline lands.
