// Live preview for CodeMirror 6 — "in place" markdown editing.
//
// Markdown syntax is hidden on every line the cursor is *not* on, and the
// rendered form is styled in place: headings grow, `**bold**` becomes bold,
// `$x$` becomes KaTeX, bullets become •. Moving the cursor onto a line reveals
// its raw source, so the buffer stays plain Markdown and every save is still
// byte-identical to what the editor holds.
//
// This is deliberately not a WYSIWYG document model: there is one CodeMirror
// state, one text buffer, no hidden representation.

import katex from 'katex'
import {
  Decoration,
  EditorView,
  ViewPlugin,
  WidgetType,
  type DecorationSet,
  type ViewUpdate,
} from '@codemirror/view'
import type { EditorState } from '@codemirror/state'

const hidden = Decoration.replace({})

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
    readonly tex: string,
    readonly display: boolean,
  ) {
    super()
  }

  eq(other: WidgetType): boolean {
    return other instanceof MathWidget && other.tex === this.tex && other.display === this.display
  }

  toDOM(): HTMLElement {
    const node = document.createElement(this.display ? 'div' : 'span')
    node.className = this.display ? 'cm-lp-math-block' : 'cm-lp-math'
    node.innerHTML = katex.renderToString(this.tex, {
      displayMode: this.display,
      throwOnError: false,
      strict: false,
      trust: false,
      output: 'htmlAndMathml',
    })
    return node
  }

  ignoreEvent(): boolean {
    return false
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

function widget(from: number, to: number, value: WidgetType): Range {
  return { from, to, value: Decoration.replace({ widget: value }) }
}

function isActive(state: EditorState, from: number, to: number): boolean {
  return state.selection.ranges.some((range) => range.from <= to && range.to >= from)
}

function build(view: EditorView): DecorationSet {
  const state = view.state
  const doc = state.doc
  const ranges: Range[] = []
  let inFrontmatter = false
  let inFence = false

  for (let index = 1; index <= doc.lines; index += 1) {
    const line = doc.line(index)
    const text = line.text
    const active = isActive(state, line.from, line.to)

    if (index === 1 && text.trim() === '---') {
      inFrontmatter = true
      ranges.push(lineDeco(line.from, 'cm-lp-frontmatter'))
      continue
    }
    if (inFrontmatter) {
      ranges.push(lineDeco(line.from, 'cm-lp-frontmatter'))
      if (text.trim() === '---') inFrontmatter = false
      continue
    }
    if (/^\s*(```|~~~)/.test(text)) {
      inFence = !inFence
      continue
    }
    if (inFence) continue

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

    if (active) continue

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
    scan(/`([^`\n]+)`/g, (start, match) => {
      const end = start + match[0].length
      ranges.push(replace(start, start + 1))
      ranges.push(mark(start + 1, end - 1, 'cm-lp-code'))
      ranges.push(replace(end - 1, end))
    })

    scan(/(?<!\\)\$(?!\$)([^\s$][^$\n]*?[^\s$]|[^\s$])\$(?!\$)/g, (start, match) => {
      ranges.push(widget(start, start + match[0].length, new MathWidget(match[1], false)))
    })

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

    // Single-line display maths; multi-line `$$ … $$` stays raw on purpose.
    scan(/^\s*\$\$([^$\n]+)\$\$\s*$/g, (start, match) => {
      ranges.push(widget(start, start + match[0].length, new MathWidget(match[1].trim(), true)))
    })
  }

  return Decoration.set(ranges, true)
}

export const livePreview = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet

    constructor(view: EditorView) {
      this.decorations = build(view)
    }

    update(update: ViewUpdate) {
      if (update.docChanged || update.selectionSet) {
        this.decorations = build(update.view)
      }
    }
  },
  { decorations: (plugin) => plugin.decorations },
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
  },
  '.cm-lp-math-block': {
    display: 'block',
    textAlign: 'center',
    padding: '0.4em 0',
  },
  '.cm-lp-math-block .katex-display': {
    margin: '0',
  },
})
