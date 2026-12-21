# Markdown table alignment — design

## Intent

Make raw Markdown pipe tables readable in the editor: pad cells with spaces
so every `|` lines up in columns, while keeping the `.qmd` file valid Markdown.

## Behaviour

- A pure formatter walks the document outside YAML frontmatter and fenced
  code blocks, finds pipe tables (header + separator row + body rows), splits
  cells on unescaped pipes outside inline code spans, and re-emits each table
  with columns padded to the widest cell.
- The separator row keeps its alignment colons (`:---`, `---:`, `:---:`), is
  at least three dashes wide, and is padded to the same column widths.
- **On save** (⌘S or Save button) the document's tables are aligned before
  the buffer is written to disk; the change is included in that save.
- A **Format tables** button in the prose format bar aligns the tables
  immediately in the editor and is undoable with ⌘Z.
- Everything else in the buffer is left byte-for-byte unchanged.

## Alternatives considered

- Visual-only tab stops: no file change, but fragile with long cells and
  cursor mapping.
- Automatic reformatting while typing: risks fighting the cursor and making
  edits while the user is still in a cell.

## Size

Small change: one pure formatter module with tests, a toolbar button and a
save hook.
