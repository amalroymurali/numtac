# Product roadmap

This file records product-level plans that are not part of the current build.
The phase table in `README.md` tracks what exists; this file tracks what comes
next. Dates are deliberately absent: a plan is a scope, not a promise.

## v2 — Agent at cursor: live thinking window (planned)

**Status:** planned, not implemented.
**Decision:** use option 3 from the insertion discussion — a live, read-only
draft surface anchored at the cursor; commit to the buffer only when the run
finishes. Reserve true in-buffer streaming for v3.

### Why

The current `agentInsert` command runs `opencode run` and returns only the
final text. The popover says “Drafting…” and the block appears at once. The
scientist cannot see the model thinking or writing, and a 20 000+ character
draft looks like a hang. The Present panel already streams
`session.reasoning.delta` and `session.text.delta` over the OpenCode session
API; the insertion path can reuse that plumbing.

### UX

- `✦ Agent at cursor` opens the existing popover anchored above the cursor.
- On Insert, the popover grows to a capped height (for example
  `min(45vh, 360px)`) and stays anchored at the insertion point.
- Two stacked, scrollable panes:
  - **Thinking** — the model's reasoning, muted, autoscrolls to the newest
    token. The header shows “Thinking…” and the elapsed time.
  - **Writing** — the draft text, monospace, autoscrolls to the tail. The
    header shows “Writing…” and the character count. A blinking caret sits at
    the end of the streamed text, so the window itself reads as “the model is
    typing here”.
- When thinking ends, the Thinking pane stays (frozen, or collapsed to a
  one-line summary); the Writing pane continues.
- **Stop** interrupts the session and leaves the buffer unchanged.
- On success, the cleaned text is inserted in one transaction at the cursor,
  the inserted text is selected, and the popover closes with
  “Inserted N characters”.
- The editor remains read-only during the run; the editor cursor stays at the
  insertion point. At commit it moves to the end of the inserted text.
- Autoscroll follows only when the pane is already at the bottom; if the
  scientist scrolls up, new tokens do not pull it back (the same rule as the
  Execute and Present consoles).

This is deliberately **not** the buffer filling up live. That is v3.

### Backend

Add a live insertion run that uses the OpenCode session API, like
`present_live.rs`:

- create an archived `plan` session at the chapter directory;
- subscribe to `/api/event` before sending the prompt;
- accumulate `session.reasoning.delta` and `session.text.delta`;
- expose a polled run view: status, phase, reasoning, text, chars, elapsed,
  error, canCancel;
- interrupt via `/api/session/<id>/interrupt` on Stop;
- finalize with `clean_insertion`, append the existing
  `### Agent … [insert ok]` block with the full draft, and return the cleaned
  text.

Commands: `insert_start`, `insert_run`, `insert_cancel`.

Permissions: `plan` agent, deny edit/write/shell/execute; text only. Keep the
existing `agent_insert` CLI path as a fallback for environments where the
OpenCode server is not available. Cursor insertions have no character cap.

### Frontend

- `ProseStage.svelte`: replace the single `busy` hint with the two panes and a
  Stop button; poll `insert_run` while the popover is open and a run is active
  (100–150 ms; batch deltas before touching the DOM).
- Keep the existing `place()` anchor; the popover needs a `max-height` and an
  internal scroll container.
- Commit with the existing `handle.insert(at, pad(buffer, at, cleaned))`; undo
  is already one step.
- Errors stay in the popover; the buffer is untouched.

### Tests and QA

- Rust: delta accumulation, session filtering, cancellation, finalization,
  log append, no character cap.
- Demo: a scripted insertion run in `src/demo.ts` (thinking, then writing,
  then done or cancel); QA asserts the panes, autoscroll, Stop, and that the
  buffer changes only at the end.
- Manual: a >20 000 character insertion into chapter03 `instruct.qmd`.

### Risks and open questions

- Polling versus events; 150 ms is enough for text, but token bursts need
  batching.
- Reasoning can be long; cap the *display*, not the draft.
- The final `clean_insertion` may remove a wrapping fence or echoed marker;
  show a short “cleaned” transition rather than a silent snap.
- Raw Markdown versus a rendered preview in the Writing pane: start raw (fast
  and honest); a Preview toggle can come later.
- If the popover must follow the cursor while the editor scrolls, decide
  whether it is anchored to the document position or the viewport.

## v2 — Shared OpenCode web UI pane (current)

**Status:** implemented in the current version. Direct web UI writes are not yet
audited; that is the remaining gap in this section.
**Idea:** one OpenCode web UI, mounted once at the shell level as a collapsible
right pane, shared by every prose stage. The stage editor fills the left side;
the web UI is the same session when switching from Draft to ScratchPad to
Results, Publish or Present. It is **not** a new web UI or a new session per
panel.

The Decisions panel is deliberately different: it keeps its own console and
signed decision log, and the shared pane does not appear there.

This is complementary to the Agent-at-cursor window. The popover is for a
quick, local insertion; the shared pane is for full agent work — reading the
chapter, discussing a restructure, or editing several lines with tools.

### UX

- A single right-hand OpenCode pane, collapsible with the **»** button in its
  header to a thin rail. When collapsed, the stage editor takes the full width;
  the iframe stays mounted so the session and scroll position survive.
- The pane is present on Instructions, ScratchPad, Results, Draft, Publish and
  Present. Switching stages does not create a new session; the same web UI and
  the same OpenCode session remain. Leaving to Decisions or Dashboard unmounts
  the pane, and returning reuses the same server-side session.
- The pane header names the active stage and shows the session id; the chapter
  is in the session title. A **New chat** action starts a fresh session for the
  current chapter.
- The stage editor and the pane share one resizable split; the width and the
  collapsed state are remembered across stages.
- The Agent-at-cursor popover stays on the editor toolbar. The shared pane does
  not replace it.

### Acceptance criteria (from the request)

- Draft has the same editor + OpenCode split as ScratchPad, with the pane
  collapsible on the right.
- ScratchPad, Draft, Results, Publish and Present all show the same OpenCode
  pane and the same session. Switching stages does not create a new chat or a
  new iframe.
- Decisions does not show the shared pane.
- The pane can write ScratchPad, Results, Draft, Publish and Present. It cannot
  write `decisions.qmd`, create a new chapter-root file, or write outside the
  chapter.
- Instructions is read-only for now: the pane can read `instruct.qmd`, and
  **Add to Instructions** can apply a reply to the buffer, but the session
  cannot write the file.

### Session and write model

- **One session per chapter**, reused across all prose stages. Switching
  chapters starts a new session; switching stages does not. The title is
  `Studio · <study> · <chapter>` and the working directory is the chapter.
- The session runs at the chapter directory, so the agent can read every
  chapter file. The active stage is visible in the pane header. The app does
  **not** send a context message on a stage switch: the agent reads the files
  and the scientist names the stage in the prompt.
- **Writes:** the pane opens a `stage-write` session with the `build` agent and
  may write the prose stage files — ScratchPad, Results, Draft, Publish and
  Present. ScratchPad is no longer a read-only chat.
- **Instructions is read-only for now.** The pane can read `instruct.qmd`, and
  the reply can still be applied with **Add to Instructions**, but the session
  cannot write the file. This keeps the instruction source under the
  scientist's control while the other prose stages are being proven.
- **Never:** `decisions.qmd`, the three chapter folders, new files in the
  chapter root, or anything outside the chapter. The app's chapter schema is
  closed; an agent-created backup such as `draft.qmd.bak-…` blocks the whole
  chapter, as chapter03 just demonstrated. Shell, terminal, subagent and
  browser tools are denied in the stage-write profile.
- **Two writers:** the app's CodeMirror buffer and the web UI's file edits. The
  pane polls the active stage file every 1.5 s: a clean buffer reloads after an
  external edit; a dirty buffer shows a conflict banner with **Reload** and
  **Keep mine** instead of silently overwriting.
- **Dirty buffer before sending:** the web UI sees the file on disk, not the
  app's unsaved buffer. Saving first (or warning the scientist) is part of the
  contract.

### Audit

Direct web UI edits bypass the app's signed-decision path. **This is still
open:** the current version does not append a web-edit record. The options are:

1. **Audited writes** — after a stage file changes, append an
   `### Agent … [web edit]` block with the file, a diff summary and the
   session id. The edit is not a signed decision, but it is traceable.
2. **Signed writes** — the pane's agent proposes the edit and the app applies it
   through a signed decision. Safer, but slower and less “web UI”.

The recommendation remains audited writes for the prose stages, with Decisions
remaining the only signed/append-only surface.

### Backend / frontend (as built)

- One `OpenCodePane` is mounted in `StagePane`, not inside each stage. The
  pane is shown when the active stage is a prose stage other than Decisions.
  Switching among prose stages keeps the same iframe; collapsing hides the pane
  with CSS and keeps it mounted; leaving to Decisions or Dashboard unmounts it,
  and returning reuses the server-side session.
- `opencodeChatUrl(title, directory, fresh, profile)` reuses the session whose
  title matches and records the profile in the proxy. The pane title is
  `Studio · <study> · <chapter>`; the old `ScratchPad · …` title is gone.
- `ui.opencodeWidth` (px, 320–900, default 520) and `ui.opencodeOpen` replace
  the ScratchPad-only split for the pane; `ui.scratchRatio` is no longer used
  by a chat split. Width and open state persist across stages and restarts.
- The stage components register their editor handle in `activeEditor`, so
  **Add to <stage>** inserts into whichever prose editor is visible.
- `ChatProfile::{ReadOnly, StageWrite}` in `opencode_web.rs` maps to the `plan`
  and `build` agents and to `read_only_permissions()` and
  `stage_write_permissions()`. The proxy rewrites agent switches, session
  patches and prompts using the recorded profile; the default remains
  read-only.
- The watcher and conflict banner live in `OpenCodePane`; it compares the
  on-disk fingerprint with the loaded document and only reloads a clean buffer.

### Tests / QA

- `tools/qa-opencode-shared.mjs` checks one iframe and session across
  ScratchPad → Draft → Results, the `stage-write` profile, insertion into the
  active Draft buffer, absence on Decisions, and collapse/expand to the rail.
- `tools/qa-scratchpad.mjs` was updated for the shared pane selectors.
- Rust tests cover profile parsing, agent/permission rewrites, and the
  stage-write allow list (`instruct.qmd` and `decisions.qmd` denied,
  `shell_run` denied). An ignored integration test checks a real session uses
  the `build` agent and the stage-write ruleset.
- A clean buffer reloads after an external edit; a dirty buffer shows the
  conflict banner. This is covered by the watcher logic, not yet by an
  automated browser test.
- The pane resizes and resets; the width survives stage switches.

### Risks / open questions

- **Audit is the open item.** Direct edits are allowed but not yet recorded in
  `decisions.qmd`. Audited writes are the recommended next step.
- One session per chapter versus one per study: resolved as per chapter,
  because the working directory and context are chapter-scoped.
- Context message on stage switch: resolved as “no”; the header names the
  stage and the agent reads the chapter files.
- Instructions is read-only in this version; revisiting write access is a later
  decision, not part of this release.
- The web UI is a full application; embedding it must not break the app's
  keyboard shortcuts or focus handling. Only the basic interactions are
  covered by QA so far.
- A collapsed iframe still consumes memory. It stays mounted for scroll and
  session continuity; revisit if memory becomes a problem.

## v3 — True streaming insertion into the buffer (reserved)

**Status:** idea, not planned for v2.

The v3 version is the exact behaviour discussed: the thinking window stays
above the cursor, and the editor cursor advances while the model writes the
text into the buffer.

- Stream `session.text.delta` into the editor at the insertion point; the
  caret follows the tail and scrolls with it.
- The Thinking window remains anchored above the caret.
- Clean fences and the echoed marker on the fly, or replace the streamed range
  at the end.
- One ⌘Z removes the whole insertion; Stop restores the original buffer.
- The editor stays read-only during the stream. Merging concurrent edits is a
  much larger change and is out of scope.
- Reuses the v2 live-run plumbing and adds a streaming
  `EditorHandle.appendLive` plus history grouping.

Acceptance: the cursor visibly moves as tokens arrive; the final text is
identical to the one-shot insertion; Stop leaves the document exactly as it
was; one undo removes the insertion.

## Why this order

Option 3 (v2) gives most of the perceived liveness without putting partial
Markdown into the document. It also builds the exact backend plumbing
(`reasoning.delta`, `text.delta`, cancel, finalize) that v3 needs. If v2 cannot
land in the next release, the same feature moves to v3 and true in-buffer
streaming moves later.
