# Agent bridge

Date: 2026-12-04

The **Build agent…** button in the Decisions panel hands the chapter to a local
coding agent (`opencode` by default, `claude` optional) and brings the result
back into the decisions log. It is the only build-mode entry point: the agent
may write under `code/`, `data/` and `plots/`, and may add the executed code's
actual snippet to `scratchpad.qmd`.

The ScratchPad has a separate **read-only chat**; see below.

## What the agent receives

One brief, built by `agent_bridge::build_prompt`, containing:

0. the chapter's active **BillBoard mandates** (when any signed `sign_card`
   Decision is in force): each card title, signer/time and its ordered
   variable/value rows, followed by the absolute-mandate rule — do not
   contradict, recompute, replace or run with another value; stop and report a
   conflict. The block is generated fresh for every prompt and never persisted
   into chapter files. Every spawned prompt (build, follow-up, Agent at cursor,
   draft, index, Present build/master check, card generation) and every shared
   OpenCode prompt proxied through `opencode_web` carries it. Draft cards are
   not mandates;
1. the task, exactly as typed in the dialog;
2. the prose documents — `instruct.qmd`, `scratchpad.qmd`, `results.qmd`,
   `draft.qmd`, `publish.qmd`, `present.qmd`, and a **condensed
   `decisions.qmd`**: the current decision table (latest block per id) with
   every current decision, all **signed decisions included in full** (status,
   What, Why, Details, Outcome, Values, Action). Only superseded transitions and
   `### Agent`/`### Run` execution records are left out; the raw append-only
   log stays on disk. `dashboard.html` is HTML and is left out of the prose
   brief;
3. the rules: the working directory is the chapter, write only inside
   `code/`, `data/`, `plots/` or to `dashboard.html`; the **ScratchPad is the
   one stage file the agent may add to** — after code is written and executed,
   it quotes the actual snippet under a `#### Progress` heading in the section
   that describes the work; when a signed decision's Task or Details explicitly
   asks to resolve a BillBoard conflict, it may also edit `instruct.qmd` and the
   unsigned card rows in `billboard.qmd`, and append corrections to
   `scratchpad.qmd` (never rewriting ScratchPad history), making the smallest
   edit that resolves the listed conflicts; never edit `decisions.qmd`,
   `results.qmd`, `draft.qmd`, `publish.qmd` or `present.qmd`; do not touch
   anything outside the chapter; and finish with a short summary.

   The brief names the global **`numtac-scratchpad`** skill, which defines the
   progress-entry layout, what to quote (the method, not the whole file), and
   the add-only rule. The ScratchPad editor reloads a clean buffer when the
   run ends; a dirty buffer is never clobbered.
4. the shared **NumTac editor writing contract** (`EDITOR_WRITING_CONTRACT`):
   NumTacStudio is a human-machine interface whose stage files are typeset live
   in the Markdown editor, not a raw log dump. It requires finished Markdown
   (headings with blank lines, short paragraphs, lists, tables, fenced code),
   LaTeX math (`$...$`, `$$...$$`) for symbols and equations, backticks for
   identifiers and file names, calm technical prose, and preserving the target
   document's style. The same contract is appended to build, follow-up,
   Agent-at-cursor insertion and chat prompts.

The brief is written to a temporary file and attached with `opencode run --file`.
The subprocess runs with the chapter as its working directory.

## The gate

Pressing **Sign & send** does two things in order:

1. `decision_log::sign_new` writes a new `## Decision … [SIGNED]` block whose
   `parameters` carry `{agent, model, task, timeout_seconds}` and signs it with
   the machine key;
2. `agent_bridge::run` re-verifies that signature before spawning the agent.

The block is written first, so the log always contains the authorisation — even
if the agent then fails to start. The error message names the decision id.

Before any decision is signed or edited, `decision_log` calls
`mandates::validate_sign_transition` / `validate_edit`: values, JSON parameter
keys and (for non-JSON parameters) explicit assignments are compared to active
cards. A `sign_card` proposal is additionally refused when its rows contain a
formula/equation rather than a concrete value (`formulaValue`) or when the
current prose stages carry a blocking conflicting assignment
(`billboardConflict`); symbolic definitions are not conflicts. Before any run or
job spawns, `mandates::validate_execution` checks the decision's values,
parameters and task/argument prose. App-mediated generated insertions
(`agent_bridge::insert`, `insert_live`) are scanned with `validate_prose` before
reaching the buffer; human saves are never blocked. `schema` / comparison rules
live in `mandates.rs` (normalized title/variable keys, numeric-aware value
equivalence, deterministic prose scanner; the blocking card scan reads every
current stage file in full except the append-only ScratchPad, where only each
variable's latest explicit assignment counts).

## BillBoard card agent and conflict scan

Two read-only `opencode` helpers support BillBoard:

- **`agent_bridge::generate_billboard_card`** extracts a draft card from a
  selected passage. It answers one JSON object `{title, rows}` and is told to
  return concrete values only — never formulas, expressions, equations or
  derivations; quantities defined only by a formula are omitted. The returned
  draft opens in the composer, where the same values-only rule is shown inline
  before **Add to BillBoard**.
- **`agent_bridge::scan_code_conflicts`** runs `opencode run --agent plan`
  (read-only, no `--auto`, `NUMTAC_WRITE_ROOTS` removed) over the chapter's
  `code/` files for a card about to be signed. It looks for current effective
  code/configuration that contradicts a card value, ignores comments and dead
  or superseded code, and answers one JSON object
  `{"conflicts":[{"file","line","variable","found","detail"}]}`. A chapter with
  no files under `code/` skips the spawn. Successful results are cached in
  memory by chapter, title, rows and a SHA-256 snapshot of every `code/` file's
  path and bytes, so signing a proposal with unchanged rows and code reuses the
  cached result without another spawn; editing any `code/` file or row
  invalidates it. Agent failure or invalid JSON is refused with
  `codeScanFailed` and never cached; nothing is proposed.

`billboard_check_sign` combines the deterministic prose scan with the code scan
into a `CardConflictReport { title, rows, prose, code, clean, draft }`. When
conflicts exist the app does not create a `sign_card` Decision; instead it
inserts the returned prefilled `## Decision draft` into the ScratchPad
(`Resolve BillBoard conflicts for "<title>"` with the card rows and every
prose/code conflict in Details). The scientist pushes and signs that Decision,
then runs the build agent under it; the build prompt's conflict-resolution
exception lets the agent edit the conflicting code, Instructions, ScratchPad
(append-only correction) or unsigned BillBoard card rows. After the edit a
clean re-scan is enough — there is no backend link between the resolution
Decision and the later card signature.

## What comes back

`agent_bridge` parses the `--format json` event stream (one JSON object per
line) into:

- `toolCalls`: `{tool, status, input, output}` for every tool event;
- `output`: the final assistant text;
- `cost`: the summed `step_finish` cost when the provider reports one;
- `exitCode`, `timedOut`, `durationMs`, `truncated`;
- **outcome** — the LLM's `Outcome:` line/section from its final reply (or
  the whole reply when no marker is present), recorded on the decision as
  `### Outcome <time> [ok]` and exposed as the decision's `outcome` attribute.
  The build prompt asks the agent to begin its final reply with
  `Outcome: <one paragraph>` stating what was actually achieved; the outcome
  also enters the condensed decision table in later briefs.

The dialog shows all of it. The same data is appended to `decisions.qmd` as:

```markdown
### Agent <iso8601> [ok|exit N|timeout|killed]
- decision: <id>
- agent: opencode
- model: default
- task: <one line>
- exit-code: 0
- duration-ms: 4134
- tool-calls: 2
- cost: 0.0000

#### Tool calls

- `read` [completed] /…/results.qmd → Read file …, lines 1-11 …
- `glob` [completed] /…/chapter-01 → /…/plots/velocity-profile.html …

#### Output

~~~text
…the agent's final answer…
~~~
```

## The signed execute queue

The Decisions panel proposes entries unsigned (`propose_entry`), and the row's
**Sign** button appends the signed transition (`decide`). Once a build decision
is `SIGNED` and its signature verifies, it joins the panel's execute queue.

**EXECUTE n** calls `run_agent` for each queued decision in order. Every run
appends a `### Agent …` block with its tool calls and final update; the panel
parses those blocks with `list_executions` and shows them under the row's
**Exec** button. The queue stops on the first failed run, leaving the rest
signed for the next call. Chat, insert and draft decisions are excluded, as
are decisions with a shell command or a job submission.

## Insertion at the cursor

The Instruct and Results live editors have their own entry point: **✦ Agent at
cursor** (⌘⏎) opens a popover, signs a decision for the instruction, and asks
the agent for a snippet instead of a chapter-wide task. The returned snippet is
cleaned, scanned against active BillBoard mandates, and refused with
`mandateConflict` before it reaches the buffer if it explicitly assigns a
conflicting value (same for `insert_live` app-mediated insertions). The ScratchPad has no
such button: its only interactive LLM is the read-only chat. The Decisions
build agent may add a progress snippet to `scratchpad.qmd`, as described above.

- The caret snaps to the end of the current block, so a list item or a paragraph
  is never split.
- The target document is sent with `<!-- NUMTAC_INSERT -->` at that position,
  plus the other prose documents as context and an inventory of `plots/` files.
  `decisions.qmd` and `dashboard.html` are never valid insertion targets.
  The agent is told to use `![caption](plots/<file>){#fig-<id>}` for a figure.
- This run passes **no `--auto`**: the agent can only reply with text, so it
  cannot edit files or call tools. Its answer is cleaned (wrapping fence and
  echoed marker removed) and inserted into the buffer, selected for review.
- The snippet is appended to the log as `### Agent … [insert ok]` with the
  decision id, stage, instruction and the drafted text in full. There is no
  character cap on a cursor insertion. Nothing reaches disk until the scientist
  presses ⌘S.

Errors: `badStage`, `emptyTask`, `emptyInsertion`, `logTampered`, plus the gate
errors above.

The `logTampered` check compares the log before and after the child. App-authored
appends are recorded in-process as a `(before, after)` fingerprint chain, so a
proposal or signature the scientist makes during a live Execute is accepted and
the run continues; any byte sequence not on that chain — the agent rewriting the
file, an external editor — still stops the run.

## Present: master plus one file per slide

The Present panel has two agent runs, both text-only (`--auto` is never passed):

- **Build** (`mode: "present"`) reads `present.qmd` plus the chapter context and
  asks the model for one JSON object: a deck title, a `master` qmd and an array
  of `{title, qmd}` slides. The backend assigns `present-slides-N.qmd` names,
  validates the master's includes, rejects executable code chunks, derives the
  deck template from the master frontmatter and writes every slide as a
  complete standalone document (template + body) under `_site/<chapter>/`. The
  model returns bodies and never writes a file.
- **Render-Full** (`mode: "present-full"`) sends the current master and the
  slide titles back to the model, asks for a corrected master, validates the
  includes, rewrites every slide's frontmatter from the checked template
  (body preserved), then renders a non-embedded copy (`embed-resources: false`)
  with `quarto render --to revealjs --no-execute`. The small HTML, its support
  folder and the plots are served by the loopback preview server at
  `/present/<chapter>/…` and `/plots/<chapter>/…`.

Build and chat runs append `### Agent … [present build …]` / `[present chat …]`
blocks with the decision id and a capped copy of the answer. They are signed
decisions but are excluded from the Decisions execute queue. Render-Full still
needs a signed authorisation for its read-only master check, but it uses an
**unlogged** signature: a render is not a decision, so it writes no entry to
`decisions.qmd`.

## Drafting a surprise or decision

**✦ Ask agent** in the Decisions composer calls `draft_entry`. It signs a
decision authorising the draft, runs the agent without `--auto` (text only) and
returns one cleaned line of at most 240 characters. That line lands in the
composer, **not** in `decisions.qmd`: the scientist edits it and presses
**Sign & add**, which calls `add_entry` and appends the signed block. The
drafting run is logged as `### Agent … [draft surprise|decision ok]`.

## ScratchPad chat (read-only)

The ScratchPad now embeds the OpenCode web UI in a split next to the editor
(see `docs/panels.md`); it does not call `chat_send`. The native chat bridge
described here remains available for tests and a future native surface, and
keeps its read-only guarantees.

`chat_send` signs a read-only decision, then `agent_bridge::chat` starts
OpenCode with `--agent plan` and **never** `--auto`. The `plan` agent denies
`edit` and `browser`, so the model can read and reason but cannot change a
chapter file.

The bridge does not trust the prompt alone:

1. it snapshots every path in the chapter tree (length, mtime, directory
   entries) before the turn;
2. it runs the turn;
3. it snapshots again and aborts with `readOnlyViolation` if anything was
   added, removed or modified — the turn is not appended to the log.

The first turn creates a session titled `NumTacStudio chat — <chapter>` and
records the session id in the log. Later turns pass `--session <id>`, so the
conversation survives a restart; `chat_history` rebuilds the transcript from
`### Chat …` blocks in `decisions.qmd`.

Only `opencode` is accepted for chat (`readOnlyChat` otherwise). The native chat
bridge cannot write. The shared OpenCode pane uses a separate proxy profile,
described next.

### The shared pane proxy

The embedded web UI talks to the same `opencode service` through a loopback
proxy, not through the native bridge. It is not a `--auto` child and not a
sandbox: it is the real OpenCode server, constrained by a session permission
ruleset.

- **`read` profile** — `plan` agent, all edit/write/shell/browser tools denied;
  `shell_run` is allowed and audited by the MCP server, in the read and the
  stage-write profile alike: a ScratchPad session must be able to run a
  command. It is a real shell, so it can also write a file the profile's file
  rules would refuse; the per-call log under `~/.local/state/oc-shell/` is the
  control, not the profile.
- **`stage-write` profile** — `build` agent, `edit`/`write` allowed only for
  `scratchpad.qmd`, `results.qmd`, `draft.qmd`, `publish.qmd` and
  `present.qmd`, plus `dashboard.html` and everything inside `code/`, `data/`
  and `plots/`; `instruct.qmd`, `decisions.qmd`, new chapter-root files, shell,
  terminal, subagent and browser denied. A new file at the chapter root is
  refused because it would break the closed schema.

The proxy keeps a session-to-profile map, so a web UI agent switch or session
patch cannot escape the profile. It also blocks the experimental file writer
and persistent terminal endpoints and forces permission replies to `reject`.
Direct writes bypass the signed-decision path, so the pane's watcher appends
one unsigned `### Agent … [web edit]` block per external change: stage,
session, line counts, first changed line, and a capped excerpt. The changed
region is also scanned against active BillBoard mandates; conflicting explicit
assignments surface a **BillBoard conflict** banner immediately (a hard
pre-write block awaits a gated write tool and is out of scope). The block is
not a decision; Decisions remains the only signed, append-only surface.

## Non-interactive tool use needs `--auto`

A plain `opencode run` **rejects every tool call** in a non-interactive session
("cannot ask the user for permission"). Without `--auto` the agent can only
talk. The chapter-wide run therefore always passes `--auto`, which is why the
decision gate and the audit log matter: the agent acts without a per-call
prompt. Insertion and drafting are text-only and run without `--auto`.

## Guard rails

- Only `opencode` and `claude` may be started (`ALLOWED_AGENTS`).
- The child runs with a cleared environment, null stdin, a 15-minute default
  timeout and 64 KiB caps per stream.
- The agent is told never to touch `decisions.qmd`, and the bridge enforces it
  differently: it snapshots the log before the run and refuses to append if a
  single byte changed. A rewrite cannot hide behind the app's own append.
- Each run is recorded with its decision id, so a log block can always be traced
  back to the signed block that authorised it.

## Honest limitations

- **No OS sandbox.** `--auto` plus an ordinary subprocess means the agent has
  the user's full privileges. The working directory and the prompt are
  instructions, not confinement. A `sandbox-exec` profile or a container is the
  phase 6 answer; nothing here should be described as a sandbox.
- **The agent inherits the user's opencode configuration** — providers, models,
  global `AGENTS.md` and skills. That is what makes it useful, but it also means
  a skill that talks to a cluster is available to it. The chapter brief is the
  task; the decision block is the authorisation.
- **Tool output is summarised** to one line (200 characters) in the log. Inputs
  are summarised to 160 characters. The agent's final answer is stored in full.
  The full event stream is not persisted.
- `NUMTAC_WRITE_ROOTS` is exported for future confinement; today it is advisory.
