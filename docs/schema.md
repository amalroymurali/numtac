# Chapter schema (closed)

Source of truth: `src-tauri/src/fs_guard.rs`. Both constants and the validator
live there; nothing else may redefine the list.

## A chapter root contains exactly

| Entry | Kind | Required |
| ----- | ---- | -------- |
| `instruct.qmd` | file | yes |
| `workbench.qmd` | file | yes |
| `results.qmd` | file | yes |
| `draft.qmd` | file | yes |
| `publish.qmd` | file | yes |
| `present.qmd` | file | yes |
| `code/` | folder | yes |
| `data/` | folder | yes |
| `plots/` | folder | yes |

Anything else — a stray `notes.txt`, a `.bak` copy, an `archive/` folder, a
symlink standing in for a file — is a **violation**. Symlinks are not followed:
a chapter root must hold real files and real folders.

## A study root contains

- zero or more chapter folders (any name; `chapter-NN` sorts by its number),
- optionally `_site/`, the generated site (never hand-edited, never indexed),
- nothing else is part of the model. Hidden entries (`.DS_Store`, `.git`) are
  skipped; other stray files are reported as non-fatal warnings in the status bar.

## Violation kinds

| Kind | Meaning |
| ---- | ------- |
| `missingFile` | one of the six `.qmd` files is absent |
| `missingDir` | one of the three folders is absent |
| `unexpectedEntry` | an entry outside the nine legal names |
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
