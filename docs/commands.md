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
