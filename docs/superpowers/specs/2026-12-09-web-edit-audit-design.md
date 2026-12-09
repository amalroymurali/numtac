# Web-edit audit for the shared OpenCode pane — design

Date: 2026-12-09
Status: proposed
Scope: closes the last gap in the current-version shared-pane work
(`docs/roadmap.md`, "v2 — Shared OpenCode web UI pane (current)").

## Intent

The shared OpenCode pane can now write the five prose stage files directly.
Those writes bypass the signed-decision path, so today nothing in
`decisions.qmd` records that a file changed, which session changed it, or
what changed. The roadmap recommends **audited writes**: the edit is not a
signed decision, but it is traceable.

## Why

- `decisions.qmd` is the study's fair copy and the only audit surface. An
  unexplained change to `draft.qmd` is indistinguishable from a manual edit.
- The scientist needs to answer "what did the agent change, and in which
  session?" without re-reading the whole file or asking the model.
- Instructions stays read-only and Decisions stays the only signed surface;
  the audit block is deliberately unsigned.

## Goals

- Every external change to `scratchpad.qmd`, `results.qmd`, `draft.qmd`,
  `publish.qmd` or `present.qmd` appends one `### Agent … [web edit]` block to
  `decisions.qmd`.
- The block names the stage, the session, the line counts, the first changed
  line, and a capped excerpt of the changed lines.
- Auditing works whichever stage is showing, and never blocks the scientist's
  editing or the pane's reload/conflict behaviour.
- Auditing is safe while a Decisions Execute run is in progress.

## Non-goals

- No signed decisions for prose stages.
- No auditing while the app is closed (that needs the backend watcher, option
  B, deferred).
- No auditing of `instruct.qmd` (read-only for the session) or
  `decisions.qmd` (append-only, agent-denied).
- No full-diff storage: the excerpt is capped, and the log stays readable.

## Approaches considered

**A — frontend-detected, app-written (chosen).** The pane's existing 1.5 s
poller is widened from the active stage to all five prose files; on a change
the app did not make, it calls a new `audit_web_edit` command that appends the
block through `decision_log::append`. Cheap, uses the append registry (so a
live Execute run does not report `logTampered`), and is unit-testable in Rust.

**B — backend filesystem watcher.** A `notify` watcher per open chapter audits
independently of the pane and of the active stage, and would also catch edits
with the app closed. Rejected for this release: new dependency, new
thread/lifecycle management, and it duplicates the poller that already exists
and is already tested by the demo QA.

**C — signed writes.** The agent proposes, the app applies through a signed
decision. Rejected: slower, and it stops being a web UI.

## Design

### Detection

`OpenCodePane.svelte` keeps `lastText: Map<Stage, { fingerprint, text }>` for
the five prose stages, seeded on the first poll of a chapter (a seeded value
is never audited).

Each tick, for every prose stage:

1. `readStageFile(chapter, stage)`.
2. If `fingerprint` equals the cached one, continue.
3. If the docs entry for that stage is loaded and its fingerprint equals the
   new disk fingerprint, the app itself saved the file: update the cache, no
   audit.
4. Otherwise it is an external write: call `audit_web_edit`, then update the
   cache.
5. Only for the active stage, keep today's behaviour: reload a clean buffer,
   or raise the conflict banner on a dirty one.

Stage switches no longer reset the cache; a chapter switch does.

### The command

```rust
#[tauri::command]
async fn audit_web_edit(
    chapter: String,
    stage: String,
    session: String,
    before: String,
    after: String,
) -> AppResult<AuditResult>
```

- Rejects any stage outside the five prose files (`badStage`).
- Requires a non-empty `session` (`badSession`) — an unattributed edit is not
  an audit.
- Builds the block, calls `decision_log::append` (which already enforces the
  closed chapter schema and registers the append chain).
- Returns `{ block, fingerprint }` so the pane can log and the QA can assert.

### The block

```
### Agent 2026-12-09T14:40:12Z [web edit]
- stage: draft.qmd
- session: ses_da51867d2ffeQ2F1gP23hK8ezO
- profile: stage-write
- lines: +12 -3
- first-change: 47
- before-fingerprint: 3f2a…
- after-fingerprint: b71c…
- note: direct web UI edit, not a signed decision

#### Changed lines

~~~text
47: ## 4.2 Discussion
48: - The jet widens after x/D = 8.
…
~~~

(18 lines)
```

- Line counts are added/removed over a line-based diff of `before`/`after`.
- `first-change` is the 1-based line number in `after` of the first changed
  line, `-` when `after` is empty.
- The excerpt holds at most 20 changed lines or 1 200 characters, whichever
  comes first, then `… (truncated)`. Unchanged context is not included.
- Fingerprints are `fs_guard::fingerprint` values, so a reader can match a
  block against a file state.

### Failure handling

- If the append fails, the pane shows the error once and marks that
  fingerprint as attempted, so the poller does not retry every 1.5 s. The
  reload/conflict behaviour still runs — a broken audit must never stop the
  scientist working.
- If the pane has no session id yet (the chat is still loading), the change is
  cached but not audited; the next change audits normally.

### Tests

- Rust: line counts, first-change line, excerpt cap and truncation marker,
  empty `before`, identical texts rejected (`noChange`), unknown stage
  rejected, missing session rejected, block shape against a golden string,
  and an append-while-registered test proving the Execute chain check passes.
- Demo/QA (`tools/qa-opencode-shared.mjs`): a scripted external edit in the
  demo bridge appends exactly one block, a second poll appends none, and an
  app-authored save appends none.
- Manual: let the pane edit `draft.qmd` in a real chapter and read the block.

## Docs to update

`docs/roadmap.md` (gap closed), `docs/panels.md` (line 87 no longer says "not
yet appended"), `docs/agent-bridge.md` (line 209), `docs/commands.md` (new
command).

## Left to the builder

- Exact diff algorithm (LCS vs. simple line comparison) — any deterministic
  line diff is acceptable; the tests pin the counts, not the algorithm.
- Whether the excerpt shows line numbers — the design says yes; drop them if
  the block reads badly.
- Naming of the returned struct and the QA hook in `src/demo.ts`.
