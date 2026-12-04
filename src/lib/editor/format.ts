// Pure Markdown edits for the editor toolbar.
//
// Each function takes the current document and selection and returns the
// smallest replacement plus the selection to restore. Keeping this separate
// from CodeMirror makes the behaviour testable and keeps `QmdEditor` thin.

import type { EditorHandle } from './handle'

export interface TextEdit {
  from: number
  to: number
  insert: string
  /** Selection after the edit, as absolute offsets in the new document. */
  selectFrom: number
  selectTo: number
}

export type LinePrefix = 'bullet' | 'numbered' | 'task' | 'quote'

function lineStart(doc: string, offset: number): number {
  return doc.lastIndexOf('\n', Math.max(0, offset - 1)) + 1
}

function lineEnd(doc: string, offset: number): number {
  const end = doc.indexOf('\n', offset)
  return end === -1 ? doc.length : end
}

/** The full lines touched by a selection, without their trailing newline. */
function blockBounds(doc: string, from: number, to: number): { start: number; end: number } {
  return { start: lineStart(doc, from), end: lineEnd(doc, to) }
}

function leadingIndent(line: string): string {
  return line.match(/^\s*/)?.[0] ?? ''
}

const PREFIXES: Record<
  LinePrefix,
  { add: string; remove: RegExp; strip: RegExp }
> = {
  bullet: {
    add: '- ',
    remove: /^[-*+]\s+/,
    strip: /^(?:[-*+]\s+(?:\[[ xX]\]\s+)?|\d+[.)]\s+)/,
  },
  numbered: {
    add: '1. ',
    remove: /^\d+[.)]\s+/,
    strip: /^(?:[-*+]\s+(?:\[[ xX]\]\s+)?|\d+[.)]\s+)/,
  },
  task: {
    add: '- [ ] ',
    remove: /^[-*+]\s+\[[ xX]\]\s+/,
    strip: /^(?:[-*+]\s+(?:\[[ xX]\]\s+)?|\d+[.)]\s+)/,
  },
  quote: {
    add: '> ',
    remove: /^>\s?/,
    strip: /^>\s?/,
  },
}

/** Wraps the selection (or inserts a placeholder) in a pair of markers. */
export function wrapSelection(
  doc: string,
  from: number,
  to: number,
  before: string,
  after: string,
  placeholder: string,
): TextEdit {
  if (from === to) {
    const insert = `${before}${placeholder}${after}`
    return {
      from,
      to,
      insert,
      selectFrom: from + before.length,
      selectTo: from + before.length + placeholder.length,
    }
  }

  const selected = doc.slice(from, to)
  if (
    selected.length >= before.length + after.length &&
    selected.startsWith(before) &&
    selected.endsWith(after)
  ) {
    const inner = selected.slice(before.length, selected.length - after.length)
    return { from, to, insert: inner, selectFrom: from, selectTo: from + inner.length }
  }

  const insert = `${before}${selected}${after}`
  return {
    from,
    to,
    insert,
    selectFrom: from + before.length,
    selectTo: from + before.length + selected.length,
  }
}

/** Turns the selected lines into a heading, or back into a paragraph. */
export function setHeading(doc: string, from: number, to: number, level: number): TextEdit {
  const { start, end } = blockBounds(doc, from, to)
  const block = doc.slice(start, end)
  const next = block
    .split('\n')
    .map((line) => {
      const indent = leadingIndent(line)
      const body = line.slice(indent.length)
      if (body.trim() === '') return line
      const stripped = body.replace(/^#{1,6}\s+/, '')
      return level > 0 ? `${indent}${'#'.repeat(level)} ${stripped}` : `${indent}${stripped}`
    })
    .join('\n')

  return { from: start, to: end, insert: next, selectFrom: start, selectTo: start + next.length }
}

/** Adds or removes a list/quote prefix on every selected line. */
export function toggleLinePrefix(
  doc: string,
  from: number,
  to: number,
  kind: LinePrefix,
): TextEdit {
  const spec = PREFIXES[kind]
  const { start, end } = blockBounds(doc, from, to)
  const block = doc.slice(start, end)
  const lines = block.split('\n')
  const meaningful = lines.filter((line) => line.trim() !== '')
  const allHave = meaningful.length > 0 && meaningful.every((line) => {
    const indent = leadingIndent(line)
    return spec.remove.test(line.slice(indent.length))
  })

  const next = lines
    .map((line) => {
      const indent = leadingIndent(line)
      const body = line.slice(indent.length)
      if (body.trim() === '') return line
      if (allHave) return indent + body.replace(spec.remove, '')
      return indent + spec.add + body.replace(spec.strip, '')
    })
    .join('\n')

  return { from: start, to: end, insert: next, selectFrom: start, selectTo: start + next.length }
}

/** Inserts a block at the cursor, padded with blank lines when needed. */
function insertBlock(
  doc: string,
  at: number,
  block: string,
  selectOffset: number,
  selectLength: number,
): TextEdit {
  const before = doc.slice(0, at)
  const after = doc.slice(at)
  const prefix =
    before === '' || before.endsWith('\n\n') ? '' : before.endsWith('\n') ? '\n' : '\n\n'
  const suffix =
    after === '' || after.startsWith('\n\n') ? '' : after.startsWith('\n') ? '\n' : '\n\n'
  const insert = prefix + block + suffix
  const base = at + prefix.length
  return {
    from: at,
    to: at,
    insert,
    selectFrom: base + selectOffset,
    selectTo: base + selectOffset + selectLength,
  }
}

/** Inserts `[text](url)` and selects the part to replace first. */
export function insertLink(doc: string, from: number, to: number): TextEdit {
  const selected = doc.slice(from, to)
  if (selected) {
    const insert = `[${selected}](url)`
    return {
      from,
      to,
      insert,
      selectFrom: from + selected.length + 3,
      selectTo: from + selected.length + 6,
    }
  }

  return { from, to, insert: '[text](url)', selectFrom: from + 1, selectTo: from + 5 }
}

/** Inserts a pipe table with the requested total rows (header included). */
export function insertTable(
  doc: string,
  from: number,
  _to: number,
  rows: number,
  columns: number,
): TextEdit {
  const totalRows = Math.max(2, Math.round(rows))
  const cols = Math.max(1, Math.round(columns))
  const header = `| ${Array.from({ length: cols }, (_, index) => `Column ${index + 1}`).join(' | ')} |`
  const separator = `| ${Array.from({ length: cols }, () => '---').join(' | ')} |`
  const body = Array.from({ length: totalRows - 1 }, () =>
    `| ${Array.from({ length: cols }, () => 'Cell').join(' | ')} |`,
  )
  const block = [header, separator, ...body].join('\n')
  return insertBlock(doc, from, block, 2, 'Column 1'.length)
}

/** Inserts a horizontal rule. */
export function insertRule(doc: string, from: number, _to: number): TextEdit {
  return insertBlock(doc, from, '---', 3, 0)
}

/** Inserts a fenced code block and selects its placeholder body. */
export function insertCodeBlock(doc: string, from: number, _to: number): TextEdit {
  const block = '```text\ncode\n```'
  return insertBlock(doc, from, block, 8, 4)
}

/** Inserts a display-math block and selects its placeholder. */
export function insertMathBlock(doc: string, from: number, _to: number): TextEdit {
  const block = '$$\nmath\n$$'
  return insertBlock(doc, from, block, 3, 4)
}

/** Applies an edit to a mounted CodeMirror editor. */
export function applyEdit(handle: EditorHandle, edit: TextEdit): void {
  handle.replaceRange(edit.from, edit.to, edit.insert)
  handle.selectRange(edit.selectFrom, edit.selectTo)
}
