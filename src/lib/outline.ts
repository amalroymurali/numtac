/** Markdown heading extraction for the editor outline. */

/** One heading found in a Markdown document. */
export interface Heading {
  level: number
  text: string
  /** UTF-16 offset of the heading's first character. */
  offset: number
  /** 1-based line number. */
  line: number
}

/** A figure embedded in the document. */
export interface FigureEntry {
  kind: 'plot' | 'image'
  label: string
  source: string
  /** UTF-16 offset of the figure line. */
  offset: number
  /** 1-based line number. */
  line: number
}

/** A heading or figure entry plus its nested children. */
export interface OutlineNode extends Heading {
  /** Stable-enough key for the collapse state. */
  key: string
  children: OutlineNode[]
  /** Headings use their level; figures are marked image/plot. */
  kind: 'heading' | 'plot' | 'image'
  /** Plot/image source for figure rows. */
  source?: string
}

const ATX = /^ {0,3}(#{1,6})[ \t]+(.*)$/
const SETEXT = /^ {0,3}(=+|-+)[ \t]*$/
const FENCE = /^ {0,3}(```|~~~)/
const FRONTMATTER = /^---[ \t]*$/

/** Removes the inline Markdown that would make a heading row noisy. */
function plain(text: string): string {
  return text
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
    .replace(/<[^>]+>/g, '')
    // Keep underscores: `Re_tau` is a name, not emphasis.
    .replace(/[`*~]/g, '')
    .replace(/\s+/g, ' ')
    .trim()
}

/** A closing `###` sequence is only a marker when whitespace precedes it. */
function stripClosingHashes(text: string): string {
  return text.replace(/[ \t]+#+[ \t]*$/, '').trim()
}

/**
 * Extracts ATX and setext headings in document order.
 *
 * YAML frontmatter and fenced code blocks are skipped, so a `#` inside a code
 * sample never appears in the outline. Indented code (four spaces) is not
 * matched because ATX headings allow at most three leading spaces.
 */
export function parseHeadings(text: string): Heading[] {
  const lines = text.split('\n')
  const headings: Heading[] = []
  let offset = 0
  let index = 0

  // The studio's documents open with YAML frontmatter. Skip it only when the
  // opening `---` is closed soon after; a stray horizontal rule is not enough.
  if (FRONTMATTER.test(lines[0] ?? '')) {
    let close = -1
    for (let line = 1; line < Math.min(lines.length, 80); line += 1) {
      if (FRONTMATTER.test(lines[line])) {
        close = line
        break
      }
    }
    if (close > 0 && lines.slice(1, close).some((line) => line.includes(':'))) {
      for (let line = 0; line <= close; line += 1) {
        offset += lines[line].length + 1
      }
      index = close + 1
    }
  }

  let fenced = false
  while (index < lines.length) {
    const line = lines[index]
    const lineOffset = offset
    offset += line.length + 1

    if (FENCE.test(line)) {
      fenced = !fenced
      index += 1
      continue
    }
    if (fenced) {
      index += 1
      continue
    }

    const atx = ATX.exec(line)
    if (atx) {
      const title = stripClosingHashes(atx[2])
      if (title) {
        headings.push({
          level: atx[1].length,
          text: plain(title),
          offset: lineOffset,
          line: index + 1,
        })
      }
      index += 1
      continue
    }

    // Setext: a text line underlined by `===` or `---`.
    const underline = lines[index + 1]
    if (
      underline &&
      line.trim() !== '' &&
      !line.startsWith('    ') &&
      SETEXT.test(underline)
    ) {
      const marker = SETEXT.exec(underline)?.[1] ?? '='
      headings.push({
        level: marker[0] === '=' ? 1 : 2,
        text: plain(line.trim()),
        offset: lineOffset,
        line: index + 1,
      })
      offset += underline.length + 1
      index += 2
      continue
    }

    index += 1
  }

  return headings
}

function fileName(source: string): string {
  const clean = source.split(/[?#]/)[0]
  const parts = clean.split('/')
  return parts[parts.length - 1] || clean
}

function figureLabel(caption: string, source: string): string {
  const text = caption.replace(/\s+/g, ' ').trim()
  return text || fileName(source)
}

function skipPrefix(lines: string[]): { index: number; offset: number } {
  let offset = 0
  let index = 0
  if (FRONTMATTER.test(lines[0] ?? '')) {
    let close = -1
    for (let line = 1; line < Math.min(lines.length, 80); line += 1) {
      if (FRONTMATTER.test(lines[line])) {
        close = line
        break
      }
    }
    if (close > 0 && lines.slice(1, close).some((line) => line.includes(':'))) {
      for (let line = 0; line <= close; line += 1) offset += lines[line].length + 1
      index = close + 1
    }
  }
  return { index, offset }
}

/** Extracts Markdown image figures and raw plot iframes in document order. */
export function parseFigures(text: string): FigureEntry[] {
  const lines = text.split('\n')
  const figures: FigureEntry[] = []
  let { index, offset } = skipPrefix(lines)
  let fenced = false
  while (index < lines.length) {
    const line = lines[index]
    const lineOffset = offset
    offset += line.length + 1
    if (FENCE.test(line)) {
      fenced = !fenced
      index += 1
      continue
    }
    if (fenced) {
      index += 1
      continue
    }

    const imagePattern = /!\[([^\]]*)\]\(\s*([^)\s]+)(?:\s+["'][^"']*["'])?\s*\)/g
    let foundImage = false
    for (const match of line.matchAll(imagePattern)) {
      const source = match[2]
      const kind: 'plot' | 'image' = /\.html?$/i.test(source) ? 'plot' : 'image'
      figures.push({
        kind,
        label: figureLabel(match[1], source),
        source,
        offset: lineOffset + (match.index ?? 0),
        line: index + 1,
      })
      foundImage = true
    }
    if (!foundImage) {
      const iframe = /<iframe\b[^>]*\bsrc\s*=\s*["']([^"']+)["'][^>]*>/i.exec(line)
      if (iframe) {
        const source = iframe[1]
        const title = /\btitle\s*=\s*["']([^"']*)["']/i.exec(line)?.[1] ?? ''
        figures.push({
          kind: /\.html?$/i.test(source) ? 'plot' : 'image',
          label: figureLabel(title, source),
          source,
          offset: lineOffset + (iframe.index ?? 0),
          line: index + 1,
        })
      }
    }
    index += 1
  }
  return figures
}

/** Nests each heading under the nearest previous heading with a lower level. */
export function buildOutline(headings: Heading[]): OutlineNode[] {
  const roots: OutlineNode[] = []
  const stack: OutlineNode[] = []
  const seen = new Map<string, number>()

  for (const heading of headings) {
    const base = `${heading.level}|${heading.text}`
    const occurrence = (seen.get(base) ?? 0) + 1
    seen.set(base, occurrence)

    const node: OutlineNode = {
      ...heading,
      key: `${base}|${occurrence}`,
      children: [],
      kind: 'heading',
    }

    while (stack.length > 0 && stack[stack.length - 1].level >= node.level) {
      stack.pop()
    }
    if (stack.length === 0) roots.push(node)
    else stack[stack.length - 1].children.push(node)
    stack.push(node)
  }

  return roots
}

/** Builds the outline tree with figure entries placed under their section. */
export function buildOutlineWithFigures(
  headings: Heading[],
  figures: FigureEntry[],
): OutlineNode[] {
  type Entry = { kind: 'heading'; heading: Heading } | { kind: 'figure'; figure: FigureEntry }
  const entries: Entry[] = [
    ...headings.map((heading) => ({ kind: 'heading' as const, heading })),
    ...figures.map((figure) => ({ kind: 'figure' as const, figure })),
  ].sort((left, right) => {
    const a = left.kind === 'heading' ? left.heading.offset : left.figure.offset
    const b = right.kind === 'heading' ? right.heading.offset : right.figure.offset
    if (a !== b) return a - b
    return left.kind === 'heading' ? -1 : 1
  })

  const roots: OutlineNode[] = []
  const stack: OutlineNode[] = []
  const seen = new Map<string, number>()
  for (const entry of entries) {
    if (entry.kind === 'heading') {
      const heading = entry.heading
      const base = `${heading.level}|${heading.text}`
      const occurrence = (seen.get(base) ?? 0) + 1
      seen.set(base, occurrence)
      const node: OutlineNode = {
        ...heading,
        key: `${base}|${occurrence}`,
        children: [],
        kind: 'heading',
      }
      while (stack.length > 0 && stack[stack.length - 1].level >= node.level) stack.pop()
      if (stack.length === 0) roots.push(node)
      else stack[stack.length - 1].children.push(node)
      stack.push(node)
    } else {
      const figure = entry.figure
      const node: OutlineNode = {
        level: 0,
        text: figure.label,
        offset: figure.offset,
        line: figure.line,
        key: `figure|${figure.kind}|${figure.source}|${figure.offset}`,
        children: [],
        kind: figure.kind,
        source: figure.source,
      }
      if (stack.length === 0) roots.push(node)
      else stack[stack.length - 1].children.push(node)
    }
  }
  return roots
}

/** Keys of every heading that has children; used by “Collapse all”. */
export function parentKeys(nodes: OutlineNode[]): string[] {
  const keys: string[] = []
  const walk = (list: OutlineNode[]) => {
    for (const node of list) {
      if (node.children.length > 0) {
        keys.push(node.key)
        walk(node.children)
      }
    }
  }
  walk(nodes)
  return keys
}
