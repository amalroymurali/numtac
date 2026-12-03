// Quarto callouts: `::: {.callout-note title="…"}` … `:::`
//
// Rendered as a titled box whose body is tokenised normally, so nested lists,
// code and maths all keep working inside a callout.

import type { MarkdownIt, Token } from 'markdown-it'

type RuleState = any

const DEFAULT_TITLES: Record<string, string> = {
  note: 'Note',
  tip: 'Tip',
  warning: 'Warning',
  important: 'Important',
  caution: 'Caution',
}

const OPENING = /^(:{3,})\s*\{\s*\.callout-([A-Za-z0-9_-]+)([^}]*)\}\s*$/
const CLOSING = /^:{3,}$/
const TITLE_ATTRIBUTE = /title\s*=\s*"([^"]*)"/

export function calloutPlugin(md: MarkdownIt): void {
  md.block.ruler.before(
    'fence',
    'callout',
    (state: RuleState, startLine: number, endLine: number, silent: boolean) => {
      const start = state.bMarks[startLine] + state.tShift[startLine]
      const max = state.eMarks[startLine]

      if (state.sCount[startLine] - state.blkIndent >= 4) return false

      const match = OPENING.exec(state.src.slice(start, max))
      if (!match) return false
      if (silent) return true

      const fence = match[1]
      const kind = match[2].toLowerCase()
      const title = TITLE_ATTRIBUTE.exec(match[3])?.[1] ?? DEFAULT_TITLES[kind] ?? kind

      let closingLine = startLine
      let closed = false
      while (closingLine < endLine - 1) {
        closingLine += 1
        const lineStart = state.bMarks[closingLine] + state.tShift[closingLine]
        const lineMax = state.eMarks[closingLine]
        if (lineStart < lineMax && state.sCount[closingLine] < state.blkIndent) break
        const candidate = state.src.slice(lineStart, lineMax).trim()
        if (CLOSING.test(candidate) && candidate.length >= fence.length) {
          closed = true
          break
        }
      }

      const oldParent = state.parentType
      const oldLineMax = state.lineMax
      state.parentType = 'callout'
      state.lineMax = closingLine

      let token = state.push('callout_open', 'div', 1)
      token.block = true
      token.markup = fence
      token.info = kind
      token.meta = { title }

      state.md.block.tokenize(state, startLine + 1, closingLine)

      token = state.push('callout_close', 'div', -1)
      token.block = true
      token.markup = fence

      state.parentType = oldParent
      state.lineMax = oldLineMax
      state.line = closingLine + (closed ? 1 : 0)
      return true
    },
    { alt: ['paragraph', 'reference', 'blockquote', 'list'] },
  )

  md.renderer.rules.callout_open = (tokens: Token[], index: number) => {
    const token = tokens[index]
    const kind = md.utils.escapeHtml(token.info)
    const title = md.utils.escapeHtml(String(token.meta?.title ?? kind))
    return (
      `<div class="callout callout-${kind}">` +
      `<div class="callout-head"><span class="callout-mark" aria-hidden="true"></span>` +
      `<span class="callout-title">${title}</span></div>` +
      `<div class="callout-body">`
    )
  }

  md.renderer.rules.callout_close = () => '</div></div>\n'
}
