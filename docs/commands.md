# Tauri command contracts

Every command is declared in `src-tauri/src/commands.rs` and wrapped in
`src/lib/api.ts`. Errors are returned as `StudyError` and thrown as values by
`invoke`, so the frontend narrows them with `isStudyError`.

## `open_study`

Validates a study root and returns its chapter index. Read-only: it never
creates, renames, deletes or writes anything.

```ts
openStudy(path: string): Promise<StudyIndex>
```

Request:

| Field | Type | Notes |
| ----- | ---- | ----- |
| `path` | string | absolute path to the study root |

Response `StudyIndex`:

| Field | Type | Notes |
| ----- | ---- | ----- |
| `root` | string | canonicalised absolute path |
| `name` | string | last path component |
| `chapters` | `ChapterEntry[]` | sorted by `ordinal`, then `id` |
| `warnings` | `string[]` | non-fatal observations (e.g. a stray file at the root) |
| `scannedAtMs` | number | Unix epoch milliseconds of the scan |

`ChapterEntry`:

| Field | Type | Notes |
| ----- | ---- | ----- |
| `id` | string | folder name, e.g. `chapter-01` |
| `ordinal` | number | 1-based; trailing number of the folder name, else alphabetical position |
| `path` | string | absolute chapter path |
| `title` | string \| null | `title:` from `instruct.qmd` frontmatter |
| `status` | `{state:'valid'}` \| `{state:'invalid', violations: Violation[]}` | see `docs/schema.md` |

Errors:

| `code` | When |
| ------ | ---- |
| `notFound` | the path does not exist |
| `notADirectory` | the path exists but is a file |
| `io` | the root could not be canonicalised or listed |

## `app_info`

Static build information, used by the About panel in later phases.

```ts
appInfo(): Promise<AppInfo>   // { name, version, schemaVersion }
```
