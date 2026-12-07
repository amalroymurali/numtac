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

/** A heading plus its nested subsections. */
export interface OutlineNode extends Heading {
  /** Stable-enough key for the collapse state. */
  key: string
  children: OutlineNode[]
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
