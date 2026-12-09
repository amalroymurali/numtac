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

## v2 — Shared OpenCode web UI pane (planned, candidate)

**Status:** planned candidate, not implemented.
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

- A single right-hand OpenCode pane, collapsible with a toggle in the top bar
  or a thin rail. When collapsed, the stage editor takes the full width; the
  iframe stays mounted so the session and scroll position survive.
- The pane is present on Instructions, ScratchPad, Results, Draft, Publish and
  Present. Switching stages does not create a new session; the same web UI and
  the same OpenCode session remain.
- The pane header names the active stage and the chapter, and shows the
  session id. A **New chat** action is available when the scientist wants a
  fresh session.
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
  chapters may start a new session; switching stages must not.
- The session runs at the chapter directory, so the agent can read every
  chapter file. The active stage is visible in the pane header; the app may
  send a short context message when the stage changes (open question below).
- **Writes:** the OpenCode pane may write the prose stage files — ScratchPad,
  Results, Draft, Publish and Present. Today ScratchPad's web UI is read-only
  and the **Add to ScratchPad** button applies a reply to the buffer; the
  shared pane makes direct writes available for all five.
- **Instructions is read-only for now.** The pane can read `instruct.qmd`, and
  the reply can still be applied with **Add to Instructions**, but the session
  cannot write the file. This keeps the instruction source under the
  scientist's control while the other prose stages are being proven.
- **Never:** `decisions.qmd`, the three chapter folders, new files in the
  chapter root, or anything outside the chapter. The app's chapter schema is
  closed; an agent-created backup such as `draft.qmd.bak-…` blocks the whole
  chapter, as chapter03 just demonstrated.
- **Two writers:** the app's CodeMirror buffer and the web UI's file edits. A
  file watcher must reload a clean buffer; a dirty buffer must show a conflict
  banner and a reload/discard choice instead of silently overwriting.
- **Dirty buffer before sending:** the web UI sees the file on disk, not the
  app's unsaved buffer. Saving first (or warning the scientist) is part of the
  contract.

### Audit

Direct web UI edits bypass the app's signed-decision path. Decide one of:

1. **Audited writes** — after a stage file changes, append an
   `### Agent … [web edit]` block with the file, a diff summary and the
   session id. The edit is not a signed decision, but it is traceable.
2. **Signed writes** — the pane's agent proposes the edit and the app applies it
   through a signed decision. Safer, but slower and less “web UI”.

The recommendation is audited writes for the prose stages, with Decisions
remaining the only signed/append-only surface.

### Backend / frontend

- Mount a single `OpenCodePane` at the shell level, not inside each stage.
  Each stage reserves a right column when the pane is open; the iframe is not
  destroyed when switching stages or collapsing.
- Reuse `opencodeChatUrl` for the session, but create it once per chapter and
  keep it alive. The ScratchPad's per-stage iframe and session title are
  replaced by the shared pane.
- Add a shared `opencodeRatio` and `opencodeCollapsed` to the UI state,
  replacing the ScratchPad-only `scratchRatio`.
- The stage components no longer own the web UI; they only declare that the
  pane is available. The shell decides whether to show it based on the active
  stage (not on Decisions).
- For write-capable sessions, add a permission profile scoped to the chapter:
  allow edit/write on ScratchPad, Results, Draft, Publish and Present; keep
  `instruct.qmd` read-only; deny `decisions.qmd`, deny new chapter-root files,
  deny paths outside the chapter.
- Add a watcher for the prose stage files and a reload/conflict banner.
- Keep the existing **Add to <stage>** actions as a fallback when the web UI
  cannot write or when the scientist prefers to review first.

### Tests / QA

- The pane mounts once; switching Draft → ScratchPad → Results does not
  recreate the iframe or change the session id.
- Collapsing and expanding preserves the session and the scroll position.
- The pane is absent on Decisions.
- The pane can write ScratchPad, Results, Draft, Publish and Present; it cannot
  write `instruct.qmd`, write `decisions.qmd`, or create a new chapter-root
  file.
- **Add to Instructions** still applies a reply to the editor buffer even
  though the session itself is read-only.
- A clean buffer reloads after an external edit; a dirty buffer shows the
  conflict banner.
- The shared split resizes and resets; the width survives stage switches.

### Risks / open questions

- One session per chapter versus one per study. The proposal is per chapter,
  because the working directory and context are chapter-scoped.
- Should the app send a context message on stage switch, or rely on the pane
  header and the agent reading the files?
- Instructions is read-only for v2; revisiting write access is a later
  decision, not part of this release.
- Direct edits and the audit model: audited writes versus signed writes.
- The web UI is a full application; embedding it must not break the app's
  keyboard shortcuts or focus handling.
- A collapsed iframe still consumes memory; decide whether to keep it mounted
  (session continuity) or unload it after a long idle period.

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
