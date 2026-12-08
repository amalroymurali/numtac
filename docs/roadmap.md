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

## v2 — OpenCode web UI beside Instructions (planned, candidate)

**Status:** planned candidate, not implemented.
**Idea:** give the Instructions panel the same split the ScratchPad already has:
`instruct.qmd` on the left and the OpenCode web UI on the right, so the agent
can see the instruction file while the scientist works on it.

This is complementary to the Agent-at-cursor window. The popover is for a
quick, local insertion; the split is for full agent work — reading the chapter,
discussing a restructure, or editing several lines with tools.

### UX

- Split the Instructions stage like the ScratchPad: resizable editor on the
  left, embedded OpenCode web UI on the right, with the same drag handle and
  reset behaviour.
- The web UI session runs at the chapter directory, so `instruct.qmd` and the
  other chapter documents are visible to the agent. The chat title names the
  study and chapter.
- Header actions, mirroring the ScratchPad: **New chat**, **Add to
  Instructions** (apply the newest reply to the editor buffer, unsaved), and
  optionally **Make decision**.
- Keep the Agent-at-cursor popover on the editor toolbar. The split does not
  replace it.

### Two permission levels

1. **v2 baseline — read-only chat plus Add to Instructions.**
   Reuse the ScratchPad's `opencodeChatUrl` / `plan` session. The agent can read
   `instruct.qmd` and the chapter, but cannot write files. The scientist reviews
   the reply and presses **Add to Instructions** to put it into the buffer.
   This keeps the signed-decision and audit model intact and avoids two writers
   fighting over the same file.

2. **Later — edit-capable session scoped to the chapter.**
   The OpenCode web UI may edit `instruct.qmd` directly. This needs:
   - an agent/permission profile that can write `instruct.qmd` but not
     `decisions.qmd`, the other stage files, or anything outside the chapter;
   - file watching and a reload/merge path, because the app's CodeMirror buffer
     and the web UI's file edits are two writers;
   - a signed audit entry for the edit, or a rule that direct edits are only
     allowed when the buffer is clean and the change is logged afterwards;
   - a clear dirty-buffer rule: the web UI sees the file on disk, not the
     app's unsaved buffer, so the split must either save first or show a
     "save to sync" warning.

### Backend / frontend

- Reuse `opencodeChatUrl` and the ScratchPad's session title and iframe
  plumbing; add an Instruct-specific title and, for the edit-capable level, a
  dedicated permission profile.
- Add an `instructRatio` to the UI split state, or generalise the existing
  `scratchRatio` helper.
- The **Add to Instructions** action uses the same `handle.insert` path as the
  ScratchPad's **Add to ScratchPad**, with the same undo and dirty-buffer
  behaviour.
- If direct editing is allowed later, add a watcher for `instruct.qmd` and a
  conflict banner when the buffer is dirty.

### Tests / QA

- Split mounts, resizes and resets; the session starts at the chapter
  directory.
- **Add to Instructions** inserts the newest reply into the buffer, marks the
  document dirty, and one undo removes it.
- A read-only session cannot write `instruct.qmd`.
- Later: an external edit reloads a clean buffer, and a dirty buffer shows the
  conflict warning instead of silently overwriting.

### Risks / open questions

- Two writers: the app buffer and the OpenCode web UI. Start read-only.
- The web UI sees saved files, not the unsaved editor buffer.
- Direct agent edits bypass the app's signed-decision path; decide whether that
  is acceptable for `instruct.qmd` or require an audit entry.
- Screen space: the Instructions editor already shares the panel with the
  outline; the split needs a minimum width and a collapse control.
- The OpenCode web UI is a full application; embedding it must not break the
  app's keyboard shortcuts or focus handling.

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
