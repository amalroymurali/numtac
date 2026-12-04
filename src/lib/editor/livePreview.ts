// Live preview for CodeMirror 6 — "in place" markdown editing.
//
// Markdown syntax is hidden on every line the cursor is *not* on, and the
// rendered form is styled in place: headings grow, `**bold**` becomes bold,
// `$x$` becomes KaTeX, bullets become •. Moving the cursor onto a line reveals
// its raw source, so the buffer stays plain Markdown and every save is still
// byte-identical to what the editor holds.
//
// Maths is the exception: it is *always* rendered, on the active line too.
// Clicking an equation opens the math editor (see `MathWidget`), the way the
// Quarto visual editor treats an equation as a node rather than as source.
//
// This is deliberately not a WYSIWYG document model: there is one CodeMirror
// state, one text buffer, no hidden representation.

import { Prec, StateField, type EditorState } from '@codemirror/state'
import katex from 'katex'
import {
  Decoration,
  EditorView,
  WidgetType,
  keymap,
  type DecorationSet,
} from '@codemirror/view'

const hidden = Decoration.replace({})

export interface MathTarget {
  from: number
  to: number
  tex: string
  display: boolean
  /** True when the source was a `$$` block spread over several lines. */
  multiline: boolean
}

let mathHandler: ((target: MathTarget) => void) | null = null

/** The editor registers one handler; every math widget calls it on click. */
export function setMathHandler(handler: ((target: MathTarget) => void) | null): void {
  mathHandler = handler
}

class BulletWidget extends WidgetType {
  eq(other: WidgetType): boolean {
    return other instanceof BulletWidget
  }

  toDOM(): HTMLElement {
    const node = document.createElement('span')
    node.className = 'cm-lp-bullet'
    node.textContent = '•'
    return node
  }
}

const bullet = Decoration.replace({ widget: new BulletWidget() })

class MathWidget extends WidgetType {
  constructor(
    readonly from: number,
    readonly to: number,
    readonly tex: string,
    readonly display: boolean,
    readonly multiline: boolean,
  ) {
    super()
  }

  eq(other: WidgetType): boolean {
    return (
      other instanceof MathWidget &&
      other.from === this.from &&
      other.to === this.to &&
      other.tex === this.tex &&
      other.display === this.display &&
      other.multiline === this.multiline
    )
  }

  toDOM(): HTMLElement {
    const node = document.createElement(this.display ? 'div' : 'span')
    node.className = this.display ? 'cm-lp-math-block' : 'cm-lp-math'
    node.title = 'Click to edit this equation'
    node.setAttribute('aria-label', `Equation: ${this.tex}`)
    node.innerHTML = katex.renderToString(this.tex, {
      displayMode: this.display,
      throwOnError: false,
      strict: false,
      trust: false,
      output: 'htmlAndMathml',
      errorColor: '#cf3b3b',
    })

    node.addEventListener('mousedown', (event) => {
      event.preventDefault()
      event.stopPropagation()
      mathHandler?.({
        from: this.from,
        to: this.to,
        tex: this.tex,
        display: this.display,
        multiline: this.multiline,
      })
    })

    return node
  }

  ignoreEvent(): boolean {
    return true
  }
}

interface Range {
  from: number
  to: number
  value: Decoration
}

function lineDeco(from: number, className: string): Range {
  return { from, to: from, value: Decoration.line({ class: className }) }
}

function mark(from: number, to: number, className: string): Range {
  return { from, to, value: Decoration.mark({ class: className }) }
}

function replace(from: number, to: number, value: Decoration = hidden): Range {
  return { from, to, value }
}

function isActive(state: EditorState, from: number, to: number): boolean {
  return state.selection.ranges.some((range) => range.from <= to && range.to >= from)
}

interface Built {
  decorations: DecorationSet
  math: DecorationSet
}

const INLINE_MATH = /(?<!\\)\$(?!\$)([^\s$][^$\n]*?[^\s$]|[^\s$])\$(?!\$)/g
const DISPLAY_MATH_LINE = /^\s*\$\$([^$\n]+)\$\$\s*$/g

function build(state: EditorState): Built {
  const doc = state.doc
  const ranges: Range[] = []
  const mathRanges: Range[] = []
  let inFrontmatter = false
  let inFence = false
  let index = 1

  while (index <= doc.lines) {
    const line = doc.line(index)
    const text = line.text

    if (index === 1 && text.trim() === '---') {
      inFrontmatter = true
      ranges.push(lineDeco(line.from, 'cm-lp-frontmatter'))
      index += 1
      continue
    }
    if (inFrontmatter) {
      ranges.push(lineDeco(line.from, 'cm-lp-frontmatter'))
      if (text.trim() === '---') inFrontmatter = false
      index += 1
      continue
    }
    if (/^\s*(```|~~~)/.test(text)) {
      inFence = !inFence
      index += 1
      continue
    }
    if (inFence) {
      index += 1
      continue
    }

    // A `$$` block over several lines is one block widget, always rendered.
    const opening = /^\s*\$\$/.exec(text)
    if (opening) {
      const afterOpen = text.slice(opening[0].length)
      if (!afterOpen.includes('$$')) {
        let closing = index + 1
        let closeAt = -1
        while (closing <= doc.lines) {
          const candidate = doc.line(closing).text
          const at = candidate.indexOf('$$')
          if (at >= 0) {
            closeAt = at
            break
          }
          closing += 1
        }

        if (closeAt >= 0) {
          const last = doc.line(closing)
          const lines = [afterOpen]
          for (let cursor = index + 1; cursor < closing; cursor += 1) {
            lines.push(doc.line(cursor).text)
          }
          lines.push(last.text.slice(0, closeAt))

          const from = line.from
          const to = last.from + closeAt + 2
          const tex = lines.join('\n').trim()
          const value = Decoration.replace({
            widget: new MathWidget(from, to, tex, true, true),
            block: true,
          })

          ranges.push({ from, to, value })
          mathRanges.push({ from, to, value })
          index = closing + 1
          continue
        }
      }
    }

    const active = isActive(state, line.from, line.to)

    const heading = /^(#{1,6})\s+/.exec(text)
    if (heading) {
      ranges.push(lineDeco(line.from, `cm-lp-h${heading[1].length}`))
      if (!active) ranges.push(replace(line.from, line.from + heading[0].length))
    }

    const quote = /^(\s*>\s?)+/.exec(text)
    if (quote) {
      ranges.push(lineDeco(line.from, 'cm-lp-quote'))
      if (!active) ranges.push(replace(line.from, line.from + quote[0].length))
    }

    // `- [ ]` is a task list: keep the raw marker so it stays editable.
    const bulletMatch = /^(\s*)[-*+]\s+/.exec(text)
    if (!active && bulletMatch && !/^\s*[-*+]\s+\[[ xX]\]/.test(text)) {
      const from = line.from + bulletMatch[1].length
      const to = line.from + bulletMatch[0].length
      ranges.push(replace(from, to, bullet))
    }

    const occupied: Array<[number, number]> = []
    const take = (from: number, to: number): boolean => {
      if (occupied.some(([start, end]) => from < end && to > start)) return false
      occupied.push([from, to])
      return true
    }

    const scan = (pattern: RegExp, decorate: (start: number, match: RegExpExecArray) => void) => {
      for (const match of text.matchAll(pattern)) {
        const start = line.from + (match.index ?? 0)
        if (!take(start, start + match[0].length)) continue
        decorate(start, match)
      }
    }

    // Inline code first: its content must not be read as emphasis or maths.
    // On the active line the range is still reserved, so `$x$` in code stays
    // code even while the line's source is visible.
    scan(/`([^`\n]+)`/g, (start, match) => {
      if (active) return
      const end = start + match[0].length
      ranges.push(replace(start, start + 1))
      ranges.push(mark(start + 1, end - 1, 'cm-lp-code'))
      ranges.push(replace(end - 1, end))
    })

    // Maths is rendered whether or not the line is active.
    scan(DISPLAY_MATH_LINE, (start, match) => {
      const to = start + match[0].length
      const value = Decoration.replace({
        widget: new MathWidget(start, to, match[1].trim(), true, false),
        block: false,
      })
      ranges.push({ from: start, to, value })
      mathRanges.push({ from: start, to, value })
    })

    scan(INLINE_MATH, (start, match) => {
      const to = start + match[0].length
      const value = Decoration.replace({
        widget: new MathWidget(start, to, match[1], false, false),
      })
      ranges.push({ from: start, to, value })
      mathRanges.push({ from: start, to, value })
    })

    if (active) {
      index += 1
      continue
    }

    for (const pattern of [/\*\*([^*\n]+)\*\*/g, /__([^_\n]+)__/g]) {
      scan(pattern, (start, match) => {
        const end = start + match[0].length
        ranges.push(replace(start, start + 2))
        ranges.push(mark(start + 2, end - 2, 'cm-lp-strong'))
        ranges.push(replace(end - 2, end))
      })
    }

    scan(/~~([^~\n]+)~~/g, (start, match) => {
      const end = start + match[0].length
      ranges.push(replace(start, start + 2))
      ranges.push(mark(start + 2, end - 2, 'cm-lp-strike'))
      ranges.push(replace(end - 2, end))
    })

    for (const pattern of [
      /(?<![*_\\])\*(?=\S)([^*\n]+?)(?<=\S)\*(?!\*)/g,
      /(?<![\w*_])_(?=\S)([^_\n]+?)(?<=\S)_(?![\w_])/g,
    ]) {
      scan(pattern, (start, match) => {
        const end = start + match[0].length
        ranges.push(replace(start, start + 1))
        ranges.push(mark(start + 1, end - 1, 'cm-lp-em'))
        ranges.push(replace(end - 1, end))
      })
    }

    scan(/\[([^\]\n]+)\]\(([^)\n]+)\)/g, (start, match) => {
      const end = start + match[0].length
      const labelEnd = start + 1 + match[1].length
      ranges.push(replace(start, start + 1))
      ranges.push(mark(start + 1, labelEnd, 'cm-lp-link'))
      ranges.push(replace(labelEnd, end))
    })

    index += 1
  }

  return {
    decorations: Decoration.set(ranges, true),
    math: Decoration.set(mathRanges, true),
  }
}

// Block decorations (the `$$` widget) may not come from a ViewPlugin, so the
// whole set lives in a StateField and is rebuilt when the doc or selection moves.
const livePreviewField = StateField.define<Built>({
  create: (state) => build(state),
  update: (value, transaction) => {
    if (transaction.docChanged || transaction.selection) return build(transaction.state)
    return value
  },
  provide: (field) => EditorView.decorations.from(field, (value) => value.decorations),
})

export const livePreview = livePreviewField

/** Arrow keys and backspace treat an equation as one node. */
export const livePreviewAtomic = EditorView.atomicRanges.of(
  (view) => view.state.field(livePreviewField).math,
)

function mathEdge(
  view: EditorView,
  position: number,
  side: 'before' | 'after',
): { from: number; to: number } | null {
  const math = view.state.field(livePreviewField).math

  for (const iterator = math.iter(); iterator.value; iterator.next()) {
    if (side === 'after' ? iterator.to === position : iterator.from === position) {
      return { from: iterator.from, to: iterator.to }
    }
  }
  return null
}

/** Backspace/Delete next to an equation removes the whole node, not a `$`. */
export const livePreviewKeymap = Prec.highest(
  keymap.of([
    {
      key: 'Backspace',
      run: (view) => {
        const range = view.state.selection.main
        if (!range.empty) return false
        const hit = mathEdge(view, range.head, 'after')
        if (!hit) return false
        view.dispatch({
          changes: { from: hit.from, to: hit.to },
          selection: { anchor: hit.from },
          userEvent: 'delete.math',
        })
        return true
      },
    },
    {
      key: 'Delete',
      run: (view) => {
        const range = view.state.selection.main
        if (!range.empty) return false
        const hit = mathEdge(view, range.head, 'before')
        if (!hit) return false
        view.dispatch({
          changes: { from: hit.from, to: hit.to },
          selection: { anchor: hit.from },
          userEvent: 'delete.math',
        })
        return true
      },
    },
  ]),
)

/** A writing surface: no gutters, sans prose, centred column. */
export const livePreviewTheme = EditorView.theme({
  '&': {
    fontSize: '13.5px',
  },
  '.cm-scroller': {
    fontFamily: 'var(--sans)',
    lineHeight: '1.7',
  },
  '.cm-content': {
    padding: '1.4rem 0 4rem',
    maxWidth: '44rem',
    margin: '0 auto',
  },
  '.cm-gutters': {
    display: 'none',
  },
  '.cm-line': {
    padding: '0 1.1rem',
  },
  '.cm-lp-h1': { fontSize: '1.65em', fontWeight: '700', lineHeight: '1.3', paddingTop: '0.5em' },
  '.cm-lp-h2': { fontSize: '1.32em', fontWeight: '650', lineHeight: '1.35', paddingTop: '0.45em' },
  '.cm-lp-h3': { fontSize: '1.12em', fontWeight: '650', paddingTop: '0.3em' },
  '.cm-lp-h4': { fontSize: '1em', fontWeight: '650' },
  '.cm-lp-h5': { fontSize: '0.92em', fontWeight: '650', color: 'var(--muted)' },
  '.cm-lp-h6': { fontSize: '0.86em', fontWeight: '650', color: 'var(--muted)' },
  '.cm-lp-strong': { fontWeight: '700' },
  '.cm-lp-em': { fontStyle: 'italic' },
  '.cm-lp-strike': { textDecoration: 'line-through', color: 'var(--muted)' },
  '.cm-lp-code': {
    fontFamily: 'var(--mono)',
    fontSize: '0.9em',
    background: 'var(--code-bg)',
    borderRadius: '3px',
    padding: '0.05em 0.25em',
  },
  '.cm-lp-link': {
    color: 'var(--accent)',
    textDecoration: 'underline',
    textUnderlineOffset: '2px',
  },
  '.cm-lp-bullet': {
    color: 'var(--muted)',
    paddingRight: '0.35em',
  },
  '.cm-lp-quote': {
    borderLeft: '3px solid var(--border-strong)',
    paddingLeft: '0.6em',
    color: 'var(--muted)',
  },
  '.cm-lp-frontmatter': {
    fontFamily: 'var(--mono)',
    fontSize: '0.82em',
    color: 'var(--muted)',
  },
  '.cm-lp-math': {
    fontSize: '1.02em',
    cursor: 'pointer',
    borderRadius: '3px',
    padding: '0.02em 0.12em',
  },
  '.cm-lp-math:hover': {
    background: 'var(--hover)',
    boxShadow: '0 0 0 1px var(--border-strong)',
  },
  '.cm-lp-math-block': {
    display: 'block',
    maxWidth: '100%',
    overflowX: 'auto',
    textAlign: 'center',
    padding: '0.55em 0.2em',
    margin: '0.2em 0',
    cursor: 'pointer',
    borderRadius: '4px',
  },
  '.cm-lp-math-block:hover': {
    background: 'var(--hover)',
    boxShadow: 'inset 0 0 0 1px var(--border-strong)',
  },
  '.cm-lp-math-block .katex-display': {
    margin: '0',
  },
})
