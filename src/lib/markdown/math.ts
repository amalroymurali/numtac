// KaTeX support for markdown-it.
//
// Two rules: `$$…$$` as a block (multi-line allowed) and `$…$` inline. Both
// refuse to fire when the delimiters are surrounded by whitespace, so prose
// such as "$5 and $10" is not mistaken for maths.

import katex from 'katex'
import type { MarkdownIt, Token } from 'markdown-it'

// markdown-it's rule state is not usefully typed; `any` is confined to these
// two callbacks and the rest of the file stays typed.
type RuleState = any

const DOLLAR = 0x24
const BACKSLASH = 0x5c

function renderMath(content: string, displayMode: boolean): string {
  return katex.renderToString(content, {
    displayMode,
    throwOnError: false,
    strict: false,
    trust: false,
    output: 'htmlAndMathml',
  })
}

export function mathPlugin(md: MarkdownIt): void {
  md.inline.ruler.after('escape', 'math_inline', (state: RuleState, silent: boolean) => {
    if (state.src.charCodeAt(state.pos) !== DOLLAR) return false
    // `$$` is the block rule's business.
    if (state.src.charCodeAt(state.pos + 1) === DOLLAR) return false

    let pos = state.pos + 1
    const first = state.src[pos]
    if (first === undefined || first === ' ' || first === '\n') return false

    while (pos < state.posMax) {
      const code = state.src.charCodeAt(pos)
      if (code === BACKSLASH) {
        pos += 2
        continue
      }
      if (code === DOLLAR) {
        const content = state.src.slice(state.pos + 1, pos)
        if (content.length === 0 || content.endsWith(' ')) return false
        if (!silent) {
          const token = state.push('math_inline', 'math', 0)
          token.markup = '$'
          token.content = content
        }
        state.pos = pos + 1
        return true
      }
      pos += 1
    }

    return false
  })

  md.block.ruler.before(
    'fence',
    'math_block',
    (state: RuleState, startLine: number, endLine: number, silent: boolean) => {
      const start = state.bMarks[startLine] + state.tShift[startLine]
      const max = state.eMarks[startLine]

      if (state.sCount[startLine] - state.blkIndent >= 4) return false
      if (!state.src.slice(start, max).trimStart().startsWith('$$')) return false
      if (silent) return true

      const opening = state.src.slice(start, max).trim()
      let content: string
      let closingLine = startLine

      if (opening.length >= 4 && opening.endsWith('$$')) {
        content = opening.slice(2, -2).trim()
      } else {
        const lines: string[] = []
        const first = opening.slice(2)
        if (first.trim().length > 0) lines.push(first)

        let closed = false
        let cursor = startLine + 1
        while (cursor < endLine) {
          const lineStart = state.bMarks[cursor] + state.tShift[cursor]
          const lineMax = state.eMarks[cursor]
          const line = state.src.slice(lineStart, lineMax)
          const end = line.indexOf('$$')
          if (end >= 0) {
            const before = line.slice(0, end)
            if (before.trim().length > 0) lines.push(before)
            closingLine = cursor
            closed = true
            break
          }
          lines.push(line)
          cursor += 1
        }

        if (!closed) return false
        content = lines.join('\n').trim()
      }

      if (content.length === 0) return false

      const token = state.push('math_block', 'math', 0)
      token.block = true
      token.markup = '$$'
      token.content = content
      state.line = closingLine + 1
      return true
    },
    { alt: ['paragraph', 'reference', 'blockquote', 'list'] },
  )

  md.renderer.rules.math_inline = (tokens: Token[], index: number) =>
    renderMath(tokens[index].content, false)

  md.renderer.rules.math_block = (tokens: Token[], index: number) =>
    `<div class="math-block">${renderMath(tokens[index].content, true)}</div>\n`
}
