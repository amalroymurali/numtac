# v2 — Agent at cursor: live thinking window

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps are `- [ ]`.

**Goal:** the Agent-at-cursor popover shows the model's thinking and writing as they stream, commits the cleaned text at the cursor only when the run finishes, and lets the scientist stop it.

**Architecture:** a new `insert_live` module drives an OpenCode session directly (the same way `present_live` does for Present): create a read-only `plan` session at the chapter directory, subscribe to `/api/event` before prompting, accumulate `session.reasoning.delta` and `session.text.delta`, interrupt on cancel, and finalize with the existing `agent_bridge::clean_insertion` plus the `### Agent … [insert ok]` log block. The CLI path (`agent_insert`) stays as the fallback.

**Tech stack:** Tauri v2 (Rust, reqwest SSE), Svelte 5, CodeMirror 6.

**Spec:** `docs/roadmap.md` § "v2 — Agent at cursor: live thinking window".

## Global constraints

- No character cap on a cursor insertion (the 20 000-char cap was removed in `f99fe2b`).
- The buffer changes **only** at commit: no partial Markdown in the document (that is v3).
- The editor stays read-only during the run; Stop leaves the buffer exactly as it was.
- Autoscroll follows only when the pane is already at the bottom (same rule as the Execute and Present consoles).
- `plan` agent, no edit/write/shell: the run returns text, never files.

## Tasks

### Task 1: the live insert run (backend)

**Files:** create `src-tauri/src/insert_live.rs`; modify `src-tauri/src/lib.rs` (`mod insert_live;`).

**Interfaces produced:**
- `pub struct InsertView { status, phase, session_id, elapsed_ms, reasoning, text, chars, error, can_cancel }` (camelCase)
- `pub struct InsertState` with `Default`
- `pub async fn start(&self, chapter: &Path, instruction: &str) -> AppResult<InsertView>`
- `pub fn view(&self, chapter: &Path) -> InsertView`
- `pub async fn cancel(&self, chapter: &Path) -> AppResult<bool>`

- [ ] Tests first: deltas accumulate per session (another session's deltas are ignored), `session.idle` marks done, a cancel before idle yields `cancelled`, the view reports chars and elapsed.
- [ ] Implement the SSE reader and the run state.
- [ ] `cargo test --lib` green; commit.

### Task 2: commands and the client wrapper

**Files:** `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs` (handler list), `src/lib/api.ts`.

- [ ] `insert_start(chapter_path, instruction)`, `insert_run(chapter_path)`, `insert_cancel(chapter_path)`; `insertStart`/`insertRun`/`insertCancel` in `api.ts`.
- [ ] Command test: start refuses an empty instruction; view on an idle chapter reports `idle`.
- [ ] Commit.

### Task 3: the popover

**Files:** `src/lib/components/ProseStage.svelte`.

- [ ] On Insert, call `insertStart`, poll `insertRun` at 120 ms, render two panes (Thinking muted with elapsed, Writing monospace with a caret and char count), Stop calls `insertCancel`.
- [ ] On `done`, insert the cleaned text in one transaction at the anchor, select it, close with "Inserted N characters".
- [ ] On `cancelled`/`failed`, leave the buffer untouched and show the reason in the popover.
- [ ] `npm run check` clean; commit.

### Task 4: demo, QA, docs

**Files:** `src/demo.ts`, `tools/qa-insert-live.mjs`, `docs/roadmap.md`, `docs/panels.md`, `docs/commands.md`.

- [ ] A scripted run in the demo (thinking, then writing, then done, plus a cancel case).
- [ ] QA: panes appear, Stop leaves the buffer unchanged, the buffer changes only at the end.
- [ ] Roadmap: mark v2 implemented; document the three commands.
- [ ] Commit.

## Manual check

Insert more than 20 000 characters into a real chapter's `instruct.qmd`: the panes stream, the buffer is untouched until the end, and one ⌘Z removes the insertion.
