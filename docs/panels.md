# The nine panels

The studio shows one chapter at a time and nine panels. Six movable tabs sit
on the left — **Instructions, ScratchPad, Results, Present, Draft, Publish** —
and three are pinned on the right — **Dashboard, BillBoard, Decisions**
(Decisions far right). Left tabs can be dragged or moved with Alt+←/→ and the
order survives restarts; pinned tabs stay put.

| Panel | File | Surface |
| ----- | ---- | ------- |
| Instructions | `instruct.qmd` | live Markdown editor + shared OpenCode pane (file read-only) |
| ScratchPad | `scratchpad.qmd` | live Markdown editor + shared OpenCode pane; build runs add code progress |
| Results | `results.qmd` | live Markdown editor + provenance report + shared OpenCode pane |
| Present | `present.qmd` | full live editor + shared OpenCode pane; **Preview** opens the slides list + generated preview in a separate window |
| Draft | `draft.qmd` | split source editor + preview + shared OpenCode pane |
| Publish | `publish.qmd` | split source editor + preview + shared OpenCode pane |
| Dashboard | `dashboard.html` | `dashboard.html` in an iframe — no shared pane |
| BillBoard | `billboard.qmd` (optional) | structured variable/value card canvas — no prose editor, no shared pane |
| Decisions | `decisions.qmd` | surprise/decision tables, composer, read-only log — no shared pane |

The chapter list on the left is collapsible: the **«** button in its header (or
**⌘\\**) hides it, and the narrow rail's **»** button restores it. The open or
collapsed state is remembered across restarts, like the pane width.

**Preferences** opens from the **⚙** button in the header or from the app menu's
**Settings…** item (**⌘,**). Both show the same dialog: document text size,
editor font and colours, shortcuts, and the panel layout. Under **Editor →
Palette** the source editor offers the five built-in themes (Studio, Light,
Dark, Sepia, Nord) plus presets inspired by **VS Code Dark**, **VS Code
Light**, **Obsidian Dark**, **Obsidian Light**, **Sublime Text (Monokai)**,
**LyX Classic** and **Word (Office)**. Under **Editor → Background** the
editor surface can follow the selected palette or use the CERFACS notebook
**Paper** texture (`#f9f4e2` with the 80 px grain tile). **Text colour**
overrides the palette text (on Paper, `studio`, `dark`, `nord`, `vscode-dark`,
`obsidian-dark` and `monokai` switch to dark paper ink so the text stays
readable); **Reset editor** returns it to Palette. The **Shortcuts** section
has an **Edit…** entry that opens the same editable shortcut sheet as **⌘/**.

## Keyboard shortcuts

The app menu carries every studio command, and the same keys work without it.
**⌘/** (or **Preferences → Shortcuts → Edit…**) opens the editable shortcut
sheet, which lists every action in **File, View, Panels, Consoles** and
**Editor** groups. Built-in defaults:

| Keys | Action |
| ---- | ------ |
| ⌘N / ⌘O / ⌘S / ⌘R | new chapter / open a study / save the document / rescan the study |
| ⌘\\ | show or hide the chapter list |
| ⌘⇧O | show or hide the OpenCode pane |
| ⌘= / ⌘− / ⌘0 | larger / smaller / reset document text |
| ⌘, / ⌘/ | Preferences / keyboard shortcuts |
| ⌘1 … ⌘6 | Instructions, ScratchPad, Results, Present, Draft, Publish |
| ⌘7 / ⌘8 / ⌘9 | Dashboard / BillBoard / Decisions |
| ⌘⇧D / ⌘⇧P | Decisions console / Present build console |
| ⌘B / ⌘I / ⌘K / ⌘⇧M | bold / italic / insert link / insert math |
| ⌥⇧F | align Markdown tables |
| Alt+← / Alt+→ | move the focused left tab in the strip (local tab control) |
| Esc | close a dialog or capture; close a popover elsewhere |

The heading outline starts unbound and can be assigned. Panel shortcuts are
named actions (they do not depend on the displayed tab order). To edit a
shortcut, click its chord in the sheet and press the new combination; a chord
must use ⌘, ⌃, ⌥ or a function key. **Esc** cancels capture, **Backspace**
clears a shortcut; every row has a reset button and the footer has **Reset
all**. If the chord is already assigned, the sheet warns and offers **Replace**,
which moves it and clears the other action. Reserved editing/system chords
(⌘C, ⌘V, ⌘X, ⌘Z, ⌘A, ⌘Q, ⌘W, ⌘H, ⌘M, ⌘Tab, ⌘Space, ⌘`) are refused. Overrides
persist in `numtac.keybindings`, and the native macOS menu accelerators are
synced so an old chord stops firing. While capturing a chord the native menu
accelerators are suspended so menu key-equivalents cannot swallow it.

## Live editor panels

Instructions, Results and the ScratchPad share `ProseStage`.

- Markdown is styled in place; the caret's line reveals its source.
- Maths is rendered with KaTeX. Click an equation to edit its LaTeX in a
  popover with an inline/display toggle.
- Decision drafts live here: **New decision** in the Decisions panel appends a
  `## Decision draft` template (no timestamp: the time that matters is the
  decision's), and **⇪ Push as proposal** turns the draft under the cursor into
  an unsigned proposal. Several drafts may sit in one file. A BillBoard sign
  attempt blocked by conflicts also appends a prefilled `## Decision draft`
  here (see **BillBoard** below).
- **Plot…** inserts a `plots/` figure at the cursor as
  `![caption](plots/file.html){#fig-id}`.
- **▤ Card from selection** (Instructions and ScratchPad) sends the selected
  passage — or the current line when nothing is selected — plus surrounding
  context to the read-only card agent. The returned draft card opens in the
  composer, where the scientist fixes the title, section and rows before
  **Add to BillBoard**. Cards hold **values only**: the agent and the composer
  refuse formulas, expressions, equations and derivations, and show the reason
  inline on the offending row; units, ranges and a short parenthetical note
  (`72.0022 Hz (target 72 Hz)`) are allowed. Nothing is signed; cards start
  unsigned.
- **Align Markdown tables** (▤ in the format bar, or ⌥⇧F) pads every pipe
  table in the document so its columns line up in the source view; it is
  undoable with ⌘Z. Saving (⌘S) applies the same alignment before writing the
  file, and the docbar says `Saved — tables aligned` when it changed the text.
  Frontmatter, fenced code blocks and non-table text are left untouched.
- **Agent drafting** is done through the shared OpenCode pane and the agent pin
  (see **Agent pin** below): pin the line to work on, then ask the agent in the
  pane. The old Agent-at-cursor popover button and shortcut have been removed.
- **☰ Outline** shows a collapsible heading tree for the current document. It
  lists every ATX and setext heading, H1–H6, indented by level and ignoring
  fenced code blocks and YAML frontmatter. Click a heading to jump to it; use a
  row's twisty to fold one section, or **Collapse all / Expand all** to fold
  every section with one click. The pane is resizable and remembers whether it
  is open. It is available in Instructions, ScratchPad, Results, Draft, Publish
  and Present.
- Results adds a provenance report on the right: every figure, its plot file,
  the data dump named in the caption, and the problems found. The divider is
  the same editor/preview split used by Draft and Publish.
- HTML plots rendered in the live editor (Results, and markdown previews in
  Draft/Publish) carry a **⛶ Full screen plot** button at the top-right. The
  full-screen view follows the CERFACS notebook figure template: the plot keeps
  its natural page size (from Quarto `{width=… height=…}` attributes, then the
  HTML plot's fixed `body` width/height, then the displayed box), is centred
  with `translate(-50%, -50%)`, and is uniformly scaled to fit the screen,
  capped at 2× (`data-fs-max` can override per figure). Return with Esc.
- Plot display resolves the screen artifact first, then slide, then the
  publication-quality QMD path; a missing, empty or stale derivative falls
  back to publication automatically.
- Results no longer shows the Provenance side panel. Figures are nested in the
  Outline tree at their document position with a plot (`▣`) or image (`▧`)
  glyph; clicking one jumps to its source line.
- Plot figures and the Plots pane (Results/Present) also carry **📁 Reveal in
  Finder**, which locates the file on disk in the OS file manager.
- Fenced code blocks render as a code block while the cursor is outside them;
  moving the cursor into the block reveals its raw Markdown (fences included).
  On the Paper background, inline code and code blocks get a warm highlighter
  wash with a subtle glossy inset edge, and the outline pane uses the slightly
  darkened paper surface with grain and a soft glass blur.

## ScratchPad

The live Markdown editor for `scratchpad.qmd`, using the same `ProseStage` as
Instructions and Results. The shared OpenCode pane sits on its right when open.

The Decisions build agent may add to `scratchpad.qmd`: after it writes and
executes code, it quotes the actual snippet under a `#### Progress` heading in
the section that describes the work (see the global **NumTacStudio ScratchPad**
skill). The editor reloads a clean buffer when the run ends; a buffer with
unsaved edits is kept and must be reloaded by hand.

## BillBoard

BillBoard is the chapter's structured canvas of **cards**. A card is a named
group of one or more `variable = value` rows in `billboard.qmd`; sections are
`##` headings and each card is a `.numtac-card` fenced div with a `###` title
and a `Variable | Value` pipe table. `billboard.qmd` is optional: v1 chapters
without it remain valid, old chapters create it on the first card write, and
new chapters get an empty one. The Svelte canvas parses and writes the file
through the backend; the shared OpenCode pane never writes it.

- **Only a signed Decision is a mandate.** A card on the board is an unsigned
  draft. **Sign card…** proposes a Decision with action `sign_card`, parameters
  `{"card":"<title>"}` and the card's ordered rows under `### Values`, then
  takes the scientist to Decisions to sign it. **Retire** proposes
  `retire_card`. The card title is the visible identity; ids stay internal.
- **States.** Each card is resolved against the signed Decision log:
  `draft`, `awaitingSignature`, `signed`, `revising` (signed rows still in force
  and proposed rows awaiting signature), `stale` (board rows differ from the
  signed mandate), `retiring`, `retired`, `missing` (an active mandate has no
  card on the board) and `malformed`. A missing mandate appears in the top
  **Signed mandates not on board** section with **Restore card**, **Revise &
  sign** and **Retire**. **Restore signed values** puts the signed rows back.
  Duplicate titles are flagged and cannot be signed.
- **Lifecycle.** Drafts can be edited (title and rows), moved between sections,
  reordered and deleted. A signed card locks its title and rows: **Revise &
  sign** edits the rows under the same title and proposes a new `sign_card`
  Decision while the old mandate remains enforced; **Retire** takes effect only
  when its Decision is signed. `sign_card` / `retire_card` Decisions never show
  **Edit** and the backend refuses to edit them (`mandateDecisionLocked`).
- **Values only.** Every row value is validated as a concrete value; formulas,
  expressions, equations and derivations (for example `1 + (N - nperseg) //
  hop`, `St = f Dj / Uj`, `50 Dj = 2.5 m`) are refused on add/edit/revise,
  during propose/sign (`formulaValue`), and shown inline in the composer. A
  short parenthetical note is commentary and ignored by the formula check, so
  `72.0022 Hz (target 72 Hz)` is accepted. A hand-edited formula card still
  displays, is flagged on the card, and cannot be signed.
- **Conflict gate.** Proposing or signing a card first runs a conflict scan
  (`billboard_check_sign`): deterministic prose assignments in the current
  stage files plus a read-only agent scan of `code/` for semantic conflicts.
  The prose scan treats the append-only ScratchPad differently: only the
  **latest explicit assignment of each variable** counts, so superseded
  ScratchPad history never blocks a sign. Symbolic definitions (for example
  `$\mathrm{Re}_\tau = u_\tau \delta / \nu$`) are not value conflicts.
  While the scan runs, BillBoard and Decisions show a banner naming the card
  and the elapsed seconds; a scan is single-flight (repeated clicks and sibling
  Sign buttons are disabled until it finishes). Successful code-scan results
  are cached in memory by chapter, card title, rows and a content snapshot of
  every `code/` file, so signing a proposal whose code and rows have not changed
  skips the OpenCode wait; any code or row edit invalidates the cache. Errors
  and timeouts are never cached.
  Conflicted cards are **not proposed or signed** (`billboardConflict` / code
  scan errors), and the Decisions **Sign** button re-runs the same check before
  signing an existing proposal. Instead, the app writes a prefilled
  `## Decision draft` into the ScratchPad (What: `Resolve BillBoard conflicts
  for "<card>"`, Why, and Details listing every prose/code conflict and card
  row). The scientist reviews and **Push as proposal**, signs it, and runs the
  build agent under that decision; the build rules allow it to edit
  `instruct.qmd`, the unsigned card rows in `billboard.qmd`, and append a
  ScratchPad correction, plus the usual `code/`, `data/` and `plots/`, only to
  resolve the listed conflicts. After the edit a clean re-scan is enough: the
  card can be proposed/signed again, with no backend link to the resolution
  decision.
- **Enforcement.** Active signed cards are prepended as absolute mandates to
  every spawned-agent and shared OpenCode prompt, checked when a Decision is
  signed or edited, checked again before any run/job executes, and scanned in
  app-mediated agent insertions; conflicting explicit assignments are refused
  with `mandateConflict` (or `cardChanged` when a card drifted after proposing,
  or `billboardConflict` when a card's prose conflicts). Human saves are never
  blocked; an external shared-pane write surfaces a **BillBoard conflict**
  banner from the audit watcher.

## Shared OpenCode pane

One `OpenCodePane` is mounted at the shell level, not inside each stage. It
appears on Instructions, ScratchPad, Results, Draft, Publish and Present, and it
is absent on Decisions, Dashboard and BillBoard. The stage editor keeps its own
surface (Draft and Publish keep their source + preview split) and the pane
becomes an additional right column.

- **Collapse** — the **»** button in the pane header hides it to a narrow right
  rail; **«** on the rail restores it. The iframe is destroyed on collapse, but
  the session is server-side and the same one returns. The width and the
  open/collapsed state are remembered across stages and restarts.
- **Resize** — drag the divider or focus it and use the arrow keys;
  double-click resets the width.
- **One session per chapter** — the title is
  `Studio · <study> · <chapter>` and the working directory is the chapter, so
  switching stages reuses the same OpenCode session. **New chat** starts a fresh
  one for the current chapter.
- **Profile** — the pane opens a `stage-write` session: the `build` agent with a
  scoped permission ruleset. It may edit and write `scratchpad.qmd`,
  `results.qmd`, `draft.qmd`, `publish.qmd` and `present.qmd`. It cannot write
  `instruct.qmd` or `decisions.qmd`, cannot create a new chapter-root file, and
  cannot run shell, terminal, subagent or browser tools. The proxy also forces
  every agent switch and session patch back to that profile. The user's own
  terminal inside the OpenCode web UI works: the proxy forwards its
  persistent-PTY API and tunnels the terminal WebSocket to the service.
  Instructions shows a **read-only file** badge while its pane is open.
- **Writing contract** — the first prompt of each shared session is prefixed by
  the proxy with the NumTac editor writing contract: stage files are rendered
  live for a scientist, so replies and edits must be finished Markdown
  (structured headings/paragraphs/lists/tables/code, LaTeX math, backticked
  symbols), never raw dumps or chatty text. The contract is injected once per
  session and is the same text used by the build and Agent-at-cursor prompts.
- **Agent pin** — each pinned prose stage (ScratchPad, Results, Present, Draft,
  Publish) keeps an OpenCode pin as a document offset. The docbar **✦ Pin**
  button or an Option-click on a line places it; the editor scrollbar shows a
  prominent rounded accent badge (`✦`, bold white on the accent colour, with a
  ring and shadow) at the pin's document position, and clicking it scrolls the
  pin line to the centre without moving the selection. A wide accent curly
  brace overlays the OpenCode pane's left edge — a thick stroke over a soft
  halo, with a larger kink — its point following the pinned line as the editor
  scrolls and clamping to the top or bottom with an accent chip for `▲`/`▼`
  when off-screen. The collapsed rail keeps the same accent `✦` badge; no
  layout geometry changes.
  The **live** editor and the split **source** editor both carry the pin.
- **Promotion** — **Add to <stage>** inserts the newest assistant reply at the
  editor cursor as an ordinary unsaved buffer edit; ⌘S writes the file. **Make
  decision** fills the Decisions composer with a one-line condensation and
  switches to Decisions; nothing is proposed or signed automatically.
- **Two writers** — the web UI sees saved files, not the app's unsaved buffer.
  A shell-level watcher polls all five writable prose files every 0.7 s and
  feeds every change into the open editor: an agent write lands in the buffer
  while you watch, with no click. If the buffer held unsaved text, that text is
  set aside — not thrown away — and the editor offers **Restore my text** (or
  **Dismiss**). The live update runs even when OpenCode is unreachable.
- **Pasted images** — the embedded page carries a small paste repair ahead of
  OpenCode's own handler. macOS hands a copied screenshot or a *Copy* from
  Preview over as a TIFF with no MIME type, so the composer used to label it
  `application/octet-stream`; OpenCode forwards only `image/png`, `image/jpeg`,
  `image/webp` and `image/gif`, so the model received the file name and nothing
  else. The repair relabels an image from its magic bytes, redraws anything
  else the platform can decode (TIFF, BMP, HEIC) as PNG, and re-delivers the
  paste; a file it cannot decode is passed through unchanged.
- **Audit** — a direct web UI write appends one unsigned
  `### Agent … [web edit]` block to `decisions.qmd`: the stage, the session,
  `+N −M` lines, the first changed line, and a capped excerpt of the changed
  lines (20 lines or 1 200 characters). The watcher polls all five writable
  prose files, not just the one on screen, and skips a change the app itself
  saved. The block is not a decision: Decisions stays the only signed,
  append-only surface, and Instructions stays read-only for the session. The
  changed region is also scanned against signed BillBoard cards; an explicit
  conflicting assignment raises a **BillBoard conflict** banner in the pane.
- **Mandates** — every prompt in a chapter session is prefixed with that
  chapter's active signed BillBoard cards, generated fresh per prompt so a
  mandate signed mid-conversation is in force on the next turn.

A decision carries two prose sections and one optional one: **What** — one
line, the choice, shown in the panel's list — **Why** — the reasoning — and
**Details**, for the numbers, paths and exact settings that only sometimes
matter. Why and Details are shown when the row is opened in the viewer popup.
Drafting is the scientist's own words: the editor popup is a markdown editor
with a What field, a Why editor, an optional Details editor and (behind a
toggle) the action and parameters; there is deliberately no LLM drafting
button, so a decision is never justified by the model's reasoning. The
append-only log lives behind the **Log** button.

All three sections are covered by the signature: a block with no Details keeps
the exact pre-Details canonical payload, so every existing signature still
verifies, while removing a Details section that was signed breaks the
signature.

A decision's text stays editable until it is executed, whatever its current
answer is: a rejected or postponed decision can be rewritten and proposed
again. **Edit** rewrites the block in place — the old text is deleted and a
fresh `PROPOSED` block with the same id is appended — so an edited signed
decision loses its signature and must be signed again. Once an execution record
exists the row is locked and Edit is not offered. BillBoard lifecycle decisions
(`sign_card` and `retire_card`) are never editable: Edit is hidden and the
backend refuses with `mandateDecisionLocked`; change them by proposing a new
card Decision from BillBoard. Signing a decision whose values or parameters
conflict with a signed BillBoard card is refused with `mandateConflict`.

Chat is free conversation: nothing is appended to `decisions.qmd` when a
message is sent.

## Decisions

The panel groups **Surprises above Decisions**, both read from the same
append-only `decisions.qmd`:

- **Propose an entry** writes an unsigned `PROPOSED` block. The row's
  **Sign / Reject / Postpone** buttons append a signed status transition; a
  surprise only gets **Sign**. Nothing enters the execute queue until it is
  signed and its signature verifies.
- **Decision time** exists only once a decision is made. The `## Decision draft`
  heading carries no time — a draft is not a decision — and the table's
  **Decision time** column is stamped by **Sign**, **Reject** or **Defer**.
  Proposals have no decision time (`—`).
- **Backlog** is the last section: every **postponed** decision lives there with
  no decision time, so it cannot hide between older rows. Signing, rejecting or
  deferring one stamps that moment's time and moves it back into Decisions in
  its proper place. The section only appears when something is in it. The order
  rule lives in `decision_log::summarise`, so the table and any other reader
  agree.
- **Columns** are the five a scientist reads: **Decision time · What · Status ·
  Exec · Actions**. The internal id and the signature stay in the log, the row
  tooltip and the viewer popup; they are not columns. A row is selected for
  **Run cmd** / **Submit** by clicking it (or Enter on a focused row).
- **Delete** appears only on an unsigned `PROPOSED` row. It asks for a second
  click, then removes the proposal and leaves the rest of the log untouched. A
  signed transition or an execution record protects the row: Delete is not
  offered, and the backend refuses the call even if it is invoked directly.
- **Writing during Execute** — the composer, **Add proposal** and the row's
  Sign/Reject/Postpone stay available while Execute runs. Those writes go
  through the app's append path, and the Execute guard recognises the chain of
  app-authored appends; anything else — a raw rewrite by the agent or an
  external editor — still raises `logTampered` and stops the run. A proposal or
  signature made during a run waits for the next Execute, because the queue is
  fixed when the run starts. Execute, Build…, Run cmd, Submit and Delete stay
  disabled until it finishes.
- **New decision** does not open a dialog. It switches to the **ScratchPad** and
  appends a `## Decision draft` template with a **What** line (the one the table
  lists), a **Why** section and an optional **Details** section. Write there, then
  **⇪ Push as proposal** creates an **unsigned PROPOSED** decision and returns
  to the table. Signing is always a separate click; nothing is ever signed
  silently. The draft stays in the ScratchPad, so copies there are expected.
  The What text may sit on the heading line (`### What Rerun …`) or below it.
  A draft with no What, or a push the backend refuses, says so in a banner in
  the panel instead of doing nothing.
- **EXECUTE n** opens the **Build agent** console and runs every signed,
  verified build decision that has no successful agent execution yet and whose
  last attempt did not fail. A decision whose job is still **SQUEUED** or
  RUNNING is in the queue too, but Execute **checks the job** (a Poke) instead
  of running the agent again, then moves on — so the button is never dead while
  a job waits. It calls the build agent sequentially, so each
  decision gets its own `### Agent …` post-execute entry with the tool calls and
  the final update. A per-decision failure does **not** stop the queue: the
  console marks that item `failed`, records the error, and continues with the
  next decision; the run finishes as `failed` with a summary. A decision whose
  last run failed is marked **failed** in the table and stays **out of the
  queue**, so a later Execute cannot retry it silently; its **Retry** button
  runs it again explicitly, and re-signing it also counts as a fresh attempt.
  If the agent submits a Slurm job — a tool that actually ran `sbatch` returns
  `Submitted batch job <id>` — the app records a `### Job [pending]` entry,
  **stops that decision's run and moves to the next one**, so a long queue never
  holds the queue up; the row then reads SQUEUED and Poke brings it back. The
  host for Poke is read from the `ssh <host> …` in the same tool call, or from
  the decision's `host` parameter. When neither exists the job is recorded as
  **UNKNOWN** and leaves the queue — the app never runs `ssh unknown …`.
  A job like that offers **Set host**: give the ssh target once, the app records
  it on the job, and Poke works from then on.
  The console is one window with three parts: the **Execute queue** (each
  decision's human-readable time and What — no ids), the **Brief** (the
  documents embedded in the prompt, with sizes) and one **stream** that shows
  the model's thinking, its tool calls and its writing in the order they
  happened, the same shape as the OpenCode web UI. A thinking block collapses
  on its header; a tool row opens to show its output. A failure is shown in the
  stream, in a banner and in the conversation, so the model's own error message
  reaches the scientist instead of being hidden behind the final exit code.
- **Console** reopens the last Execute run without starting a new one, so the
  stream can be inspected after the run finished. The **Brief** list shows
  every chapter document embedded in the prompt, with the size embedded and,
  when it is capped, the full file size (`11.7 kB of 362.3 kB`). The append-only
  `scratchpad.qmd` is embedded in full while it fits (up to 400 kB), so the
  agent sees the whole working history without reading it back; only a larger
  one is capped to its most recent part, and the prompt then says so. The other
  documents keep their opening. `dashboard.html` is served
  separately and is not part of the prose brief. `decisions.qmd` is included
  as the full current decision table condensed from the append-only log:
  latest block per id, all signed decisions in full, no cap; superseded
  transitions and agent/run records stay out of the digest and remain on disk
  in the raw log. The **Ask or refine** box
  continues the same OpenCode session: the follow-up is signed as an
  `agent-chat` decision, the agent keeps the chapter context, and its reply is
  appended to the log. There is no default time limit — a long post-processing
  run keeps going — and **Stop** kills the running child; the remaining queue
  items stay queued. A decision that sets `parameters.timeout_seconds` still
  gets that explicit deadline.
- **Exec** on each row shows the post-execute entries (`agent`, `run`, `chat`,
  `job`, `completed`, `outcome`). The decision viewer also shows the LLM-filled
  **Outcome** attribute; it is recorded from the agent's `Outcome:` reply line
  when the run finishes (and carried into future build-brief decision digests). Click it to expand the update, its tool calls and its
  output.
- **Complete** on a signed decision records that its work is done **without
  changing its status**: a `### Completed … [ok]` block is appended, the row
  shows `SIGNED` with a `completed` mark, and the decision leaves the EXECUTE
  queue. It exists for work finished outside the queue — a build chat, a manual
  run, or a bot that reports it is done — where no `### Agent` record was
  written. It is idempotent and never signs again; the decision keeps its
  signature.
- **Run cmd** runs a decision's allow-listed shell command; **Submit** sends a
  job over SSH. These are separate from the LLM execute queue.
- A submitted job makes its decision **executed**: the decision was carried out
  the moment `sbatch` returned, so the row locks. The status cell then shows the
  job's last known Slurm state — **SQUEUED** while it waits (e.g.
  `PENDING (Priority)`), then **RUNNING**, **EXECUTED** or **FAILED**. Nothing
  polls: **Poke** is the only call to the cluster, and it appends a `### Job`
  record with the state it read (`squeue`, falling back to `sacct`).
- **✦ Build…** opens the ad-hoc build agent. It is the only build-mode entry
  point outside the queue, and it still signs a decision before running.
- The log below the composer renders the whole file read-only.

The **Table | Ledger** toggle swaps the two tables for the **parameter
ledger**, which answers the question the table cannot: *what is the value of
this quantity now, and how did it get there?*

The scientist maintains only the decisions table. The quantities a decision
chose — and what those quantities depend on — are **inferred by an index agent**
that reads the table. Nothing has to be written into a decision to make the
ledger work.

- **The agent is explicit.** The ledger shows *Index with the agent (N)* when
  blocks are new or changed, and *Re-index (N changed)* after the log moves.
  Nothing spends a model call on its own. The button is the only trigger.
- **Incremental and cached.** Each block is hashed; only new or changed blocks
  are sent. The cache lives outside the chapter
  (`~/Library/Application Support/NumTacStudio/param-index/`) and is
  rebuildable. The decisions table stays the only source of truth.
- **Inferred is marked.** A value the agent read is drawn muted and prefixed
  `~`; a value a block records itself is not. The UI never presents an
  inference as a recorded fact.
- **Explicit still wins.** If a block already carries a `### Values` section,
  those pairs are used verbatim and that block is never sent to the agent. The
  composer and the draft template no longer offer it; it exists for blocks that
  already have one.

A quantity's name is dotted and the part before the first dot is its
**category**, so the ledger groups itself (`DOMAIN`, `MESH`, `RECORDING`…) with
no extra field. A quantity is a step function of the log: the value it holds
between two decisions. The value shown is the latest **signed** one; a
rejection, deferral or unsigned proposal is history, not the value, and an
unsigned opinion newer than the current value appears beside it as
`proposed: …`.

- **Current value first.** One row per parameter, 80 % of the width on the name
  and the value, with a small status badge and the decision time.
- **Links on focus.** Hovering or focusing a parameter highlights the ones a
  single decision changed with it (`changed with: mesh.y_plus`), in both
  directions, and dims the rest. A link the agent inferred (`depends on: …`) is
  drawn dashed and muted. Only what the log proves, or the agent explicitly
  inferred, is drawn; no semantic "dx forces y+" is invented.
- **History on demand.** Expanding a row lists every value it has taken, newest
  first, each with its status, decision time, the block's What, any co-changed
  parameters and any inferred dependency; clicking one opens the viewer.
- **As of.** A slider rewinds the whole ledger to a point in the log — the
  state of the chapter at that moment — and `Now` returns it. Order in the
  append-only log, not a parsed date, is the sequence, so equal or missing
  timestamps never reorder history.
- **Search** filters by parameter name.

The index behind it (`decision_log::parameter_index`) is a pure function of a
decision table plus the cached inference, so it works on any chapter's log and
is unit-tested without a UI.

## Dashboard

The panel loads `/dashboard/<chapter>` from the loopback preview server. The
page is ordinary HTML and may embed plots from `/plots/<chapter>/…`. It is
built or changed by the build agent in the Decisions panel, or edited directly
on disk.

## Draft and Publish

These keep the split source editor + Quarto preview. The shared OpenCode pane
adds a third right column when it is open; collapsing it returns the full width
to the editor + preview split. Their panels are ordinary `.qmd` stage files;
publish remains an authoring surface until the site render pipeline lands.

## Present

The Present tab is the `present.qmd` editor (with the shared OpenCode pane on
its right) plus a **Preview** button in the editor tab bar. The slides tree and
the Present preview live in a separate resizable preview window opened by
**Preview** (or the Present console shortcut); clicking **Preview** again
focuses that window if it is already open. The preview window holds the slide
list on the left and the Present preview toolbar and rendered deck on the
right, with its own build console; it can be dragged to another display at that
display's resolution. Closing it leaves the editor and OpenCode in the main
window, and **Preview** reopens it with the current deck state.

- **Left — Builder / Source tabs** — **Builder** is `present.qmd`: the full
  `ProseStage` editor, exactly like the ScratchPad editor (live Markdown, the
  format bar, outline, plots/images and maths). This is
  the scientist's content and layout intent, not Quarto syntax. **Source**
  exposes the generated qmd files themselves: the single `present-master.qmd`
  (opened with its outline of title/section/content slides), the title slide,
  and each slide/section qmd view. A slide view is the deck template plus that
  slide's extracted section; saving writes the body back into that section of
  the single master. The `</>` button on a slide row opens its qmd in Source.
- **Preview window, left pane — Slides** — the generated slide list, with a
  **Full deck** entry and the deck build footer. Clicking a slide **never runs
  Quarto**. The **Full deck** row loads the Reveal.js deck; clicking an
  individual slide opens that slide's isolated preview and keeps **Render
  slide** available, even after a Render-Full. The status dot shows whether the
  isolated preview is current (green), stale (amber, the slide or the master
  changed since it was rendered) or absent (hollow). A current full deck marks
  every included slide green even when its isolated preview is older, because
  Render-Full rendered that slide too. The **Render slide** button renders the
  selected slide explicitly by extracting its section from the single
  presentation qmd; the result is cached under
  `_site/<chapter>/present-preview-N.html`. The
  checkbox on each row includes or excludes the slide from **Render-Full**, so
  a scientist can iterate on a subset without rendering the whole deck. The
  `</>` button opens that slide's generated qmd in the main window's Source
  tab.
- **Preview window, right pane — Present preview** — the selected slide's
  isolated render, or the rendered Reveal.js deck for the **Full deck** row, in
  a single iframe with the full toolbar (**Console**, **Source**, **Render
  slide**, **Full screen**, **Rebuild**, **Render-Full**, **PDF full/slide** and
  **Close**). A **stale** full deck is not loaded at all: the pane asks for
  Render-Full instead, because an old embedded render can be ~100 MB and blocks
  the window. A manual/agent `quarto render` can overwrite
  `present-master.html` without the app's bridge; the preview server injects
  `numtac-reveal-bridge` on the way out when it is missing, so the deck still
  accepts slide navigation. **Full screen** presents it full screen; Esc or
  **Exit full screen** leaves it. The main Present panel remains the single
  owner of rendering state and backend calls; the preview window mirrors that
  state and sends actions back (selection, build/render, include toggles, PDF
  and chat), so closing it and pressing **Preview** again restores everything.
- **PDF slide / PDF full** export the already-rendered slide or deck to
  `_site/<chapter>/present-preview-N.pdf` / `present-master.pdf` and open it.
  The export runs Playwright against the loopback preview server (so the theme
  CSS and `/plots/…` resolve), waits for `Reveal.isReady()`, every iframe and a
  settle delay, then prints with the deck's own CSS page size. The buttons are
  enabled only once the matching HTML render exists and is current. The Python
  is `NUMTAC_PDF_PYTHON`, else `~/src/madhavam39/bin/python`, else `python3`.

`present.qmd` is **not rendered directly**. Saving it (⌘S or the Save button)
bumps the document's save epoch; the panel then asks the local model to turn
the notes into:

```
<study>/_site/<chapter>/
  present-master.qmd        # the ONE presentation qmd: frontmatter + title/section slides + every slide inline
  present-manifest.json     # app index; per-slide render toggles (slide ids, not files)
  present-render.qmd        # render copy; disabled slide sections removed, no embed
  present-master.html       # full render output; small, not self-contained
  present-render_files/     # Reveal.js libraries for the full deck; generated
  present-preview-N.html    # cached render of slide N (extracted from the master)
  present-preview-N.json    # slide N preview cache key
  present-render-slide-N.qmd / _files/  # temporary extracted render source + support folder
  deck_res2560x1440.css     # CERFACS template assets copied as REAL files
  deck_res1280x720.css
  cerfacs_theme.css
  deck-head.html
  deck-local-paths.html
  fonts/                    # theme fonts; copied after a render
  present-full.json         # enabled selection of the last Render-Full
  _quarto.yml               # keeps the generated folder its own Quarto project
```

**One presentation qmd, extracted slide renders.** `present-master.qmd` is a
single complete Quarto document (no `{{< include >}}` shortcodes, no separate
slide source files). The app derives the slide template from its YAML
frontmatter — `format`/`theme`, CSS, fonts, logo, footer, `include-in-*`, slide
number and every other reveal.js option — removes only the title-slide keys
(`title`, `subtitle`, `author`, `institute`, `date`) and forces
`embed-resources: false`. **Render slide** extracts slide N's section from the
single master, prepends that template, renders a temporary
`present-render-slide-N.qmd` and caches the HTML. This keeps a single-slide
preview identical to the slide in the full deck while the master stays the
only presentation file. A legacy deck whose master used includes and separate
slide files is migrated on load by inlining the slide bodies.

The model returns slide bodies; the app inlines them into the master. The
Render-Full master check returns a corrected complete master; the app validates
it, **preserves the title-slide frontmatter values verbatim** (`title`,
`subtitle`, `author`, `institute`, `date` — a blanked value is restored) and
keeps every slide. An absolute `theme:`/escaping `css:` path is rewritten:
template assets are copied into `_site/<chapter>/` as real files (never
symlinks, because the preview server refuses paths that canonicalise outside
the site), external CSS `@import`s are copied alongside, and compiled theme
CSS/fonts are synced after each render so `default.css` and `fonts/` resolve.
The isolated preview hides only Reveal's navigation chrome (controls, progress
bar, slide number), because a lone slide would show the wrong number.

A deck built before this design (master with includes + slide files) is
migrated on load: the slide bodies are inlined into the single master and the
old slide source files are removed; cached previews whose fingerprint still
matches stay current.

Renders always force `embed-resources: false`: the deck HTML stays small, the
Reveal.js libraries live in the support folder, and plots are fetched from the
loopback `/plots/<chapter>/…` route. The preview server sends `no-cache` plus an
`ETag`, so an unchanged deck answers `304` and WebKit keeps the parsed document
and decoded images. A deck from an older build has no support folder; it is
marked stale and never loaded, so the old self-contained HTML cannot block the
app. Off-screen plot iframes and images are marked `loading="lazy"`.

The chapter root stays closed — the generated files live under `_site`, never
next to `present.qmd`. The model returns JSON; the backend validates it,
inlines the slides into the single master, rejects executable code chunks and
writes atomically. **Build deck** writes the deck and then renders the full
deck and every slide preview with Quarto (no extra model call), so the panel
never opens on old/stale HTML. The **Rebuild** button runs the same build.

### Build console

**Build deck**, **Rebuild**, **Render-Full** and the **Console** button open a
modal that shows the run as it happens:

- **Activity** — phases (`Reading present.qmd`, `Calling skill`, `Rendering
  with Quarto`), every tool call with its input and output, and errors. The log
  stays at the bottom unless you scroll up.
- **Thinking** — the model's reasoning deltas, streamed live. It is collapsed
  with the **Thinking** toggle and can be reopened after the run.
- **Output** — the raw model text (the deck JSON or the corrected master),
  collapsed by default because it is large.
- **Stop** — interrupts the OpenCode session (or kills the Quarto child) and
  marks the run cancelled. The signed decision and the failure are still
  appended to `decisions.qmd`.
- **Ask or refine** — sends a follow-up to the same OpenCode session. If the
  answer is a JSON deck it replaces the generated slides and the preview
  refreshes; if it is prose it appears in the conversation. Each turn is a
  signed `mode: "present-chat"` decision and is logged, but it never joins the
  Decisions execute queue.

The console is backed by the OpenCode session API, not the CLI: the app
creates a read-only session at the chapter directory (`plan` agent, edits /
writes / shell / the global `shell_run` MCP tool denied), subscribes to
`/api/event` before sending the prompt, and polls the in-memory run state. A
save-triggered rebuild does not open the modal; the preview's run strip shows
its phase and a **Stop** button instead. The session is archived, so it does
not clutter the OpenCode session list, and it survives while the app is open.

**Render-Full** asks the model to check `present-master.qmd` (it may reorder
slides or add title/section slides, but must preserve frontmatter values), then
writes `present-render.qmd` with the disabled slide sections removed (title and
section slides stay) and `embed-resources: false` forced, and runs:

```sh
quarto render present-render.qmd --to revealjs --no-execute --output present-master.html
```

The real Reveal.js deck is served by the loopback preview server at
`/present/<chapter>/present-master.html` and embedded in the right pane for the
**Full deck** row; an individual slide opens its own isolated render. The
full-deck HTML carries a small `postMessage` bridge, and the preview server
injects it when a manual render overwrote it, so the deck always accepts
`Reveal.slide(...)`. The Full deck row shows
`N/M` when a subset is active and a green or amber dot for a current or stale
render. `--no-execute` is mandatory: the model's Markdown must never run code.
The **Source** button in the preview shows the raw generated source of the
selection; the left **Source** tab edits the master, title slide and each
slide/section qmd.

The generated `_site/<chapter>/_quarto.yml` makes that folder its own Quarto
project (`output-dir: .`, render only `present-master.qmd`). Without it, a
study-root `_quarto.yml` that renders `chapter*/*.qmd` scans `decisions.qmd`
and fails on an `{{< include >}}` in a logged deck.

The convention is also packaged as the global **NumTacStudio Present** skill,
so an interactive OpenCode session asked to work on a presentation follows the
same single-qmd layout and CERFACS 2560×1440 deck profile. Present builds and chats are signed decisions
with `mode: present` / `present-chat`; they are recorded in `decisions.qmd` but
do not join the Decisions execute queue. Renders are **not** decisions: the
master check runs under an unlogged signed authorisation, and neither
**Render slide** nor **Render-Full** adds an entry to the Decisions panel.
