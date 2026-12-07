// Generic Quarto fenced divs: `::: {.columns}` … `:::`
//
// The callout plugin handles `.callout-*` first. This rule renders every other
// fenced div as a real `<div>`, so the fast slide preview never shows the raw
// `:::` markers or their Pandoc attributes. `.columns` / `.column` become a
// flex layout, `.cap` is styled as a caption, and speaker `.notes` are hidden
// by the canvas.

import type { MarkdownIt, Token } from 'markdown-it'

type RuleState = any

const OPENING = /^(:{3,})\s*\{(.*)\}\s*$/
const CLOSING = /^:{3,}\s*$/

interface DivAttributes {
  classes: string[]
  id: string | null
  style: string | null
}

function parseAttributes(source: string): DivAttributes {
  const classes: string[] = []
  const styles: string[] = []
  let id: string | null = null

  const pattern =
    /(?:^|\s)(?:\.([A-Za-z0-9_-]+)|#([A-Za-z0-9_-]+)|([A-Za-z0-9_-]+)=(?:"([^"]*)"|'([^']*)'|(\S+)))/g
  let match: RegExpExecArray | null
  while ((match = pattern.exec(source))) {
    if (match[1]) {
      classes.push(match[1])
      continue
    }
    if (match[2]) {
      id = match[2]
      continue
    }
    const key = match[3]
    const value = match[4] ?? match[5] ?? match[6] ?? ''
    if (key === 'width' && /^\d+(?:\.\d+)?%$/.test(value)) {
      styles.push(`flex: 0 0 ${value}`)
    } else if (key === 'height' && /^\d+(?:\.\d+)?(?:px|%|em|rem)$/.test(value)) {
      styles.push(`height: ${value}`)
    } else if (key === 'style') {
      styles.push(value)
    }
  }

  return {
    classes,
    id,
    style: styles.length > 0 ? styles.join('; ') : null,
  }
}

export function fencedDivPlugin(md: MarkdownIt): void {
  md.block.ruler.before(
    'fence',
    'fenced_div',
    (state: RuleState, startLine: number, endLine: number, silent: boolean) => {
      const start = state.bMarks[startLine] + state.tShift[startLine]
      const max = state.eMarks[startLine]

      if (state.sCount[startLine] - state.blkIndent >= 4) return false

      const match = OPENING.exec(state.src.slice(start, max))
      if (!match) return false
      if (silent) return true

      const fence = match[1]
      const attributes = parseAttributes(match[2])

      // Find the matching closing fence, tracking nested fenced divs.
      let depth = 0
      let closingLine = startLine
      let closed = false
      while (closingLine < endLine - 1) {
        closingLine += 1
        const lineStart = state.bMarks[closingLine] + state.tShift[closingLine]
        const lineMax = state.eMarks[closingLine]
        const candidate = state.src.slice(lineStart, lineMax).trim()
        if (OPENING.test(candidate)) {
          depth += 1
          continue
        }
        if (CLOSING.test(candidate) && candidate.length >= fence.length) {
          if (depth === 0) {
            closed = true
            break
          }
          depth -= 1
        }
      }

      const oldParent = state.parentType
      const oldLineMax = state.lineMax
      state.parentType = 'fenced_div'
      state.lineMax = closingLine

      let token = state.push('fenced_div_open', 'div', 1)
      token.block = true
      token.markup = fence
      token.info = attributes.classes.join(' ')
      if (attributes.classes.length > 0) {
        token.attrSet('class', attributes.classes.join(' '))
      }
      if (attributes.id) token.attrSet('id', attributes.id)
      if (attributes.style) token.attrSet('style', attributes.style)

      state.md.block.tokenize(state, startLine + 1, closingLine)

      token = state.push('fenced_div_close', 'div', -1)
      token.block = true
      token.markup = fence

      state.parentType = oldParent
      state.lineMax = oldLineMax
      state.line = closingLine + (closed ? 1 : 0)
      return true
    },
    { alt: ['paragraph', 'reference', 'blockquote', 'list'] },
  )

  md.renderer.rules.fenced_div_open = (tokens: Token[], index: number) => {
    const token = tokens[index]
    const attributes = (token.attrs ?? [])
      .map(([name, value]) => ` ${name}="${md.utils.escapeHtml(String(value))}"`)
      .join('')
    return `<div${attributes}>`
  }
  md.renderer.rules.fenced_div_close = () => '</div>\n'
}
