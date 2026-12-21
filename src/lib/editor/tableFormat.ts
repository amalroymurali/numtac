// Pretty-print Markdown pipe tables so their columns line up in source mode.
// The buffer stays plain Markdown: only whitespace inside table rows changes.

const TABLE_SEPARATOR =
  /^\s*(?:>\s?)*\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)*\|?\s*$/

interface ParsedRow {
  prefix: string
  outer: boolean
  cells: string[]
}

/** Splits one pipe row, ignoring escaped pipes and pipes inside inline code. */
function splitCells(body: string): string[] {
  const cells: string[] = []
  let current = ''
  let inCode = false

  for (let index = 0; index < body.length; index += 1) {
    const char = body[index]
    if (char === '`') {
      inCode = !inCode
      current += char
      continue
    }
    if (char === '\\' && index + 1 < body.length) {
      current += char + body[index + 1]
      index += 1
      continue
    }
    if (char === '|' && !inCode) {
      cells.push(current)
      current = ''
      continue
    }
    current += char
  }
  cells.push(current)
  return cells
}

function parseRow(line: string): ParsedRow | null {
  if (!line.includes('|')) return null
  const prefix = line.match(/^\s*(?:>\s?)*/)?.[0] ?? ''
  const rest = line.slice(prefix.length)
  const trimmed = rest.trim()
  if (trimmed === '') return null
  const outer = trimmed.startsWith('|') && trimmed.endsWith('|')
  const body = outer ? trimmed.slice(1, -1) : trimmed
  let cells = splitCells(body)
  if (outer && cells.length > 1) {
    // `| a | b |` has no empty cells after slicing the outer pipes, but a
    // trailing untrimmed split can still leave an empty edge cell.
    if (cells[0] === '') cells = cells.slice(1)
    if (cells[cells.length - 1] === '') cells = cells.slice(0, -1)
  }
  return { prefix, outer, cells: cells.map((cell) => cell.trim()) }
}

function separatorCell(cell: string, width: number): string {
  const left = cell.startsWith(':')
  const right = cell.endsWith(':')
  const colons = (left ? 1 : 0) + (right ? 1 : 0)
  const dashes = Math.max(3, width - colons)
  const core = '-'.repeat(dashes)
  return `${left ? ':' : ''}${core}${right ? ':' : ''}`
}

function separatorWidth(cell: string): number {
  const left = cell.startsWith(':')
  const right = cell.endsWith(':')
  return 3 + (left ? 1 : 0) + (right ? 1 : 0)
}

function cellWidth(value: string): number {
  return Array.from(value).length
}

function padCell(value: string, width: number): string {
  return value + ' '.repeat(Math.max(0, width - cellWidth(value)))
}

function renderRow(row: ParsedRow, cells: string[], widths: number[]): string {
  const rendered = cells.map((cell, index) => padCell(cell, widths[index]))
  if (!row.outer) rendered[rendered.length - 1] = rendered[rendered.length - 1].trimEnd()
  const inner = rendered.join(' | ')
  return `${row.prefix}${row.outer ? `| ${inner} |` : inner}`
}

function formatBlock(rows: string[]): string[] {
  const parsed = rows.map((row) => parseRow(row))
  if (parsed.some((row) => row === null)) return rows
  const first = parsed[0] as ParsedRow
  if (!first.outer && first.cells.length < 2) return rows
  const columnCount = first.cells.length
  if (parsed.some((row) => (row as ParsedRow).cells.length !== columnCount)) return rows

  const body = parsed as ParsedRow[]
  const widths = Array.from({ length: columnCount }, (_, column) => {
    const content = Math.max(...body.map((row) => cellWidth(row.cells[column])))
    const separatorMin = separatorWidth(body[1].cells[column])
    return Math.max(content, separatorMin)
  })

  return body.map((row, index) => {
    if (index === 1) {
      const cells = row.cells.map((cell, column) => separatorCell(cell, widths[column]))
      return renderRow(row, cells, widths)
    }
    return renderRow(row, row.cells, widths)
  })
}

export interface TableEdit {
  from: number
  to: number
  insert: string
}

/** Formats only the table block that contains `offset`, if it needs changes. */
export function formatTableAt(markdown: string, offset: number): TableEdit | null {
  const lines = markdown.split('\n')
  const starts: number[] = []
  let cursor = 0
  for (const line of lines) {
    starts.push(cursor)
    cursor += line.length + 1
  }
  let index = 0
  let inFrontmatter = lines[0]?.trim() === '---'
  let fence: string | null = null

  if (inFrontmatter) index = 1

  while (index < lines.length) {
    const line = lines[index]
    if (inFrontmatter) {
      if (line.trim() === '---') inFrontmatter = false
      index += 1
      continue
    }
    const fenceMatch = line.match(/^\s*(```|~~~)/)
    if (fenceMatch) {
      if (fence === null) fence = fenceMatch[1]
      else if (fence === fenceMatch[1]) fence = null
      index += 1
      continue
    }
    if (fence !== null) {
      index += 1
      continue
    }
    const next = lines[index + 1]
    const looksLikeTable =
      line.includes('|') && next !== undefined && next.includes('|') && TABLE_SEPARATOR.test(next)
    if (!looksLikeTable) {
      index += 1
      continue
    }
    let end = index + 2
    while (end < lines.length && lines[end].trim() !== '' && lines[end].includes('|')) {
      end += 1
    }
    const from = starts[index]
    const to = starts[end - 1] + lines[end - 1].length
    if (offset >= from && offset <= to) {
      const original = lines.slice(index, end)
      const formatted = formatBlock(original)
      if (formatted.join('\n') === original.join('\n')) return null
      return { from, to, insert: formatted.join('\n') }
    }
    index = end
  }
  return null
}

export function formatTables(markdown: string): string {
  const lines = markdown.split('\n')
  const output: string[] = []
  let index = 0
  let inFrontmatter = lines[0]?.trim() === '---'
  let fence: string | null = null

  if (inFrontmatter) {
    output.push(lines[0])
    index = 1
  }

  while (index < lines.length) {
    const line = lines[index]
    if (inFrontmatter) {
      output.push(line)
      if (line.trim() === '---') inFrontmatter = false
      index += 1
      continue
    }

    const fenceMatch = line.match(/^\s*(```|~~~)/)
    if (fenceMatch) {
      if (fence === null) fence = fenceMatch[1]
      else if (fence === fenceMatch[1]) fence = null
      output.push(line)
      index += 1
      continue
    }
    if (fence !== null) {
      output.push(line)
      index += 1
      continue
    }

    const next = lines[index + 1]
    const looksLikeTable = line.includes('|') && next !== undefined && next.includes('|') && TABLE_SEPARATOR.test(next)
    if (!looksLikeTable) {
      output.push(line)
      index += 1
      continue
    }

    let end = index + 2
    while (end < lines.length && lines[end].trim() !== '' && lines[end].includes('|')) {
      end += 1
    }
    output.push(...formatBlock(lines.slice(index, end)))
    index = end
  }

  return output.join('\n')
}
