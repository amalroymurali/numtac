# Phase 2 — status report

Date: 2026-12-03 · Build: 0.1.0 · Schema revision: 1

Scope: lossless editing, the write side of `fs_guard`, the append-only workbench
writer, and the decisions table.

## Implemented

| Item | Where |
| ---- | ----- |
| Editable CodeMirror source (was read-only) | `src/lib/components/QmdEditor.svelte` |
| Buffer → preview while typing, debounced | `src/lib/docs.svelte.ts`, `QmdPreview.svelte` |
| Dirty tracking, `⌘S`, Save button, "Saved" notice | `StageWorkspace.svelte`, `App.svelte` |
| Byte-for-byte save with optimistic locking | `fs_guard::save_stage_file` |
| Atomic replace via a scratch file in `code/` | `fs_guard::write_atomic` |
| Read-back verification of the written bytes | `fs_guard::save_stage_file` |
| `workbench.qmd` refused by the save path | `fs_guard::save_stage_file` |
| Append-only writer with prefix verification | `workbench_log::append` |
| Decision block parser | `workbench_log::parse_decisions` |
| Decisions table (read-only actions) | `WorkbenchStage.svelte` |
| Rendered append-only log + append box | `WorkbenchStage.svelte` |

## How the invariants are enforced

**Byte-identical round-trip.** The editor's buffer *is* the file content: the
frontend never parses or re-serialises Markdown. `save_stage_file` writes the
exact bytes, then reads the file back and compares the whole byte vector; a
mismatch is reported as `verifyFailed` and the file is not left half-written
because the replace is a `rename(2)`.

**Closed schema.** The write path can only target the six names from
`CHAPTER_FILES` — there is no API that creates, renames or deletes anything. The
scratch file is created inside `code/` and renamed over the target, so the
chapter root never contains an entry outside the schema, not even transiently.
A chapter that already violates the schema is refused (`invalidChapter`).

**Append-only workbench.** `workbench.qmd` cannot be saved through the normal
path (`appendOnly`). `workbench_log::append` opens the file in append mode, so
the kernel cannot place the write anywhere but the end, and then re-reads the
whole file to prove the previous bytes are still a prefix of the new content.
The separator (`\n` vs `\n\n`) depends on how the file currently ends.

**Optimistic locking.** Every read returns a `fingerprint` (FNV-1a 64, a
change-detection token, not a security hash). A save must present the
fingerprint it read; if the file changed on disk in the meantime the save is
refused as `conflict` and the UI offers "Reload from disk" instead of silently
overwriting someone else's work.

## Deviations

None. Two documented decisions:

- The fingerprint is FNV-1a rather than SHA-256. It only has to detect change,
  and the cryptographic hash arrives with decision signing in phase 4, where a
  real HMAC is required anyway.
- The editor keeps its own `EditorState` per document and only accepts external
  text when `revision` changes, so a keystroke can never race with a reload.

## Verification

```sh
cd numtac-app/src-tauri && cargo test    # 45 tests
cd numtac-app && npm run check           # svelte-check: 0 errors, 0 warnings
cd numtac-app && npm run tauri build     # release .app
```

Observed on this machine (2026-12-03):

- `cargo test` → 35 unit + 2 fixture + 3 payload-shape + 5 HTTP tests pass.
  The save tests cover CRLF, tabs, trailing spaces, non-ASCII and a missing
  final newline; a stale fingerprint; a refused `workbench.qmd`; a refused
  invalid chapter; and that the chapter root listing is unchanged after a save.
- `npm run check` → 0 errors, 0 warnings.
- Driven through the Chrome DevTools Protocol against the demo harness:
  typing ` (edited)` set `● unsaved`, grew the document from 978 to 987 bytes
  and updated the preview; clicking Save produced `Saved`, cleared the dirty
  flag, disabled the button and reported no error.
- Same harness, workbench stage: appending `QA appended note` grew the log from
  799 to 817 bytes, the note appeared in the rendered log, the decisions table
  still showed both blocks, and no error was raised.

Manual check:

1. Open `samples/demo-study`, `chapter-01`, `Draft`.
2. Type in the source: the preview follows within ~120 ms and the docbar shows
   `● unsaved`.
3. Press `⌘S`: the docbar shows `Saved`, the dot disappears.
4. Edit the file in another editor, then press `⌘S` here: the save is refused
   with a conflict message and a *Reload from disk* button.
5. `Workbench`: two decision blocks (one `SIGNED`, one `REJECTED`), the
   append-only log, and the append box. Appending scrolls to the new entry.
