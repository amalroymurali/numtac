# Chapter schema (closed)

Source of truth: `src-tauri/src/fs_guard.rs`. Both constants and the validator
live there; nothing else may redefine the list.

## A chapter root contains exactly

| Entry | Kind | Required |
| ----- | ---- | -------- |
| `instruct.qmd` | file | yes |
| `decisions.qmd` | file | yes |
| `scratchpad.qmd` | file | yes |
| `results.qmd` | file | yes |
| `draft.qmd` | file | yes |
| `publish.qmd` | file | yes |
| `present.qmd` | file | yes |
| `dashboard.html` | file | yes |
| `code/` | folder | yes |
| `data/` | folder | yes |
| `plots/` | folder | yes |

Anything else — a stray `notes.txt`, a `.bak` copy, an `archive/` folder, a
symlink standing in for a file — is a **violation**. Symlinks are not followed:
a chapter root must hold real files and real folders.

The one exception is `.DS_Store`: macOS writes it when Finder browses a folder,
so it is **ignored** rather than allowed. Every other extra entry, including
other hidden files, is still a violation.

## A study root contains

- zero or more chapter folders (any name; `chapter-NN` sorts by its number),
- optionally `_site/`, the generated site (never hand-edited, never indexed),
- nothing else is part of the model. Hidden entries (`.DS_Store`, `.git`) are
  skipped; other stray files are reported as non-fatal warnings in the status bar.

`_site/<chapter>/` also holds the generated Present deck
(`present-master.qmd`, `present-slides-N.qmd`, `present-manifest.json`,
`present-master.html`). Those are derived files; the chapter's `present.qmd`
remains the source and the chapter root stays closed.

## Violation kinds

| Kind | Meaning |
| ---- | ------- |
| `missingFile` | one of the eight files is absent |
| `missingDir` | one of the three folders is absent |
| `unexpectedEntry` | an entry outside the eleven legal names |
| `wrongType` | a legal name exists but as the wrong kind of entry |
| `unreadable` | the folder or an entry could not be read |

## Discovery rules

1. A folder that fails validation is **still listed**, flagged invalid, with the
   complete violation list. It is never silently dropped.
2. An invalid chapter is never opened by the UI, and later phases will refuse to
   write into it.
3. `ordinal` comes from a trailing number in the folder name (`chapter-07` → 7);
   otherwise it is the alphabetical position.
4. `title` is read from the `instruct.qmd` YAML frontmatter (`title:`), and
   falls back to the folder name.

## The decisions log

`decisions.qmd` is an append-only Markdown file. Each entry starts with a
level-2 heading and carries its metadata as a list:

```markdown
## Surprise 2026-12-04T09:30:00Z [SIGNED]
- kind: surprise
- id: 9c4e2a11
- action: The inlet profile was flipped in the first Re_tau = 395 attempt
- parameters: {"severity": "high"}
- signature: <hex>
- signed-by: roymurali
- signed-at: 2026-12-04T09:30:00Z
```

- The heading is `## Surprise …` or `## Decision …`; the parser also uses the
  `kind:` line, and an unmarked block defaults to `decision`.
- `status` is the bracketed token (`PROPOSED`, `SIGNED`, `REJECTED`,
  `DEFERRED`, `POSTPONED`). A status change is a new signed block; the old one
  is never rewritten.
- The signature covers the kind, id, action, parameters and timestamp. Blocks
  written before the kind field existed are verified with the legacy canonical
  form.
- `### Agent …` blocks record runs and drafts and are never signed.
- Only `decision` blocks with a verified `SIGNED` signature can be run.

## The dashboard

`dashboard.html` is a plain HTML page in the chapter root. It is not a stage
file: it is never read through `read_stage_file` and never saved through
`save_stage_file`. The preview server serves it at:

```
http://127.0.0.1:<port>/dashboard/<chapter>
```

The chapter name must be one safe path segment, and the resolved file must stay
inside that chapter folder. Plot references from the page use
`/plots/<chapter>/<file>`.
