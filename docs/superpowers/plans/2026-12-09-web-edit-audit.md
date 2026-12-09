# Web-edit audit for the shared OpenCode pane — implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every direct write the shared OpenCode pane makes to a prose stage file appends one unsigned `### Agent … [web edit]` block to `decisions.qmd`, so the change is traceable.

**Architecture:** The pane's existing 1.5 s poller widens from the active stage to the five writable prose files. A change the app did not save is an external write; the frontend calls a new `audit_web_edit` command, which builds the block in Rust and appends it through `decision_log::append` (closed-schema check + append-chain registry, so a live Execute run does not report `logTampered`).

**Tech Stack:** Tauri v2 (Rust), Svelte 5, TypeScript, `cargo test --lib`, headless-Chrome QA scripts.

**Spec:** `docs/superpowers/specs/2026-12-09-web-edit-audit-design.md`

## Global Constraints

- Writable prose stages are exactly `scratchpad`, `results`, `draft`, `publish`, `present`. `instruct` stays read-only; `decisions` is append-only and never agent-writable.
- `decisions.qmd` is written only by `decision_log::append`; no other code path may touch it.
- The audit block is **unsigned** — it is not a decision and must never be signable or deletable as one.
- The excerpt is capped at 20 changed lines or 1 200 characters, whichever comes first, then `… (truncated)`.
- A failed audit must never block editing, reloading or the conflict banner.
- Do not stage the user's files: `docs/schema.md`, `samples/demo-study/chapter-01/decisions.qmd`, `samples/demo-study/chapter-01/instruct.qmd`, `samples/demo-study/chapter-02/decisions.qmd`, `samples/demo-study/chapter-02/instruct.qmd`, `src-tauri/src/fs_guard.rs`.
- Build needs `PATH=$HOME/.cargo/bin:$PATH`; bare `cargo` is not on the non-interactive PATH.

## Review Focus

- An external edit to a stage that is **not** the active one (`draft.qmd` while ScratchPad is showing) — a person expects it audited; only the active stage used to be polled.
- The app's own ⌘S save — a person expects **no** audit block, and no phantom "external edit" notice.
- An edit made while a Decisions Execute run is live — a person expects the run to survive, not `logTampered`.
- The pane before the chat has a session id (first seconds after opening a chapter) — a person expects no crash and no unattributed block.
- A chapter whose `decisions.qmd` is schema-invalid or locked — a person expects to keep editing and to see one error, not an error every 1.5 s.

---

### Task 0: Land the existing shared-pane work

The audit builds on the uncommitted shared-pane feature (HEAD `a202805`).

**Files:** none changed; verification and one commit.

**Interfaces:**
- Consumes: the working tree as it stands.
- Produces: a clean tree at a new HEAD that contains `OpenCodePane.svelte`, `activeEditor.svelte.ts`, `qa-opencode-shared.mjs` and the profile work in `opencode_web.rs`.

- [ ] **Step 1: Confirm the tree is what the handoff says**

Run: `cd numtac-app && git status --short && git rev-parse --short HEAD`
Expected: HEAD `a202805`; the 21 modified + 3 untracked files listed in the handoff, including the six user files.

- [ ] **Step 2: Run the checks**

Run: `npm run check`
Expected: svelte-check reports 0 errors.

Run: `cd src-tauri && PATH=$HOME/.cargo/bin:$PATH cargo test --lib`
Expected: all tests pass (140 passed, 2 ignored at the time of the handoff).

- [ ] **Step 3: Run the two QAs** (dev server on 1420, headless Chrome on 9222, as in the script headers)

Run: `node tools/qa-opencode-shared.mjs /tmp/qa-shared.png`
Expected: `shared: one iframe and session across ScratchPad, Draft and Results`, `add: …`, `decisions: … absent`, `collapse: …`.

Run: `node tools/qa-scratchpad.mjs /tmp/qa-scratchpad.png`
Expected: exits 0 with `iframe: …`, `session: …`, `inserted: …`.

- [ ] **Step 4: Commit only app files**

```bash
git add docs/agent-bridge.md docs/commands.md docs/panels.md docs/roadmap.md \
  src-tauri/src/commands.rs src-tauri/src/opencode_web.rs \
  src/demo.ts src/lib/api.ts src/lib/stages.ts src/lib/ui.svelte.ts \
  src/lib/activeEditor.svelte.ts src/lib/components/OpenCodePane.svelte \
  src/lib/components/ProseStage.svelte src/lib/components/ScratchpadStage.svelte \
  src/lib/components/StagePane.svelte src/lib/components/StageWorkspace.svelte \
  tools/qa-scratchpad.mjs tools/qa-opencode-shared.mjs
git commit -m "feat: share one OpenCode pane across the prose stages"
```

- [ ] **Step 5: Prove the user files stayed unstaged**

Run: `git status --short`
Expected: exactly `docs/schema.md`, the four `samples/demo-study/...` files and `src-tauri/src/fs_guard.rs` remain modified.

---

### Task 1: Diff summary and block builder

**Files:**
- Create: `src-tauri/src/web_edit_audit.rs`
- Modify: `src-tauri/src/lib.rs` (add `mod web_edit_audit;` next to the other `mod` lines)
- Test: unit tests inside `src-tauri/src/web_edit_audit.rs`

**Interfaces:**
- Consumes: `crate::fs_guard::fingerprint(&[u8]) -> String`, `crate::signing::now_iso8601() -> String`, `crate::decision_log::append(&Path, &str) -> AppResult<AppendResult>`, `crate::error::{AppError, AppResult}`.
- Produces:
  - `pub struct DiffSummary { pub added: usize, pub removed: usize, pub first_change: Option<usize>, pub excerpt: String, pub truncated: bool }`
  - `pub fn diff_summary(before: &str, after: &str) -> DiffSummary`
  - `pub struct WebEditAudit { pub block: String, pub fingerprint: String }` (serde `rename_all = "camelCase"`)
  - `pub fn build_block(stage: &str, session: &str, before: &str, after: &str) -> AppResult<String>`
  - `pub fn audit_web_edit(chapter: &Path, stage: &str, session: &str, before: &str, after: &str) -> AppResult<WebEditAudit>`
  - `pub const AUDITED_STAGES: [&str; 5]`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn summary_counts_the_changed_region() {
    let d = diff_summary("a\nb\nc\n", "a\nB\nc\n");
    assert_eq!((d.added, d.removed), (1, 1));
    assert_eq!(d.first_change, Some(2));
    assert_eq!(d.excerpt, "2: B");
    assert!(!d.truncated);
}

#[test]
fn summary_handles_an_empty_before() {
    let d = diff_summary("", "x\ny\n");
    assert_eq!((d.added, d.removed), (2, 0));
    assert_eq!(d.first_change, Some(1));
}

#[test]
fn summary_caps_the_excerpt() {
    let after: String = (1..=40).map(|n| format!("line {n}\n")).collect();
    let d = diff_summary("", &after);
    assert_eq!(d.excerpt.lines().count(), 20);
    assert!(d.excerpt.ends_with("… (truncated)"));
    assert!(d.truncated);
}

#[test]
fn summary_reports_no_change_as_none() {
    let d = diff_summary("same\n", "same\n");
    assert_eq!((d.added, d.removed), (0, 0));
    assert_eq!(d.first_change, None);
}

#[test]
fn block_has_the_documented_shape() {
    let block = build_block("draft", "ses_abc", "a\nb\n", "a\nB\n").unwrap();
    let first = block.lines().next().unwrap();
    assert!(first.starts_with("### Agent "), "{first}");
    assert!(first.ends_with(" [web edit]"), "{first}");
    assert!(block.contains("- stage: draft.qmd"));
    assert!(block.contains("- session: ses_abc"));
    assert!(block.contains("- profile: stage-write"));
    assert!(block.contains("- lines: +1 -1"));
    assert!(block.contains("- first-change: 2"));
    assert!(block.contains("- before-fingerprint: "));
    assert!(block.contains("- after-fingerprint: "));
    assert!(block.contains("- note: direct web UI edit, not a signed decision"));
    assert!(block.contains("#### Changed lines"));
    assert!(block.contains("~~~text\n2: B\n~~~"));
}

#[test]
fn block_rejects_a_stage_the_pane_may_not_write() {
    for stage in ["instruct", "decisions", "dashboard"] {
        let err = build_block(stage, "ses_abc", "a", "b").unwrap_err();
        assert_eq!(err.code, "badStage", "{stage}");
    }
}

#[test]
fn block_rejects_an_unattributed_edit() {
    assert_eq!(build_block("draft", "  ", "a", "b").unwrap_err().code, "badSession");
}

#[test]
fn block_rejects_an_identical_text() {
    assert_eq!(build_block("draft", "ses_abc", "a\n", "a\n").unwrap_err().code, "noChange");
}

#[test]
fn audit_append_is_a_registered_chain() {
    // This is what keeps a live Execute run from reporting `logTampered`.
    let tmp = tempfile::tempdir().unwrap();
    let chapter = tmp.path().join("chapter-01");
    for dir in crate::fs_guard::CHAPTER_DIRS {
        std::fs::create_dir_all(chapter.join(dir)).unwrap();
    }
    for file in crate::fs_guard::CHAPTER_FILES {
        std::fs::write(chapter.join(file), "# placeholder\n").unwrap();
    }
    let log = chapter.join("decisions.qmd");
    let before_fp = crate::fs_guard::fingerprint(&std::fs::read(&log).unwrap());

    audit_web_edit(&chapter, "draft", "ses_abc", "a\n", "b\n").unwrap();

    let after_fp = crate::fs_guard::fingerprint(&std::fs::read(&log).unwrap());
    assert!(crate::decision_log::is_appended_chain(&chapter, &before_fp, &after_fp));
}

#[test]
fn audit_refuses_a_chapter_that_breaks_the_schema() {
    let tmp = tempfile::tempdir().unwrap();
    let chapter = tmp.path().join("chapter-01");
    std::fs::create_dir_all(&chapter).unwrap();
    std::fs::write(chapter.join("decisions.qmd"), "# Workbench\n").unwrap();
    assert_eq!(
        audit_web_edit(&chapter, "draft", "ses_abc", "a", "b").unwrap_err().code,
        "invalidChapter"
    );
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd src-tauri && PATH=$HOME/.cargo/bin:$PATH cargo test --lib web_edit_audit`
Expected: compile error — `web_edit_audit` has no `diff_summary`.

- [ ] **Step 3: Implement the module**

Line diff: split on `'\n'` with a trailing empty element dropped; trim the common prefix and suffix, and count what is left. `first_change` is the 1-based index in `after` of the first line after the common prefix, or `None` when nothing changed. The excerpt is those changed `after` lines, each as `"{n}: {line}"`, capped at 20 lines and 1 200 characters, with `… (truncated)` appended when either cap bites.

`build_block` validates the stage against `AUDITED_STAGES`, trims the session and rejects it empty, rejects `before == after`, then formats:

```rust
format!(
    "### Agent {} [web edit]\n- stage: {stage}.qmd\n- session: {session}\n- profile: stage-write\n- lines: +{} -{}\n- first-change: {}\n- before-fingerprint: {}\n- after-fingerprint: {}\n- note: direct web UI edit, not a signed decision\n\n#### Changed lines\n\n~~~text\n{}\n~~~\n",
    signing::now_iso8601(),
    summary.added,
    summary.removed,
    summary.first_change.map(|n| n.to_string()).unwrap_or_else(|| "-".to_string()),
    fs_guard::fingerprint(before.as_bytes()),
    fs_guard::fingerprint(after.as_bytes()),
    summary.excerpt,
)
```

`audit_web_edit` builds the block, calls `decision_log::append(chapter, &block)`, and returns `WebEditAudit { block, fingerprint: result.fingerprint }`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cd src-tauri && PATH=$HOME/.cargo/bin:$PATH cargo test --lib web_edit_audit`
Expected: 10 passed.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/web_edit_audit.rs src-tauri/src/lib.rs
git commit -m "feat: build the web-edit audit block"
```

---

### Task 2: `audit_web_edit` command and API

**Files:**
- Modify: `src-tauri/src/commands.rs` (thin wrapper, near `read_stage_file`)
- Modify: `src-tauri/src/lib.rs:44-82` (register in `generate_handler!`)
- Modify: `src/lib/api.ts` (near `readStageFile`, line ~111)
- Test: one test in `src-tauri/src/web_edit_audit.rs` calling `audit_web_edit` on a temp chapter

**Interfaces:**
- Consumes: `web_edit_audit::{audit_web_edit, WebEditAudit}` from Task 1.
- Produces:
  - Tauri command `audit_web_edit(chapter_path: String, stage: String, session: String, before: String, after: String) -> AppResult<WebEditAudit>`
  - `export async function auditWebEdit(chapterPath: string, stage: string, session: string, before: string, after: string): Promise<WebEditAudit>` in `api.ts`, with `export interface WebEditAudit { block: string; fingerprint: string }`

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn the_command_appends_exactly_one_block() {
    // Same fixture as `agent_bridge` tests: every CHAPTER_DIRS folder and
    // every CHAPTER_FILES file, so `validate_chapter_schema` accepts it.
    let tmp = tempfile::tempdir().unwrap();
    let chapter = tmp.path().join("chapter-01");
    for dir in crate::fs_guard::CHAPTER_DIRS {
        std::fs::create_dir_all(chapter.join(dir)).unwrap();
    }
    for file in crate::fs_guard::CHAPTER_FILES {
        std::fs::write(chapter.join(file), "# placeholder\n").unwrap();
    }

    let out = crate::commands::audit_web_edit(
        chapter.display().to_string(),
        "draft".to_string(),
        "ses_abc".to_string(),
        "a\n".to_string(),
        "b\n".to_string(),
    )
    .unwrap();
    let log = std::fs::read_to_string(chapter.join("decisions.qmd")).unwrap();
    assert_eq!(log.matches("[web edit]").count(), 1);
    assert!(log.contains(out.block.trim()));
    assert_eq!(out.fingerprint, crate::fs_guard::fingerprint(log.as_bytes()));
}
```

Put this test in `src-tauri/src/commands.rs`'s `#[cfg(test)] mod tests` if it has one, otherwise in `web_edit_audit.rs`'s test module (it may call `crate::commands::audit_web_edit` from either).

- [ ] **Step 2: Run it to verify it fails**

Run: `cd src-tauri && PATH=$HOME/.cargo/bin:$PATH cargo test --lib the_command_appends_exactly_one_block`
Expected: FAIL to compile — `crate::commands::audit_web_edit` does not exist.

- [ ] **Step 3: Add the command and the client wrapper**

```rust
#[tauri::command]
pub fn audit_web_edit(
    chapter_path: String,
    stage: String,
    session: String,
    before: String,
    after: String,
) -> AppResult<web_edit_audit::WebEditAudit> {
    web_edit_audit::audit_web_edit(Path::new(&chapter_path), &stage, &session, &before, &after)
}
```

```ts
export interface WebEditAudit {
  block: string
  fingerprint: string
}

/** Appends one unsigned `[web edit]` block for a direct pane write. */
export async function auditWebEdit(
  chapterPath: string,
  stage: string,
  session: string,
  before: string,
  after: string,
): Promise<WebEditAudit> {
  return invoke<WebEditAudit>('audit_web_edit', { chapterPath, stage, session, before, after })
}
```

- [ ] **Step 4: Run the test and the suite**

Run: `cd src-tauri && PATH=$HOME/.cargo/bin:$PATH cargo test --lib`
Expected: the new test passes and the suite is green.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/commands.rs src-tauri/src/lib.rs src-tauri/src/web_edit_audit.rs src/lib/api.ts
git commit -m "feat: expose audit_web_edit to the pane"
```

---

### Task 3: Audit every prose write from the pane

**Files:**
- Modify: `src/lib/stages.ts` (add `AUDITED_STAGES` and `isAuditedStage`)
- Modify: `src/lib/components/OpenCodePane.svelte:62-100` (the poller)

**Interfaces:**
- Consumes: `auditWebEdit` (Task 2), `readStageFile`, `docs.peek`, `sessionId`.
- Produces: `export const AUDITED_STAGES = ['scratchpad', 'results', 'draft', 'publish', 'present'] as const` and `export function isAuditedStage(value: Stage): value is (typeof AUDITED_STAGES)[number]`.

- [ ] **Step 1: Add the audited-stage set**

```ts
/** The prose stages the shared pane may write, and therefore must audit. */
export const AUDITED_STAGES = ['scratchpad', 'results', 'draft', 'publish', 'present'] as const

export function isAuditedStage(value: Stage): value is (typeof AUDITED_STAGES)[number] {
  return (AUDITED_STAGES as readonly string[]).includes(value)
}
```

- [ ] **Step 2: Rewrite the poller**

Replace the active-stage-only `check` with a loop over `AUDITED_STAGES`, keeping a cache `let seen = new Map<string, { fingerprint: string; text: string }>()` keyed by `` `${chapter.id}::${stage}` `` and cleared in the existing chapter `$effect`. Per stage:

1. `const file = await readStageFile(target.path, stage)`.
2. `const prev = seen.get(key)`; if absent, `seen.set(key, { fingerprint: file.fingerprint, text: file.text })` and continue (seeding is never audited).
3. If `prev.fingerprint === file.fingerprint`, continue.
4. If the docs entry is loaded and `docs.peek(target.id, stage)?.file?.fingerprint === file.fingerprint`, the app saved it: update `seen`, continue.
5. Otherwise an external write: if `sessionId` and `!attempted.has(file.fingerprint)`, `await auditWebEdit(target.path, stage, sessionId, prev.text, file.text)`; on error set `error = describeError(cause)` and `attempted.add(file.fingerprint)`; update `seen`.
6. Only when `stage === activeStage`, keep today's reload/conflict branch verbatim.

- [ ] **Step 3: Check it compiles**

Run: `npm run check`
Expected: 0 errors.

- [ ] **Step 4: Commit**

```bash
git add src/lib/stages.ts src/lib/components/OpenCodePane.svelte
git commit -m "feat: audit every prose write the pane makes"
```

---

### Task 4: Demo harness, QA and docs

**Files:**
- Modify: `src/demo.ts` (`audit_web_edit` case near line 545; hooks near line 1823)
- Modify: `tools/qa-opencode-shared.mjs`
- Modify: `docs/panels.md:87`, `docs/agent-bridge.md:209`, `docs/commands.md` (new command), `docs/roadmap.md:104-105`

**Interfaces:**
- Consumes: `auditWebEdit` (Task 2), the poller (Task 3).
- Produces: `window.__NUMTAC_DEMO__.audits(chapterId)` returning the recorded blocks, and `window.__NUMTAC_DEMO__.externalEdit(chapterId, stage, text)` writing the fixture and bumping its fingerprint.

- [ ] **Step 1: Add the demo cases**

`audit_web_edit` pushes `{ stage, session, before, after }` onto a `demoAudits` array and returns `{ block: '### Agent demo [web edit]', fingerprint: nextFingerprint() }`. `externalEdit(chapterId, stage, text)` replaces the fixture's `text`/`bytes`/`fingerprint` in `files` so the next poll sees a change. `appSave(chapterId, stage, text)` calls `docs.applyEdit(chapterId, stage, text)` then `await docs.save(chapterId, stage)` — the app's own save path. Expose all three on `window.__NUMTAC_DEMO__`, plus `audits: (chapterId: string) => demoAudits`.

- [ ] **Step 2: Add the QA assertions**

After the existing stage-switch assertions, in `tools/qa-opencode-shared.mjs` — note the external edit targets `draft` while ScratchPad is showing, which is the case the old poller missed:

```js
await openStage('ScratchPad')
await evaluate(`window.__NUMTAC_DEMO__.externalEdit('chapter-01', 'draft', 'edited by the agent\\n')`)
await waitFor(`window.__NUMTAC_DEMO__.audits('chapter-01').length === 1`, 5_000, 'an inactive-stage edit is audited')
await sleep(2_000)
assert.equal(await evaluate(`window.__NUMTAC_DEMO__.audits('chapter-01').length`), 1, 'the same edit was audited twice')

await evaluate(`window.__NUMTAC_DEMO__.appSave('chapter-01', 'draft', 'saved by the app\\n')`)
await sleep(2_000)
assert.equal(await evaluate(`window.__NUMTAC_DEMO__.audits('chapter-01').length`), 1, 'an app save was audited as a web edit')

// Before the chat reports a session id, a change is cached but not audited.
await evaluate(`document.querySelector('.opencode iframe').contentWindow.postMessage({ type: 'numtac-opencode-session', sessionId: null }, '*')`)
await evaluate(`window.__NUMTAC_DEMO__.externalEdit('chapter-01', 'draft', 'edited before the session id\\n')`)
await sleep(2_000)
assert.equal(await evaluate(`window.__NUMTAC_DEMO__.audits('chapter-01').length`), 1, 'an unattributed edit was audited')
console.log('audit: one block per external edit, none for a repeated poll, an app save, or a missing session id')
```

- [ ] **Step 3: Run the QA**

Run: `node tools/qa-opencode-shared.mjs /tmp/qa-audit.png`
Expected: the four existing lines plus `audit: one block per external edit, none for a repeated poll, an app save, or a missing session id`.

- [ ] **Step 4: Update the docs**

- `docs/panels.md:87`: replace "are not yet appended to `decisions.qmd`; auditing direct edits remains an open item" with the block shape and the five audited stages.
- `docs/agent-bridge.md:209`: same for "not yet audited".
- `docs/commands.md`: add `## audit_web_edit` next to `read_stage_file`, with the four arguments and the block it appends.
- `docs/roadmap.md:104-105`: drop "Direct web UI writes are not yet audited; that is the remaining gap", and mark the audit bullet in that section as implemented.

- [ ] **Step 5: Commit**

```bash
git add src/demo.ts tools/qa-opencode-shared.mjs docs/panels.md docs/agent-bridge.md docs/commands.md docs/roadmap.md
git commit -m "test: cover the web-edit audit and document it"
```

---

### Task 5: Full verification and a fresh bundle

**Files:** none changed.

- [ ] **Step 1: Run everything**

Run: `npm run check`
Run: `cd src-tauri && PATH=$HOME/.cargo/bin:$PATH cargo test --lib`
Run: `node tools/qa-opencode-shared.mjs /tmp/qa-final.png`
Run: `node tools/qa-scratchpad.mjs /tmp/qa-final-scratch.png`
Expected: 0 check errors, all Rust tests pass, both QAs exit 0.

- [ ] **Step 2: Build**

Run: `PATH=$HOME/.cargo/bin:$PATH npm run tauri build`
Expected: bundle at `src-tauri/target/release/bundle/macos/NumTacStudio.app`; the `rust-objcopy`/`libLLVM.dylib` warning is non-fatal.

- [ ] **Step 3: Report, do not relaunch**

Check for running app/agent/HPC work first. Relaunch only if the scientist says no runs are active; otherwise report the new bundle path and PID of the running instance.

---

## Manual check after landing

Open a real chapter, ask the pane to edit `draft.qmd`, and read the appended block in `decisions.qmd`. Then press ⌘S in the app on the same file and confirm no second block appears.
