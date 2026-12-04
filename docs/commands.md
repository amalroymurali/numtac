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
| `warnings` | `string[]` | non-fatal observations about the root |
| `scannedAtMs` | number | Unix epoch milliseconds of the scan |

`ChapterEntry`: `{ id, ordinal, path, title, status }`, where `status` is
`{state:'valid'}` or `{state:'invalid', violations: Violation[]}` — see
`docs/schema.md`.

Errors: `notFound`, `notADirectory`, `io`.

## `read_stage_file`

Reads one of the six stage files verbatim. Read-only; the file name comes from
the closed schema, never from the caller.

```ts
readStageFile(chapterPath: string, stage: string): Promise<StageFile>
```

`StageFile`: `{ path, stage, text, bytes, modifiedAtMs }`.

Errors: `unknownStage`, `notADirectory`, `notFound`, `wrongType`, `notUtf8`,
`io`. Non-UTF-8 files are refused rather than lossily converted, so a later
lossless save can never corrupt bytes.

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
| only the six schema file names can be written | `unknownStage` |
| `workbench.qmd` is append-only | `appendOnly` |
| the chapter must still match the closed schema | `invalidChapter` |
| the fingerprint must match what was read | `conflict` |
| the bytes read back must equal the bytes written | `verifyFailed` |

The write goes to a scratch file inside `code/` and is renamed over the target,
so the chapter root never holds an entry outside the schema and a partial write
is never observable.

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

Parses the `## Decision …` blocks of a chapter's `workbench.qmd`.

```ts
listDecisions(chapterPath): Promise<Decision[]>
```

`Decision`: `{ id, heading, timestamp, status, action, parameters, signature,
signedBy, signedAt, line, raw }`. `status` comes from the heading brackets and
defaults to `UNMARKED`; unknown keys are ignored, so a malformed block never
hides its neighbours.

## `append_workbench_entry`

Appends one entry at the very end of `workbench.qmd`; history is never rewritten.

```ts
appendWorkbenchEntry(chapterPath, markdown): Promise<AppendResult>
```

`AppendResult`: `{ bytesAppended, totalBytes, fingerprint, modifiedAtMs }`.
The backend opens the file in append mode, then re-reads it and verifies that
the previous bytes are still a prefix. Errors: `emptyEntry`, `invalidChapter`,
`notFound`, `appendOnly`, `io`.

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

## `app_info`

```ts
appInfo(): Promise<AppInfo>   // { name, version, schemaVersion }
```

# Plot server HTTP surface

Bound to `127.0.0.1` on an ephemeral port; never exposed to the network.

| Route | Behaviour |
| ----- | --------- |
| `GET /health` | `200 ok` |
| `GET /plots/{chapter}/{*path}` | the file, with `Content-Type` by extension, `Cache-Control: no-store`, `X-Content-Type-Options: nosniff` |

`resolve_plot` canonicalises `<root>/<chapter>/plots/<path>` and requires the
result to stay inside that plots folder. Symlinks are followed by
`canonicalize`, so a link cannot smuggle in a file from elsewhere.

| Situation | Status |
| --------- | ------ |
| file inside `plots/` | 200 |
| `..`, absolute path, or symlink escaping `plots/` | 403 |
| unsafe chapter segment (`.`, `..`, empty, contains `/`) | 400 |
| unknown chapter or missing file | 404 |
