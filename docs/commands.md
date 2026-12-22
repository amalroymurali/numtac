# Tauri command contracts

Every command is declared in `src-tauri/src/commands.rs` and wrapped in
`src/lib/api.ts`. Errors are returned as `AppError { code, message }` and thrown
as plain objects by `invoke`, so the frontend narrows them with `isAppError` /
`describeError`.

## `open_study`

Validates a study root and returns its chapter index. Read-only.

```ts
openStudy(path: string): Promise<StudyIndex>
```

| Field | Type | Notes |
| ----- | ---- | ----- |
| `root` | string | canonicalised absolute path |
| `name` | string | last path component |
| `chapters` | `ChapterEntry[]` | sorted by `ordinal`, then `id` |
| `warnings` | `string[]` | non-fatal observations about the root (plain files are ignored silently; only a real problem is reported) |
| `scannedAtMs` | number | Unix epoch milliseconds of the scan |

`ChapterEntry`: `{ id, ordinal, path, title, status }`, where `status` is
`{state:'valid'}` or `{state:'invalid', violations: Violation[]}` — see
`docs/schema.md`.

Errors: `notFound`, `notADirectory`, `io`.

## `create_chapter`

Creates a new chapter folder under the open study root with the closed-schema
scaffold: the eight stage files (`instruct.qmd`, `decisions.qmd`,
`scratchpad.qmd`, `results.qmd`, `draft.qmd`, `publish.qmd`, `present.qmd`,
`dashboard.html`), an empty optional `billboard.qmd`, and the three folders
(`code/`, `data/`, `plots/`). Exposed as **File → New Chapter…** (`⌘N`).

```ts
createChapter(root: string, folder: string | null, title: string | null): Promise<ChapterEntry>
```

`folder` defaults to the next free `chapter-NN` (highest existing trailing
number + 1); it must be a single non-hidden folder name and must not already
exist. `title` defaults to the folder name and becomes the `title:` in
`instruct.qmd`. On any failure the new folder is removed. Returns the fresh
`ChapterEntry` from a new index scan.

Errors: `notFound`, `notADirectory`, `badChapterName`, `chapterExists`,
`invalidChapter`, `io`.

## `read_stage_file`

Reads one of the seven text stage files verbatim. Read-only; the file name comes from
the closed schema, never from the caller.

```ts
readStageFile(chapterPath: string, stage: string): Promise<StageFile>
```

`StageFile`: `{ path, stage, text, bytes, modifiedAtMs, fingerprint }`.

Errors: `unknownStage`, `notADirectory`, `notFound`, `wrongType`, `notUtf8`,
`io`. Non-UTF-8 files are refused rather than lossily converted, so a later
lossless save can never corrupt bytes.

## `edit_decision`

Replaces a decision's text. The old block is deleted and one fresh, unsigned
`PROPOSED` block with the same id is appended, in a single atomic write — the
frontend shows it as an edit of the same row.

```ts
editDecision(
  chapterPath: string,
  id: string,
  action: string,
  parameters: string,
  what: string,
  why: string,
): Promise<Decision>
```

A block carries a `### What` section (the one line the panel lists) and a
`### Why` section (the reasoning, shown only in the viewer). Both enter the
signature under the `v2` canonical form; blocks signed before that keep
verifying under the v1 forms.

**Execution is the only lock for ordinary decisions.** A decision can be
edited whatever its current answer is — proposed, signed, rejected, postponed
or deferred — and editing a signed one drops its signature, so the log never
keeps a signature over text it no longer covers and the decision must be signed
again. `id`, `kind` and the creation time of the block are not editable.
BillBoard lifecycle decisions (`sign_card`, `retire_card`) are immutable:
editing them is refused with `mandateDecisionLocked`, and a fresh proposal must
come from BillBoard. Editing an ordinary decision whose new values or
parameters conflict with an active signed BillBoard card is refused with
`mandateConflict`.

Errors: `unknownDecision`, `executedDecision` (an execution record exists),
`mandateDecisionLocked`, `mandateConflict`, `emptyAction`, `logChanged` (the
log moved while the edit was being typed), `invalidChapter`, plus the write
errors of `decisions.qmd`.

## BillBoard commands

BillBoard stores cards in the optional chapter-root file `billboard.qmd` and
resolves their signing state against the append-only Decision log. All commands
validate the chapter schema and write `billboard.qmd` atomically through a
scratch file in `code/`. The canvas never invokes raw file writes.

```ts
billboardRead(chapterPath): Promise<BillboardView>
billboardAddCard(chapterPath, section, title, rows, source?): Promise<BillboardView>
billboardUpdateCard(chapterPath, title, rows, revise, newTitle?): Promise<BillboardView>
billboardRemoveCard(chapterPath, title): Promise<BillboardView>
billboardRestoreCard(chapterPath, title): Promise<BillboardView>
billboardMoveCard(chapterPath, title, section, index): Promise<BillboardView>
billboardMoveSection(chapterPath, title, index): Promise<BillboardView>
billboardCheckSign(chapterPath, title): Promise<CardConflictReport>
billboardProposeSign(chapterPath, title): Promise<CardProposalResult>
billboardProposeRetire(chapterPath, title): Promise<CardRetireResult>
billboardGenerateCard(chapterPath, stage, selection, before, after): Promise<CardDraft>
billboardMandates(chapterPath): Promise<CardMandate[]>
```

`BillboardView`: `{ exists, sections, parseErrors }`. Each section is
`{ title, cards, synthetic }`; each card is `{ title, section, rows, source,
state, mandate, proposal, parseError, valueErrors, missing }`. `valueErrors`
lists rows whose value is a formula/equation rather than a concrete value. A
missing active mandate is synthesised in the top `Signed mandates not on board`
section (`synthetic: true`, `state: "missing"`), so it stays visible and
restorable.

- `billboardAddCard` requires a non-empty title and at least one complete row;
  duplicate normalized titles are refused (`duplicateCardTitle`), malformed
  card blocks are reported per card and preserved on write. Values are
  **values only**: formulas, expressions, equations and derivations are refused
  with `formulaValue`; a short parenthetical note is allowed.
- `billboardUpdateCard` always writes the file rows and applies the same
  values-only validation. Editing a card with an active mandate requires
  `revise: true` (otherwise `cardSigned`); an active mandate's title is locked
  as its identity. `newTitle` renames an unsigned card only. It never changes
  the mandate itself.
- `billboardRemoveCard` is refused while an active mandate exists
  (`cardMandated`); drafts, retired cards and stale/orphan file cards can be
  removed.
- `billboardRestoreCard` writes signed mandate rows back into the card, or
  recreates it in a `Recovered` section.
- `billboardMoveCard` / `billboardMoveSection` change display layout only and
  never touch signatures.
- `billboardCheckSign` is the preflight conflict scan for a card. It returns
  `CardConflictReport { title, rows, prose, code, clean, draft }`: `prose`
  lists deterministic conflicting assignments in the current stage files
  (Instruct, Results, Draft, Publish, Present in full; for the append-only
  ScratchPad only each variable's latest explicit assignment counts so
  superseded history never blocks); `code` lists semantic conflicts found by a
  read-only `plan` agent scanning `code/` for effective values that contradict
  the card. Symbolic definitions are not prose conflicts. When `clean` is
  false, `draft` is a prefilled `## Decision draft` (`Resolve BillBoard
  conflicts for "<card>"`) for the ScratchPad. Successful code-scan results
  are cached in memory keyed by chapter, title, rows and a SHA-256 snapshot of
  every `code/` file's path and bytes; unchanged rows and code reuse the cached
  result, while any code or row change invalidates it. Errors and timeouts are
  not cached.
- `billboardProposeSign` creates an unsigned `sign_card` Decision carrying the
  card title in `parameters.card` and the ordered rows in `### Values`. It
  refuses formula values (`formulaValue`), conflicts with other active cards
  (`mandateConflict`), an already identical signed card (`cardAlreadySigned`),
  and prose conflicts (`billboardConflict`); callers run `billboardCheckSign`
  first so code conflicts also block and the resolution draft is offered. A
  clean re-scan after the resolving edit is all that is required.
- `billboardProposeRetire` creates an unsigned `retire_card` Decision for an
  active mandate (`noMandate` otherwise).
- `billboardGenerateCard` runs the local read-only card agent on the selection
  and surrounding context; it returns a draft `{ title, rows, source }` for the
  composer and writes nothing. The prompt requires concrete values only and
  omits formula-only definitions; the composer flags any formula row inline.
- `billboardMandates` returns active signed mandates for tests and other
  commands.

Errors: `notADirectory`, `invalidChapter`, `io`, `emptyTitle`, `emptyRow`,
`emptyCard`, `formulaValue`, `duplicateCardTitle`, `unknownCard`,
`malformedCard`, `unknownSection`, `cardSigned`, `cardMandated`, `noMandate`,
`mandateConflict`, `cardAlreadySigned`, `cardChanged`, `badCardProposal`,
`billboardConflict`, `codeScanFailed`, `emptySelection`, `emptyCardDraft`,
`badCardDraft`, `cardAgentError`.

## `audit_web_edit`

Appends one unsigned `### Agent … [web edit]` block to `decisions.qmd` for a
direct write the shared OpenCode pane made to a prose stage file. Not a
decision: nothing is signed, and the block is not deletable as one.

```ts
auditWebEdit(
  chapterPath: string,
  stage: string,
  session: string,
  before: string,
  after: string,
): Promise<WebEditAudit>
```

`WebEditAudit`: `{ block, fingerprint, conflicts }` — the block as written, the
fingerprint of `decisions.qmd` after the append, and explicit conflicting
assignments found in the changed region against active signed BillBoard cards
(`{ file, line, card, variable, mandated, found }[]`; the UI turns the first
into a conflict banner).

The block names the stage, the session, `+N −M` lines over a line diff, the
first changed line, both file fingerprints, and a `#### Changed lines` excerpt
capped at 20 lines or 1 200 characters.

Errors: `badStage` (anything outside `scratchpad`, `results`, `draft`,
`publish`, `present`), `badSession` (an unattributed edit), `noChange` (the two
texts are identical), `invalidChapter` (the chapter violates the closed
schema), plus the append errors of `decisions.qmd`.

## `save_stage_file`

Writes one stage file byte for byte. This is the **only** way a `.qmd` file is
modified.

```ts
saveStageFile(chapterPath, stage, text, expectedFingerprint): Promise<SaveOutcome>
```

`SaveOutcome`: `{ file: StageFile, provenance: ProvenanceReport | null }`. The
report is present when the saved stage is `results`: the backend re-validates
figure provenance on the bytes it just wrote (Instruction Set §1.3).

Enforced in the backend:

| Rule | Error |
| ---- | ----- |
| only the seven text stage names can be written | `unknownStage` |
| `decisions.qmd` is append-only | `appendOnly` |
| the chapter must still match the closed schema | `invalidChapter` |
| the fingerprint must match what was read | `conflict` |
| the bytes read back must equal the bytes written | `verifyFailed` |

The write goes to a scratch file inside `code/` and is renamed over the target,
so the chapter root never holds an entry outside the schema and a partial write
is never observable.

## `add_entry`

Signs and appends a user-authored surprise or decision in one step.

```ts
addEntry(chapterPath, kind, text): Promise<Decision>
```

`kind` is `surprise` or `decision`. The block is signed with the machine key
and appended to `decisions.qmd`; nothing unsigned can enter the log. The
Decisions panel uses `propose_entry` instead so the scientist can review the
entry before signing it.

Errors: `unknownKind`, `emptyAction`, `invalidChapter`, `io`.

## `propose_entry`

Appends an **unsigned** `PROPOSED` block. This is the normal Decisions-panel
flow: enter or draft, add the proposal, then sign it with `decide`.

```ts
proposeEntry(chapterPath, kind, text): Promise<Decision>
```

`kind` is `surprise` or `decision`. The returned block has an id, status
`PROPOSED` and no signature; `verified` is false. `decide(chapterPath, id,
'SIGNED')` appends the signed transition and makes it eligible for the execute
queue.

Errors: `unknownKind`, `emptyAction`, `invalidChapter`, `io`.

## `delete_entry`

Deletes an **unsigned** proposal. This is the one narrow exception to the
append-only log: a `PROPOSED` block with no signature and no execution record
is removed, and every other byte of `decisions.qmd` is preserved. Once the
scientist signs the row, the transition is part of the audit trail and the
entry can no longer be deleted; an executed entry is likewise protected.

```ts
deleteEntry(chapterPath, decisionId): Promise<Decision>
```

The rewrite goes through a scratch file in `code/` and is renamed over the log,
so a partial write is never observable. The file is re-read before the rename;
if another writer changed it, the call fails with `logChanged` and nothing is
removed.

Errors: `unknownDecision`, `signedDecision`, `executedDecision`, `logChanged`,
`invalidChapter`, `notFound`, `notUtf8`, `io`.

## `draft_entry`

Asks the agent for a one-line entry draft; nothing is signed until the user
presses **Add proposal** and signs the row.

```ts
draftEntry(chapterPath, kind, instruction, agent?, model?): Promise<AgentDraft>
```

`AgentDraft`: `{ decision, run, text }`. The drafting run itself is authorised
by a signed decision and logged, but `text` only reaches the composer.

Errors: `unknownKind`, `emptyTask`, `notSigned`, `badSignature`, `spawn`,
`emptyDraft`, `logTampered`.

## `decide`

Appends a signed status transition for a decision. Never rewrites history: the
previous blocks stay, and the table shows the latest one per id.

```ts
decide(chapterPath, decisionId, status): Promise<Decision>
```

`status` is one of `SIGNED`, `REJECTED`, `DEFERRED`, `POSTPONED` (case
insensitive). `DEFERRED` is kept for existing logs; the Decisions panel exposes
Sign / Reject / Postpone. The backend signs
`numtacstudio/decision/v1` over id, action, parameters, status, signed-by and
signed-at with HMAC-SHA256 and stores the hex signature in the new block.

Signing is gated by active BillBoard mandates: an ordinary decision whose
`### Values` rows or JSON parameters conflict with a signed card is refused
with `mandateConflict`; a `sign_card` proposal whose card was edited, renamed
or deleted after proposing is refused with `cardChanged`; its rows must be
values only (`formulaValue`) and free of current prose conflicts
(`billboardConflict`); a `retire_card` proposal needs an active mandate. A
refused signing appends nothing. The Decisions panel runs `billboard_check_sign`
before `decide` for `sign_card`, so a semantic code conflict also blocks the
click and opens the prefilled ScratchPad resolution draft.

Errors: `unknownStatus`, `unknownDecision`, `mandateConflict`, `cardChanged`,
`badCardProposal`, `emptyCard`, `formulaValue`, `billboardConflict`,
`cardAlreadySigned`, `invalidChapter`, `notFound`, `io`.

## `run_decision`

Runs a signed decision's command inside its chapter and appends the result to
`decisions.qmd`.

```ts
runDecision(chapterPath, decisionId): Promise<RunRecord>
```

`RunRecord`: `{ decisionId, command, exitCode, timedOut, durationMs, stdout,
stderr, truncated, sandbox }`.

The decision's `parameters` must be JSON:
`{"command": "bash", "args": ["code/run.sh"], "timeout_seconds": 30}`. Only bare
names from `bash, sh, zsh, python3, Rscript, quarto` are accepted; an absolute
path is refused. The child runs with the chapter as cwd, a cleared environment,
null stdin, 64 KiB output caps and a kill on timeout.

Every run (command, agent, agent queue, SSH submit/status and Present runs)
also calls the execution gate before spawning: active signed BillBoard cards
reject conflicting `### Values` / parameter keys and explicit conflicting
assignments in the task or arguments with `mandateConflict`.

Errors: `notSigned`, `badSignature`, `badParameters`, `commandNotAllowed`,
`mandateConflict`, `unknownDecision`, `spawn`, `io`.

## `run_agent`

Hands an already-signed decision to the local coding agent.

```ts
runAgent(chapterPath, decisionId, task?): Promise<AgentRun>
```

`AgentRun`: `{ decisionId, agent, model, task, exitCode, timedOut, durationMs,
toolCalls, output, stderr, cost, truncated }`, where each tool call is
`{ tool, status, input, output }`.

The decision must be `SIGNED` and its signature must verify. The agent is
`opencode` or `claude`, taken from `parameters.agent` (default `opencode`); an
optional `parameters.model` is passed as `--model`. `task` overrides
`parameters.task`, which overrides the decision's `action`.

The chapter's prose documents are attached as one brief, the child runs with the
chapter as cwd, and the run is appended to `decisions.qmd`. The Decisions
panel's **EXECUTE** queue uses `start_agent_queue` below; this blocking command
remains for callers that only need the final record.

Errors: `notADecision`, `notSigned`, `badSignature`, `agentNotAllowed`,
`emptyTask`, `spawn`, `logTampered`, `io`.

## `start_agent_queue`

Starts the live Execute console for a list of signed build decisions.

```ts
startAgentQueue(chapterPath, decisionIds): Promise<AgentRunView>
```

The command validates every id up front, then starts a background thread and
returns the first snapshot immediately. Each decision is run with `opencode run
--format json --thinking --auto`, so the model's reasoning, tool calls, text and
stderr stream into `AgentRunView` while it works. Execution is sequential and
continues after a per-decision failure: the console marks each queue item
`done` or `failed`, the successful decisions are logged, and the failed ones
stay queued for a retry. The run finishes as `failed` with a summary such as
`1 decision(s) failed`. Cancellation and the log-tamper guard stop the queue.
There is **no default time limit**: a post-processing run may take as long as it
needs, and **Stop** kills the child. A decision that explicitly sets
`parameters.timeout_seconds` still gets that deadline; the console reports it as
`timeoutMs`. A run that exits non-zero or emits an `error` event sets `error` to
the model's message (for example `Model unavailable: …`) and adds an `error`
activity row, an error conversation turn and a visible banner.

Errors: `emptyQueue`, `unknownDecision`, `notSigned`, `agentBusy`, `agentState`,
`io`.

## `agent_run_view`

Polls the live Execute run for one chapter.

```ts
agentRunView(chapterPath): Promise<AgentRunView>
```

`AgentRunView`: `{ chapterPath, status, phase, sessionId, startedAtMs,
elapsedMs, timeoutMs, events, reasoning, text, stderr, toolCalls, turns, queue,
brief, queueTotal, queueDone, currentDecision, currentTask, model, cost, error,
warning, canCancel }`. `timeoutMs` is `null` unless the current decision set an
explicit `parameters.timeout_seconds`. `queue` is the list of signed decisions with `pending`,
`running`, `done`, `failed` or `cancelled`; `turns` is the conversation;
`brief` is the list of `{ file, bytes }` chapter documents embedded in the
build prompt (`instruct.qmd`, `decisions.qmd`, … but not `dashboard.html`,
which is served separately). An unknown chapter returns `status: "idle"`.

## `cancel_agent_run`

Stops the active Execute queue or build chat.

```ts
cancelAgentRun(chapterPath): Promise<boolean>
```

The cancel flag is checked every 100 ms by the streaming reader, which kills the
`opencode` child. The command waits up to three seconds for the run to reach
`cancelled`.

## `agent_chat`

Signs a follow-up message and sends it to the build agent's session.

```ts
agentChat(chapterPath, message): Promise<AgentRunView>
```

The decision is signed with `mode: "agent-chat"` and appended first; the
follow-up runs in the same OpenCode session with `--session` and `--auto`, so the
agent keeps the chapter context and may still write inside `code/`, `data/`,
`plots/` and `dashboard.html`. The reply is appended as `### Agent … [chat ok]`
and appears in the console's conversation. `agent-chat` decisions are excluded
from the Execute queue. Errors: `emptyMessage`, `noAgentSession`, `agentBusy`,
`notSigned`, `badSignature`, `spawn`, `logTampered`, `io`.

## `dispatch_agent`

One click from the **Build agent…** dialog in the Decisions panel: sign a
decision for the task, then run the agent on it.

```ts
dispatchAgent(chapterPath, task, agent?, model?): Promise<AgentDispatch>
```

`AgentDispatch`: `{ decision, run }`. The signed block is appended before the
agent starts, so it exists even when the run fails.

Errors: `emptyTask`, plus every `run_agent` error (prefixed with the decision
id).

## `chat_send`

Runs one **read-only** chat turn in the ScratchPad.

```ts
chatSend(chapterPath, message, sessionId?, model?): Promise<ChatReply>
```

`ChatReply`: `{ decision, run, sessionId }`. The decision is signed with
`mode: "chat-readonly"` and `read_only: true`; the backend then runs OpenCode's
`plan` agent (never `--auto`) with the chapter as cwd. The first turn creates a
session; later turns continue it by `sessionId`.

The chapter tree is snapshotted before and after the turn. If any path was
added, removed or modified, the command fails with `readOnlyViolation` and the
turn is not logged.

Errors: `emptyMessage`, `readOnlyChat`, `readOnlyViolation`, `notSigned`,
`badSignature`, `spawn`, `noSession`, `logTampered`, `io`.

## `chat_history`

Rebuilds the ScratchPad transcript from `### Chat …` blocks in
`decisions.qmd`.

```ts
chatHistory(chapterPath): Promise<ChatHistory>
```

`ChatHistory`: `{ sessionId, turns }`, where each turn is
`{ decisionId, sessionId, timestamp, user, reply, toolCalls, status, exitCode,
durationMs, cost }`. Read-only: it never writes the log.

The native chat panel is no longer mounted in the ScratchPad; the panel now
embeds the OpenCode web UI. These two commands remain for the read-only bridge
tests and a future native surface.

## `opencode_chat_url`

Opens (or creates) the OpenCode chat shown in the shared OpenCode pane.

```ts
opencodeChatUrl(title, directory?, fresh?, profile?): Promise<OpenCodeChat>
```

`profile` is `'read'` (default) or `'stage-write'`. `OpenCodeChat`:
`{ url, sessionId, title }`. `url` is the proxy URL that opens the session
directly in the embedded web UI. The backend starts the loopback proxy on first
use, seeds `opencode.global.dat:server` in the proxied HTML, and records the
session's profile so the proxy can rewrite later agent switches and session
patches.

- `read` uses the `plan` agent and a ruleset that denies `edit`, `write`,
  `shell`, `bash`, `execute`, `terminal`, `task`, `subagent` and `browser`. The
  global `shell` MCP server (`shell_run`) is deliberately not denied: it is the
  audited escape hatch for cluster inspection, and every call is logged under
  `~/.local/state/oc-shell/` with capped returned text.
- `stage-write` uses the `build` agent and a ruleset that allows `edit` and
  `write` only for `scratchpad.qmd`, `results.qmd`, `draft.qmd`, `publish.qmd`
  and `present.qmd`. Everything else is denied: `instruct.qmd`,
  `decisions.qmd`, new chapter-root files, shell, terminal, subagent and
  browser. The experimental file writer stays blocked for both profiles, and
  permission replies are always rewritten to `reject`. The web UI's own
  interactive terminal is user-controlled: its persistent-PTY HTTP endpoints
  and WebSocket are proxied, while the agent's `terminal` tool permission stays
  denied.

The shared pane passes the chapter directory as `directory`, so the agent reads
the chapter with ordinary relative paths. With `fresh: true` it always creates
a new session; otherwise it reuses the session whose title matches exactly. The
pane title is `Studio · <study> · <chapter>`; the earlier `ScratchPad · …` title
is no longer used. On the first prompt of each session the proxy prepends the
shared NumTac editor writing contract to the prompt text so the agent knows the
stage files are typeset live in the scientist's Markdown editor.

Errors: `opencodeWeb` (service discovery, proxy bind, session creation),
`badProfile` (unknown profile).

## `opencode_last_reply`

Reads the newest assistant text from one OpenCode chat.

```ts
opencodeLastReply(sessionId): Promise<OpenCodeReply | null>
```

`OpenCodeReply`: `{ sessionId, title, text }`; `null` when the session has no
assistant text yet. Used by **Add to ScratchPad** and **Make decision**. It
never writes a file and never appends to `decisions.qmd`.

Errors: `opencodeWeb`.

## `agent_insert`

Asks the agent for a Markdown snippet at the cursor; touches no file.

```ts
agentInsert(chapterPath, stage, instruction, document, agent?, model?): Promise<AgentInsert>
```

`AgentInsert`: `{ decision, run, insertion }`. `document` is the stage text with
`<!-- NUMTAC_INSERT -->` at the insertion point; the other five documents are
added as context by the backend. The stage must be one of `instruct`, `results`,
`draft`, `publish`, `present` — never `scratchpad`, `decisions` or `dashboard`.
The ScratchPad editor is not an agent-insert target.

The decision is signed and appended first. The agent runs without `--auto`, so it
can only answer with text. The reply is cleaned and returned in full — there is
no character cap on a cursor insertion — and the caller inserts it into the
buffer; the scientist saves.

Errors: `badStage`, `emptyTask`, `emptyInsertion`, `notSigned`, `badSignature`,
`agentNotAllowed`, `spawn`, `logTampered`.

## `build_present`

Turns `present.qmd` into a generated slide deck and streams the run into the
Present console.

```ts
buildPresent(chapterPath): Promise<PresentBuild>
```

`PresentBuild`: `{ decision, run, deck }`, where `deck` is `{ title, master,
masterPath, slides, builtAtMs, full }` and each slide is `{ file, title, qmd }`.
The command signs a decision with `mode: "present"`, creates a read-only
OpenCode session at the chapter directory, subscribes to `/api/event` before
sending the prompt, and validates the returned JSON. The session runs the
`plan` agent with edit, write, shell, `shell_run`, webfetch and websearch
denied; the model returns the deck as text and never writes a file. It writes:

```
<study>/_site/<chapter>/present-master.qmd
<study>/_site/<chapter>/present-manifest.json
```

`present-master.qmd` is ONE complete presentation qmd: the master frontmatter,
title/section slides and every slide body inline (the app replaces the model's
`{{< include present-slides-N.qmd >}}` placeholders with the slide bodies).
No slide source files are written. After writing, build renders the full deck
and every slide preview with Quarto (no extra model call).

The session is archived so it stays out of the normal OpenCode session list.
The live phases, reasoning, tool calls and text are read with `present_run`;
the run view's `sessionId` is the session that `present_chat` continues. The
chapter root is never touched. Executable code chunks and nested
`{{< include >}}` shortcodes in a slide are rejected. A missing, duplicate or
non-slide include in the master falls back to a deterministic master.

The slide template is the master's frontmatter — format/theme, CSS, fonts,
logo, footer, `include-in-*`, slide number and every other reveal.js option —
with only the title-slide keys (`title`, `subtitle`, `author`, `institute`,
`date`) removed and `embed-resources: false` forced. The model returns slide
bodies; any YAML in its `qmd` is replaced. Template assets for the CERFACS
2560x1440 profile are copied into `_site/<chapter>/` as real files, and
external CSS `@import`s are copied alongside (never symlinks outside the site).

Errors: `emptyPresent`, `badPresent`, `presentTooLarge`, `presentBusy`,
`presentTimeout`, `presentApi`, `cancelled`, `logTampered`, `io`.

## `load_present`

Reads the last generated deck without calling the model.

```ts
loadPresent(chapterPath): Promise<PresentDeck | null>
```

Returns `null` when `_site/<chapter>/present-manifest.json` does not exist.
`deck.full` is set when a previous Render-Full produced
`present-master.html`. Each slide's `qmd` is its extracted standalone document
(template + section from the single master). A legacy deck whose master used
includes + slide files is migrated on load.

Errors: `badPresent`, `io`.

## `load_present_source` / `save_present_source`

Loads and saves the generated qmd files exposed in the Present editor's Source
tab.

```ts
loadPresentSource(chapterPath): Promise<PresentSource | null>
savePresentSource(chapterPath, id, text): Promise<PresentDeck>
```

`PresentSource`: `{ master, template, files }` where each file is
`{ id, title, kind, slide, qmd }`. `id` is `master`, `title`,
`slide:<file>` or `section:<index>`. Saving a slide/section view writes only
its body back into that section of the single master; `title` updates the
title-slide frontmatter keys; `master` replaces the whole qmd. The manifest is
re-synced (titles/order, render toggles preserved) and cached renders become
stale by fingerprint/timestamp.

Errors: `noPresent`, `badMaster`, `badSlide`, `badSource`, `io`.

## `render_present_slide`

Renders one generated slide with Quarto for the real slide preview.

```ts
renderPresentSlide(chapterPath, slideIndex): Promise<PresentSlidePreview>
```

`PresentSlidePreview`: `{ url, builtAtMs }`. The command extracts slide N's
section from the single `present-master.qmd`, prepends the master template
(title-slide keys removed, `embed-resources: false`), writes a temporary
`present-render-slide-N.qmd` and renders `present-preview-N.html`. This is the
slide exactly as it appears in the full deck. The Reveal.js libraries live in
`present-render-slide-N_files/` while plots are served from
`/plots/<chapter>/…`; compiled theme CSS (`default.css`) and theme fonts are
synced into the site after rendering. The result is cached per slide by a
SHA-256 of the deck template and the extracted slide qmd; a cache hit returns
the existing URL.

Rendering is explicit: selecting a slide never calls this command. The deck
payload carries each slide's `preview` (`{ url, builtAtMs, stale, embedded }`)
so the app opens the last render, marks it stale when the fingerprint no longer
matches the slide or master, and shows a **Render slide** button. `embedded` is
true for renders from the old self-contained format (no support folder); those
URLs are not opened because a 26 MB HTML document would freeze the preview.
Rendering a slide is not a decision entry.

Errors: `noPresent`, `badSlide`, `presentRender`, `presentPreview`, `io`.

## `set_present_slide_render`

Includes or excludes one slide from Render-Full.

```ts
setPresentSlideRender(chapterPath, slideFile, render): Promise<PresentDeck>
```

The toggle is stored in `present-manifest.json` and survives a rebuild when the
slide file survives; new slides start enabled. The reloaded deck is returned so
the Full deck `stale` marker reflects the new selection. Render-Full refuses to
run when every slide is disabled.

Errors: `noPresent`, `badSlide`, `badPresent`, `io`.

## `present_run`

Reads the in-memory Present console state for one chapter.

```ts
presentRun(chapterPath): Promise<PresentRunView>
```

`PresentRunView`: `{ chapterPath, status, phase, sessionId, startedAtMs,
elapsedMs, events, reasoning, text, toolCalls, turns, deck, error, warning,
canCancel }`. `status` is `idle`, `running`, `done`, `failed` or `cancelled`.
The frontend polls it every 350 ms while the console is open or a run is
active. The state is per app process and per chapter; the deck on disk remains
the source of truth, so `load_present` is still used on a fresh start.

## `cancel_present_run`

Stops the active Present build, master check, chat or Quarto render.

```ts
cancelPresentRun(chapterPath): Promise<boolean>
```

Returns `false` when there is no running run. The command sets the cancel flag,
calls `POST /api/session/<id>/interrupt`, and gives the event stream a short
grace period to deliver `session.execution.interrupted`. During Render-Full the
Quarto child is killed. A cancelled build still leaves its signed decision and
a `[present build cancelled]` block in `decisions.qmd`.

## `present_chat`

Sends a follow-up message to the Present build session.

```ts
presentChat(chapterPath, message): Promise<PresentChat>
```

`PresentChat`: `{ decision, run, reply, deck, warning }`. The command signs a
decision with `mode: "present-chat"` and continues the session created by the
last build (or creates a new one with the current deck and `present.qmd` when
the app has restarted). If the model returns a JSON object, the deck is
validated and rewritten and `deck` is set; otherwise `reply` is prose and
`deck` is `null`. `warning` explains a JSON answer that was not a usable deck.
`present-chat` decisions are excluded from the Decisions execute queue.

Errors: `noPresent`, `emptyMessage`, `badPresent`, `presentTooLarge`,
`presentBusy`, `presentTimeout`, `presentApi`, `cancelled`, `logTampered`,
`io`.

## `render_present_full`

Checks the master with the model, then renders the real Reveal.js deck.

```ts
renderPresentFull(chapterPath): Promise<PresentFull>
```

`PresentFull`: `{ decision, run, url, builtAtMs, warning }`. The command signs
an **unlogged** decision with `mode: "present-full"` — enough to authorise the
read-only master check, but deliberately not appended to `decisions.qmd`, so a
render never appears in the Decisions panel. It asks the model to review
`present-master.qmd` through the same streaming session and validates the
single-qmd master: the model must preserve every frontmatter value verbatim
(a blanked `title`/`subtitle`/`author`/`institute`/`date` is restored from the
previous master), must not use includes, and must keep every slide. It writes
`present-render.qmd` with the disabled slide sections removed (title and
section slides stay) and `embed-resources: false` forced, and runs:

```sh
quarto render present-render.qmd --to revealjs --no-execute --output present-master.html
```

Forcing `embed-resources: false` is the difference between a ~50 KB deck plus a
served support folder and a 98 MB single HTML file that WebKit re-parses on
every load. The Reveal.js libraries live in `present-render_files/` and the
plots are fetched from `/plots/<chapter>/…`; both are served by the loopback
preview server. The full-deck HTML also gets a small `postMessage` bridge so the
app can call `Reveal.slide(...)` on the already-loaded document; if a manual or
agent render removed the bridge, the preview server injects it while serving.

`--no-execute` is mandatory. The HTML is served at
`/present/<chapter>/present-master.html` by the loopback preview server, so the
frontend can embed it in an iframe. After the render, the compiled
`quarto-*.css` is copied to `default.css` and the theme fonts to `fonts/` so the
theme links resolve. If the model's master check fails, times out
or returns an unusable master, the previous master is rendered and `warning`
explains why. The master check and the Quarto phase both appear in the console
and can be stopped. `present-full.json` records the selection used, so the Full
deck entry can show a stale marker when the toggles change afterwards. A full
deck without a `present-render_files/` support folder is from the old embedded
format and is always reported stale; the app will not load it, so an old
100 MB HTML cannot block the window.

Before rendering, the command writes a generated
`_site/<chapter>/_quarto.yml` that makes the generated folder its own Quarto
project (`output-dir: .`, render only `present-master.qmd`). Without it, a
study-root `_quarto.yml` that renders `chapter*/*.qmd` scans the chapter's
`decisions.qmd` and fails on an `{{< include >}}` in a logged deck.

Errors: `noPresent`, `presentRender`, `presentTimeout`, `presentApi`,
`cancelled`, `notSigned`, `badSignature`, `logTampered`, `io`.

## `submit_job`

Submits a signed decision's script over SSH and logs the Slurm job id.

```ts
submitJob(chapterPath, decisionId): Promise<JobSubmission>
```

`parameters` must be JSON with `host`, `remote_dir`, `script` and optional
`partition`, `time_limit`. Runs
`ssh <host> "cd <dir> && sbatch [-p …] [-t …] <script>"` and parses
`Submitted batch job <id>`.

Errors: `notADecision`, `notSigned`, `badSignature`, `badParameters`,
`sshFailed`, `unknownDecision`.

## `check_provenance`

Re-validates every figure in a chapter's `results.qmd`.

```ts
checkProvenance(chapterPath): Promise<ProvenanceReport>
```

`ProvenanceReport`: `{ figures, unreferencedPlots, dataFiles, okCount,
problemCount, checkedAtMs }`.

`FigureCheck`: `{ id, caption, captionSpan, line, plotRaw, plotFile, dataRaw,
dataFile, ok, problems }`. `captionSpan` is a UTF-16 range, so the UI can splice
a fix into the buffer with plain string slicing.

A figure is ok only when the plot resolves to a regular file inside
`<chapter>/plots` **and** the caption names an existing file in
`<chapter>/data`. Absolute paths, `..` escapes and symlinks leaving those
folders are refused.

## `list_decisions`

Parses the `## Decision …` blocks of a chapter's `decisions.qmd`.

```ts
listDecisions(chapterPath): Promise<Decision[]>
```

`Decision`: `{ id, heading, timestamp, status, action, parameters, what, why,
details, outcome, values, signature, signedBy, signedAt, line, raw,
verified, historyCount }`. `status` comes from the heading brackets and
defaults to `UNMARKED`; unknown keys are ignored, so a malformed block never
hides its neighbours. `outcome` is the LLM-written result: the latest
`### Outcome <time> [ok]` record tied to the decision (recorded by the build
agent from its final `Outcome:` reply, or a `### Outcome` section in a block).

## `list_executions`

Parses the post-execute blocks of `decisions.qmd`: any `### …` block that
carries a `- decision: <id>` line (`### Agent`, `### Run`, `### Chat`,
`### Job`, `### Completed`, `### Outcome`, …).

```ts
listExecutions(chapterPath): Promise<ExecutionEntry[]>
```

`ExecutionEntry`: `{ kind, timestamp, status, decisionId, line, agent, model,
task, command, exitCode, durationMs, cost, toolCalls, output, stderr }`.
`kind` is lower-case; `status` is the heading label (`ok`, `timeout`,
`exit 1`). The Decisions panel groups these entries by `decisionId` and shows
them under the row's **Exec** button.

Errors: `invalidChapter`, `notFound`, `io`.

## `parameter_index`

Indexes the quantities a chapter's decisions chose: the value in force, every
value the quantity has taken, the pending opinions, and the links between
histories.

```ts
parameterIndex(chapterPath): Promise<ParameterIndex>
parameterIndexStatus(chapterPath): Promise<IndexStatus>
indexParameters(chapterPath): Promise<IndexStatus>
```

`ParameterIndex`: `{ parameters: ParameterEntry[], order: OrderPoint[] }`.
`ParameterEntry`: `{ name, category, values, current, pending }`; `values` is
newest first and each `ParameterValue` carries `{ value, timestamp, order,
status, settled, inferred, decisionId, what, why, details, changedWith,
dependsOn }`. `settled` means the block is signed; `inferred` means the index
agent read the value rather than the block recording it.

`IndexStatus`: `{ total, explicit, indexed, pending, stale }`.

- A block's own `### Values` section wins and is never sent to the agent.
- Otherwise `indexParameters` sends only new or changed blocks (hashed) to the
  read-only `plan` agent and caches the answer outside the chapter, under
  `~/Library/Application Support/NumTacStudio/param-index/`.
- `parameterIndexStatus` and `parameterIndex` never call a model.
- `indexParameters` is explicit: it is the only command that spends a model
  call. Errors: `badIndex`, `indexAgentError`, `indexJoin`, `io`.

## `complete_decision`

Records that a signed decision's work is done, without changing its status.

```ts
completeDecision(chapterPath, id, note?): Promise<Decision>
```

Appends a `### Completed <time> [ok]` block with `- decision: <id>`, `- by:`
and an optional `- note:`. The decision stays `SIGNED` and its signature still
verifies; the panel treats the record like `### Agent` / `### Job` and drops
the decision from the EXECUTE queue. Idempotent. Errors: `unknownDecision`,
`notSigned`.

## `present_export_pdf`

Exports a rendered Present page to PDF and opens it.

```ts
exportPresentPdf(chapterPath, slide, baseUrl): Promise<string>
```

`slide` is `null` for `present-master.html` or a slide file such as
`present-slides-1.qmd` for its `present-preview-N.html`. `baseUrl` must be the
loopback preview server (`http://127.0.0.1:…`). Writes
`present-master.pdf` / `present-preview-N.pdf` under `_site/<chapter>/`.
Errors: `badBaseUrl`, `notRendered`, `presentPdf`.

## `start_preview_server`

Starts (or reuses) the loopback plot server for a study root. Idempotent per
root: calling it twice returns the same port.

```ts
startPreviewServer(root: string): Promise<PreviewInfo>   // { port, baseUrl }
```

Errors: `io` (bind or canonicalise failure), `internal`.

## `stop_preview_server`

```ts
stopPreviewServer(): Promise<void>
```

## `list_plots`

Lists the regular files under a chapter's `plots/` folder, recursively to depth
3, skipping dot-files.

```ts
listPlots(chapterPath: string): Promise<PlotEntry[]>   // { name, bytes, modifiedAtMs }
```

Errors: `notFound`, `io`.

## `reveal_plot`

Reveals one file inside a chapter's `plots/` folder in the OS file manager
(Finder on macOS, selecting the file). The path is canonicalised and must stay
inside `plots/`.

```ts
revealPlot(chapterPath: string, name: string): Promise<string>  // absolute path
```

Errors: `notFound`, `forbidden`, `io`.

## `plot_dimensions`

Reads the fixed `width`/`height` declared by a standalone HTML plot (typically
Bokeh's `body { width: Npx; height: Mpx; }`). Responsive pages such as Plotly
return `null`.

```ts
plotDimensions(chapterPath: string, name: string): Promise<{ width: number; height: number } | null>
```

Errors: `notFound`, `forbidden`, `io`.

## `resolve_plot_artifact`

Resolves one visual plot destination with the publication artifact
(`plots/<name>.html` itself) as the terminal fallback. Screen tries
`<name>.screen.html` → `<name>.slide.html` → publication; slide tries
`<name>.slide.html` → publication; PDF tries `<name>.pdf` → publication.
Variants must exist, be non-empty and not be older than publication.

```ts
resolvePlotArtifact(chapterPath, name, destination): Promise<{
  name: string
  requested: string
  resolvedDestination: string
  fallback: boolean
  width: number | null
  height: number | null
}>
```

Errors: `badDestination`, `notFound`, `io`.

## `set_menu_shortcuts`

Updates the native macOS menu accelerators when the scientist edits a
shortcut, so old chords stop firing and the menu shows the current bindings.

```ts
invoke('set_menu_shortcuts', { accelerators: Record<string, string | null> })
```

Keys are menu item ids (`save`, `rescan`, `settings`, `shortcuts`,
`hide-sidebar`, `font-larger`, `font-smaller`, `font-reset`, `new-chapter`,
`open`); values are Tauri accelerator strings or `null` to unbind. During
shortcut capture the frontend sends `null` for all of them so a native menu
key-equivalent cannot swallow the chord. Unknown ids are ignored.

## `app_info`

```ts
appInfo(): Promise<AppInfo>   // { name, version, schemaVersion }
```

# Plot server HTTP surface

Bound to `127.0.0.1` on an ephemeral port; never exposed to the network.

| Route | Behaviour |
| ----- | --------- |
| `GET /health` | `200 ok` |
| `GET /plots/{chapter}/{*path}` | the file, with `Content-Type` by extension, `Cache-Control: no-cache`, an `ETag`, and `X-Content-Type-Options: nosniff` |
| `GET /present/{chapter}/{*path}` | the generated deck, support folder or slide preview, with the same validators |
| `GET /dashboard/{chapter}` | the chapter dashboard, with the same validators |

`no-cache` means “revalidate before reuse”, not “do not store”: an unchanged
file answers `304 Not Modified` from its `ETag`, so WebKit keeps the parsed
document and decoded images instead of downloading them again. A new render
changes the file's size or mtime, the `ETag` changes, and the next request gets
the new bytes.

`resolve_plot` canonicalises `<root>/<chapter>/plots/<path>` and requires the
result to stay inside that plots folder. Symlinks are followed by
`canonicalize`, so a link cannot smuggle in a file from elsewhere.

| Situation | Status |
| --------- | ------ |
| file inside `plots/` | 200 |
| `..`, absolute path, or symlink escaping `plots/` | 403 |
| unsafe chapter segment (`.`, `..`, empty, contains `/`) | 400 |
| unknown chapter or missing file | 404 |
