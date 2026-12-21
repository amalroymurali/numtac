// Quarto-specific syntax highlighting for CodeMirror 6.
//
// The Markdown language already handles headings, emphasis, links and code.
// This plugin adds the pieces Quarto puts on top: YAML frontmatter, shortcodes,
// chunk options (`#|`), callout fences and maths delimiters.

import {
  Decoration,
  EditorView,
  ViewPlugin,
  type DecorationSet,
  type ViewUpdate,
} from '@codemirror/view'

const frontmatterLine = Decoration.line({ class: 'cm-qmd-frontmatter' })
const chunkOptionLine = Decoration.line({ class: 'cm-qmd-chunk-option' })
const calloutLine = Decoration.line({ class: 'cm-qmd-callout' })
const shortcodeMark = Decoration.mark({ class: 'cm-qmd-shortcode' })
const mathMark = Decoration.mark({ class: 'cm-qmd-math' })

interface Range {
  from: number
  to: number
  value: Decoration
}

const SHORTCODE = /\{\{[<%][\s\S]*?[>%]\}\}/g
// `$$…$$` first; inline `$…$` must not start or end with a space, so currency
// like "$5 and $10" is left alone.
const MATH = /\$\$[^$\n]+\$\$|\$[^\s$](?:[^$\n]*[^\s$])?\$/g

function build(view: EditorView): DecorationSet {
  const ranges: Range[] = []
  const doc = view.state.doc
  let inFrontmatter = false
  let inFence = false

  for (let index = 1; index <= doc.lines; index += 1) {
    const line = doc.line(index)
    const text = line.text

    if (index === 1 && text.trim() === '---') {
      inFrontmatter = true
      ranges.push({ from: line.from, to: line.from, value: frontmatterLine })
      continue
    }
    if (inFrontmatter) {
      ranges.push({ from: line.from, to: line.from, value: frontmatterLine })
      if (text.trim() === '---') inFrontmatter = false
      continue
    }

    if (/^\s*(```|~~~)/.test(text)) {
      inFence = !inFence
      continue
    }
    if (inFence) continue

    if (/^\s*#\|/.test(text)) {
      ranges.push({ from: line.from, to: line.from, value: chunkOptionLine })
    }
    if (/^\s*:{3,}/.test(text)) {
      ranges.push({ from: line.from, to: line.from, value: calloutLine })
    }

    for (const match of text.matchAll(SHORTCODE)) {
      const start = match.index ?? 0
      ranges.push({
        from: line.from + start,
        to: line.from + start + match[0].length,
        value: shortcodeMark,
      })
    }

    for (const match of text.matchAll(MATH)) {
      const start = match.index ?? 0
      ranges.push({
        from: line.from + start,
        to: line.from + start + match[0].length,
        value: mathMark,
      })
    }
  }

  return Decoration.set(ranges, true)
}

export const quartoDecorations = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet

    constructor(view: EditorView) {
      this.decorations = build(view)
    }

    update(update: ViewUpdate) {
      // Phase 1 is read-only: one scan per document is enough.
      if (update.docChanged) this.decorations = build(update.view)
    }
  },
  { decorations: (plugin) => plugin.decorations },
)

/** Colours come from the app's CSS variables, so light/dark both work. */
export const studioTheme = EditorView.theme({
  '&': {
    height: '100%',
    backgroundColor: 'var(--cm-bg)',
    backgroundImage: 'var(--cm-bg-image)',
    backgroundRepeat: 'repeat',
    color: 'var(--cm-text)',
    fontSize: 'var(--doc-font)',
  },
  '.cm-scroller': {
    fontFamily: 'var(--cm-font)',
    lineHeight: 'var(--cm-line-height)',
  },
  '.cm-content': {
    padding: '0.85rem 0',
  },
  '.cm-line': {
    padding: '0 0.9rem',
  },
  '.cm-gutters': {
    backgroundColor: 'transparent',
    border: 'none',
    color: 'var(--cm-muted)',
    fontSize: '11px',
  },
  '.cm-activeLine': {
    backgroundColor: 'var(--cm-active-line)',
  },
  '.cm-activeLineGutter': {
    backgroundColor: 'transparent',
  },
  '&.cm-focused': {
    outline: 'none',
  },
  '.cm-selectionBackground, .cm-content ::selection': {
    backgroundColor: 'var(--cm-selection)',
  },
  // CodeMirror's base theme ships a light lavender with higher specificity.
  '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground': {
    backgroundColor: 'var(--cm-selection)',
  },
  '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground.cm-selectionBackground':
    {
      backgroundColor: 'var(--cm-selection)',
    },
  '.cm-qmd-frontmatter': {
    color: 'var(--cm-muted)',
    fontStyle: 'italic',
  },
  '.cm-qmd-shortcode': {
    color: 'var(--cm-accent-2)',
  },
  '.cm-qmd-chunk-option': {
    color: 'var(--cm-warn)',
  },
  '.cm-qmd-callout': {
    color: 'var(--cm-accent)',
    fontWeight: '600',
  },
  '.cm-qmd-math': {
    color: 'var(--cm-accent-2)',
  },
})
