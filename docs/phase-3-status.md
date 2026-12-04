# Phase 3 — status report

Date: 2026-12-04 · Build: 0.1.0 · Schema revision: 1

Scope: figure provenance — every figure in `results.qmd` must resolve to a file
under `plots/` and name the data dump in `data/` that produced it.

## Implemented

| Item | Where |
| ---- | ----- |
| Figure parser for `![caption](src){#fig-id}` | `src-tauri/src/provenance.rs` |
| Plot resolution confined to `plots/` | `provenance::resolve_inside` |
| Data-dump detection in the caption | `provenance::declared_data_dump` |
| Report: per-figure status, problems, unreferenced plots, data files | `ProvenanceReport` |
| Validation on save of `results.qmd` | `commands::save_stage_file` → `SaveOutcome` |
| Validation on demand | `commands::check_provenance` |
| Provenance tab in the results stage | `src/lib/components/ProvenancePanel.svelte` |
| "Name this dump" helper | `ProvenancePanel.svelte` → `docs.applyEdit` |

## Rules

A figure is **ok** only when both halves resolve:

1. **Plot.** `src` is relative, `chapter/<src>` canonicalises to a regular file,
   and that path is inside `<chapter>/plots`. Absolute paths, `..` escapes and
   symlinks pointing out of `plots/` are rejected.
2. **Data dump.** The caption must name a file in `data/`, either explicitly as
   `` `data/<file>` `` or by naming a file that exists there. The named file must
   exist and resolve inside `<chapter>/data`.

The report also lists plot files that no figure references and every file in
`data/` (which feeds the fix helper).

## Where validation runs

- **On save**: saving `results.qmd` returns a `SaveOutcome { file, provenance }`
  — the backend re-parses and re-validates the bytes it just wrote. The panel
  updates from that report without a second round-trip.
- **On demand**: `check_provenance` backs the *Re-check* button and the first
  load of the provenance tab.

A save is **not** blocked by a failing figure. The instruction set requires
validation to run, not to refuse the write; blocking would make it impossible to
write the figure before the data dump exists, and the status is visible in the
panel and refreshed on every save.

## The fix helper

When a caption names no data dump, the panel lists the files actually present in
`data/`; picking one splices `` (data: `<file>`) `` into the caption at the
offsets the backend reported. The splice is a buffer edit — the document stays
the single source of truth, the change is marked dirty, and it is only written by
the normal save path.

Caption spans are **UTF-16 offsets**, so JavaScript string slicing is exact even
with non-BMP characters.

## Deviations

None. One documented decision: the caption is parsed as written (inline maths and
backticks stay raw in the panel). Rendering the caption would require the
Markdown pipeline in Rust, which is not worth duplicating for a status list.

## Verification

```sh
cd numtac-app/src-tauri && cargo test    # 54 tests
cd numtac-app && npm run check           # svelte-check: 0 errors, 0 warnings
cd numtac-app && npm run tauri build     # release .app
```

Observed on this machine (2026-12-04):

- `cargo test` → 44 unit + 2 fixture + 3 payload-shape + 5 HTTP tests pass. The
  provenance tests cover: caption/id/span parsing, a valid figure, a bare data
  file name, a missing plot, a plot resolving outside `plots/`, a caption with no
  data dump, a data dump that does not exist, unreferenced plots and the
  available-data list, and that a plain link is not mistaken for a figure.
- `npm run check` → 0 errors, 0 warnings.
- Rendered states inspected in the harness: the clean report (`1 ok`, plot and
  data both resolved) and the failing report (`0 ok`, `1 problem`, `DATA not
  named`, the problem text, and the fix row with the `data/` file list).
- Applying the helper through the real UI: the buffer grew from 371 to 404 bytes
  (+33 = the inserted `` (data: `data/re180-profile.csv`) ``), the editor showed
  the new caption, the docbar switched to `● unsaved`, and the panel flagged the
  report as stale.

Manual check:

1. Open `samples/demo-study`, `chapter-01`, `Results`, tab **Provenance**.
2. The single figure shows `plot plots/velocity-profile.html` and
   `data data/re180-profile.csv`, both green, with `1 ok`.
3. Remove the data reference from the caption, press `⌘S`: the panel reports the
   problem as part of the save, and the fix row appears.
4. Pick a file and press *Name this dump*: the caption is updated in the editor,
   the document becomes dirty, and saving clears the problem.
