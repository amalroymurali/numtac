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
import { applyPlotFit, parseFigureSize, preparePlotFit, resetPlotFit } from '../plotFit'
import { plotDimensions } from '../api'
import { applyPlotDestination } from '../plotArtifact'
import { renderInline } from '../markdown/render'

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
let figureHandler: ((from: number) => void) | null = null
let tableHandler: ((from: number) => void) | null = null
let plotResolver: ((relative: string) => string | null) | null = null
let plotRevealer: ((relative: string) => void) | null = null
let plotChapterPath: string | null = null

let fullPlotRoot: HTMLElement | null = null
let fullPlotButton: HTMLButtonElement | null = null
let fullPlotMaximized = false

function setPlotButton(button: HTMLButtonElement, full: boolean): void {
  button.title = full ? 'Exit full screen (Esc)' : 'Full screen plot'
  button.setAttribute('aria-label', full ? 'Exit full screen plot' : 'Full screen plot')
  button.textContent = full ? '✕' : '⛶'
}

function fitFullPlot(): void {
  const root = fullPlotRoot
  if (!root) return
  const frame = root.querySelector<HTMLIFrameElement>('iframe.cm-lp-plot')
  if (frame) applyPlotFit(root, frame, true)
}

function restorePlotFullscreen(): void {
  if (fullPlotRoot) {
    fullPlotRoot.classList.remove('cm-lp-plot-maximized')
    const frame = fullPlotRoot.querySelector<HTMLIFrameElement>('iframe.cm-lp-plot')
    if (frame) resetPlotFit(frame)
  }
  if (fullPlotButton) setPlotButton(fullPlotButton, false)
  fullPlotRoot = null
  fullPlotButton = null
  fullPlotMaximized = false
}

async function exitPlotFullscreen(): Promise<void> {
  if (document.fullscreenElement) {
    await document.exitFullscreen().catch(() => {})
  }
  restorePlotFullscreen()
}

async function togglePlotFullscreen(root: HTMLElement, button: HTMLButtonElement): Promise<void> {
  if (fullPlotRoot === root && (fullPlotMaximized || document.fullscreenElement === root)) {
    await exitPlotFullscreen()
    return
  }
  if (fullPlotRoot) await exitPlotFullscreen()
  const frame = root.querySelector<HTMLIFrameElement>('iframe.cm-lp-plot')
  if (frame) preparePlotFit(frame)
  fullPlotRoot = root
  fullPlotButton = button
  try {
    await root.requestFullscreen()
    if (document.fullscreenElement !== root) throw new Error('fullscreen refused')
    fitFullPlot()
    setPlotButton(button, true)
  } catch {
    // Some webviews refuse element fullscreen; fill the window instead.
    fullPlotMaximized = true
    root.classList.add('cm-lp-plot-maximized')
    fitFullPlot()
    setPlotButton(button, true)
  }
}

if (typeof window !== 'undefined') {
  document.addEventListener('fullscreenchange', () => {
    if (!fullPlotRoot) return
    if (document.fullscreenElement === fullPlotRoot) {
      fitFullPlot()
    } else if (!fullPlotMaximized) {
      restorePlotFullscreen()
    }
  })
  window.addEventListener('resize', () => {
    if (!fullPlotRoot) return
    if (document.fullscreenElement === fullPlotRoot || fullPlotMaximized) fitFullPlot()
  })
  window.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && fullPlotMaximized && fullPlotRoot) {
      event.preventDefault()
      void exitPlotFullscreen()
    }
  })
}

/** The editor registers one handler; every math widget calls it on click. */
export function setMathHandler(handler: ((target: MathTarget) => void) | null): void {
  mathHandler = handler
}

/** Clicking a figure asks the host to reveal its source at `from`. */
export function setFigureHandler(handler: ((from: number) => void) | null): void {
  figureHandler = handler
}

/** Clicking a rendered table asks the host to reveal its source at `from`. */
export function setTableHandler(handler: ((from: number) => void) | null): void {
  tableHandler = handler
}

/** Maps a `plots/…` reference to a URL served by the preview server. */
export function setPlotResolver(
  resolver: ((relative: string) => string | null) | null,
): void {
  plotResolver = resolver
}

/** Reveals a `plots/…` figure file in the OS file manager. */
export function setPlotRevealer(
  revealer: ((relative: string) => void) | null,
): void {
  plotRevealer = revealer
}

/** Chapter folder used to ask the backend for a plot's intrinsic page size. */
export function setPlotChapterPath(path: string | null): void {
  plotChapterPath = path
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

class NumberWidget extends WidgetType {
  constructor(readonly number: string) {
    super()
  }

  eq(other: WidgetType): boolean {
    return other instanceof NumberWidget && other.number === this.number
  }

  toDOM(): HTMLElement {
    const node = document.createElement('span')
    node.className = 'cm-lp-number'
    node.textContent = `${this.number}.`
    return node
  }
}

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

class CodeBlockWidget extends WidgetType {
  constructor(
    readonly from: number,
    readonly to: number,
    readonly code: string,
    readonly language: string,
  ) {
    super()
  }

  eq(other: WidgetType): boolean {
    return (
      other instanceof CodeBlockWidget &&
      other.from === this.from &&
      other.to === this.to &&
      other.code === this.code &&
      other.language === this.language
    )
  }

  toDOM(): HTMLElement {
    const root = document.createElement('pre')
    root.className = 'cm-lp-codeblock'
    if (this.language) {
      root.dataset.language = this.language
      root.setAttribute('aria-label', `${this.language} code block`)
    }
    const code = document.createElement('code')
    code.textContent = this.code
    root.append(code)
    root.addEventListener('mousedown', (event) => {
      event.preventDefault()
      event.stopPropagation()
      figureHandler?.(this.from)
    })
    return root
  }

  ignoreEvent(): boolean {
    return true
  }
}

class FigureWidget extends WidgetType {
  constructor(
    readonly from: number,
    readonly to: number,
    readonly source: string,
    readonly caption: string,
    readonly block: boolean,
    readonly width: number | undefined,
    readonly height: number | undefined,
    readonly maxScale: number | undefined,
  ) {
    super()
  }

  eq(other: WidgetType): boolean {
    return (
      other instanceof FigureWidget &&
      other.from === this.from &&
      other.to === this.to &&
      other.source === this.source &&
      other.caption === this.caption &&
      other.block === this.block &&
      other.width === this.width &&
      other.height === this.height &&
      other.maxScale === this.maxScale
    )
  }

  toDOM(): HTMLElement {
    const root = document.createElement(this.block ? 'figure' : 'span')
    root.className = this.block ? 'cm-lp-figure' : 'cm-lp-figure-inline'
    root.title = 'Click to edit this figure'

    const url = plotResolver?.(this.source) ?? null
    if (!url) {
      const missing = document.createElement('span')
      missing.className = 'cm-lp-figure-missing'
      missing.textContent = `plot unavailable — ${this.source}`
      root.append(missing)
    } else if (/\.html?$/i.test(this.source)) {
      const frame = document.createElement('iframe')
      frame.className = 'cm-lp-plot'
      frame.src = url
      frame.loading = 'lazy'
      frame.setAttribute('sandbox', 'allow-scripts allow-same-origin')
      frame.setAttribute('title', this.caption || this.source)
      if (this.width) frame.dataset.plotWidth = String(this.width)
      if (this.height) frame.dataset.plotHeight = String(this.height)
      if (this.maxScale) frame.setAttribute('data-fs-max', String(this.maxScale))
      const chapterPath = plotChapterPath
      if (chapterPath && (!this.width || !this.height)) {
        const cleaned = this.source.replace(/^\.?\/?plots\//, '').split(/[?#]/)[0]
        void plotDimensions(chapterPath, cleaned)
          .then((size) => {
            if (!size || !frame.isConnected) return
            if (!frame.dataset.plotWidth) frame.dataset.plotWidth = String(size.width)
            if (!frame.dataset.plotHeight) frame.dataset.plotHeight = String(size.height)
          })
          .catch(() => {})
      }
      if (chapterPath) {
        void applyPlotDestination({
          frame,
          chapterPath,
          source: this.source,
          destination: 'screen',
          publicationUrl: url,
          urlFor: (relative) => plotResolver?.(relative) ?? null,
        })
      }
      root.append(frame)
      const fullscreen = document.createElement('button')
      fullscreen.type = 'button'
      fullscreen.className = 'cm-lp-plot-fullscreen'
      setPlotButton(fullscreen, false)
      fullscreen.addEventListener('mousedown', (event) => {
        event.preventDefault()
        event.stopPropagation()
        void togglePlotFullscreen(root, fullscreen)
      })
      root.append(fullscreen)
    } else {
      const image = document.createElement('img')
      image.className = 'cm-lp-image'
      image.src = url
      image.alt = this.caption
      image.loading = 'lazy'
      root.append(image)
    }

    if (plotRevealer) {
      const reveal = document.createElement('button')
      reveal.type = 'button'
      reveal.className = 'cm-lp-plot-reveal'
      reveal.title = 'Reveal plot in the file manager'
      reveal.setAttribute('aria-label', 'Reveal plot in the file manager')
      reveal.textContent = '📁'
      if (!/\.html?$/i.test(this.source)) reveal.style.right = '34px'
      reveal.addEventListener('mousedown', (event) => {
        event.preventDefault()
        event.stopPropagation()
        plotRevealer?.(this.source)
      })
      root.append(reveal)
    }

    if (this.block && this.caption) {
      const caption = document.createElement('figcaption')
      caption.textContent = this.caption
      root.append(caption)
    }

    if (this.block) {
      const edit = document.createElement('button')
      edit.type = 'button'
      edit.className = 'cm-lp-figure-edit'
      edit.title = 'Edit the figure markdown'
      edit.textContent = '✎'
      edit.addEventListener('mousedown', (event) => {
        event.preventDefault()
        event.stopPropagation()
        figureHandler?.(this.from)
      })
      root.append(edit)
    }

    root.addEventListener('mousedown', (event) => {
      event.preventDefault()
      event.stopPropagation()
      figureHandler?.(this.from)
    })

    return root
  }

  ignoreEvent(): boolean {
    return true
  }

  destroy(dom: HTMLElement): void {
    if (fullPlotRoot === dom) {
      if (document.fullscreenElement === dom) void document.exitFullscreen().catch(() => {})
      restorePlotFullscreen()
    }
  }
}

class TableWidget extends WidgetType {
  constructor(
    readonly from: number,
    readonly to: number,
    readonly source: string,
  ) {
    super()
  }

  eq(other: WidgetType): boolean {
    return (
      other instanceof TableWidget &&
      other.from === this.from &&
      other.to === this.to &&
      other.source === this.source
    )
  }

  toDOM(): HTMLElement {
    const root = document.createElement('div')
    root.className = 'cm-lp-table'
    root.title = 'Click to edit this table'

    const lines = this.source
      .split('\n')
      .map((line) => line.trim())
      .filter(Boolean)
    const split = (line: string): string[] =>
      line.replace(/^\||\|$/g, '').split('|').map((cell) => cell.trim())

    const header = split(lines[0] ?? '')
    const alignLine = split(lines[1] ?? '')
    const alignments = alignLine.map((cell) =>
      cell.startsWith(':') && cell.endsWith(':')
        ? 'center'
        : cell.endsWith(':')
          ? 'right'
          : 'left',
    )

    const table = document.createElement('table')
    table.className = 'cm-lp-table-grid'

    const thead = document.createElement('thead')
    const headRow = document.createElement('tr')
    header.forEach((cell, index) => {
      const th = document.createElement('th')
      th.innerHTML = renderInline(cell)
      th.style.textAlign = alignments[index] ?? 'left'
      headRow.append(th)
    })
    thead.append(headRow)
    table.append(thead)

    const tbody = document.createElement('tbody')
    for (const line of lines.slice(2)) {
      const cells = split(line)
      const row = document.createElement('tr')
      for (let index = 0; index < Math.max(header.length, cells.length); index += 1) {
        const td = document.createElement('td')
        td.innerHTML = renderInline(cells[index] ?? '')
        td.style.textAlign = alignments[index] ?? 'left'
        row.append(td)
      }
      tbody.append(row)
    }
    table.append(tbody)
    root.append(table)

    root.addEventListener('mousedown', (event) => {
      event.preventDefault()
      event.stopPropagation()
      tableHandler?.(this.from)
    })

    return root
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
const FIGURE = /!\[([^\]]*)\]\(([^)\n]+)\)(?:\{([^}]*)\})?/g
const IMAGE_FILE = /\.(png|jpe?g|gif|svg|webp|avif)$/i
const HTML_FILE = /\.html?$/i
const TABLE_SEPARATOR = /^\s*\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)*\|?\s*$/

function build(state: EditorState): Built {
  const doc = state.doc
  const ranges: Range[] = []
  const mathRanges: Range[] = []
  let inFrontmatter = false
  let orderedNext = 0
  let orderedIndent = ''
  let inOrdered = false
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

    // A fenced code block renders as a code block while the cursor is outside
    // it; entering the block reveals the raw Markdown (fences included).
    const fenceOpen = /^\s*(`{3,}|~{3,})[ \t]*([^\s`]*)[ \t]*$/.exec(text)
    if (fenceOpen) {
      const marker = fenceOpen[1]
      const fenceChar = marker[0] === '`' ? '`' : '~'
      const close = new RegExp(`^\\s*${fenceChar}{${marker.length},}\\s*$`)
      let closing = index + 1
      while (closing <= doc.lines && !close.test(doc.line(closing).text)) closing += 1
      if (closing <= doc.lines) {
        const from = line.from
        const to = doc.line(closing).to
        if (!isActive(state, from, to)) {
          const codeLines: string[] = []
          for (let cursor = index + 1; cursor < closing; cursor += 1) {
            codeLines.push(doc.line(cursor).text)
          }
          ranges.push({
            from,
            to,
            value: Decoration.replace({
              widget: new CodeBlockWidget(from, to, codeLines.join('\n'), fenceOpen[2] || ''),
              block: true,
            }),
          })
        }
        index = closing + 1
        continue
      }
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

    // A pipe table is one block: render it as a table while the cursor is
    // outside it, and show the source as soon as the cursor enters.
    const separator = index < doc.lines ? doc.line(index + 1).text : ''
    if (text.includes('|') && separator.includes('|') && TABLE_SEPARATOR.test(separator)) {
      let end = index + 2
      while (end <= doc.lines) {
        const row = doc.line(end).text
        if (row.trim() === '' || !row.includes('|')) break
        end += 1
      }

      const from = line.from
      const to = doc.line(end - 1).to
      if (!isActive(state, from, to)) {
        const source = doc.sliceString(from, to)
        ranges.push({
          from,
          to,
          value: Decoration.replace({
            widget: new TableWidget(from, to, source),
            block: true,
          }),
        })
      }
      inOrdered = false
      orderedNext = 0
      orderedIndent = ''
      index = end
      continue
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

    const numberedMatch = /^(\s*)(\d+)[.)]\s+/.exec(text)
    if (numberedMatch) {
      const indent = numberedMatch[1]
      if (!inOrdered || indent.length !== orderedIndent.length) {
        orderedNext = Number(numberedMatch[2])
        orderedIndent = indent
        inOrdered = true
      }
      if (!active) {
        const from = line.from + indent.length
        const to = line.from + numberedMatch[0].length
        ranges.push({
          from,
          to,
          value: Decoration.replace({ widget: new NumberWidget(String(orderedNext)) }),
        })
      }
      orderedNext += 1
    } else {
      inOrdered = false
      orderedNext = 0
      orderedIndent = ''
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

    // Figures before links: the link rule would otherwise eat `[caption](src)`.
    scan(FIGURE, (start, match) => {
      const target = match[2]
      const isHtml = HTML_FILE.test(target)
      const isImage = IMAGE_FILE.test(target)
      if (!isHtml && !isImage) return

      const alone = text.trim() === match[0].trim()
      // A full HTML document only makes sense as its own block.
      if (isHtml && !alone) return

      const from = alone ? line.from : start
      const to = alone ? line.to : start + match[0].length
      const size = parseFigureSize(match[3])
      const figure = new FigureWidget(
        from,
        to,
        target,
        match[1],
        alone,
        size.width,
        size.height,
        size.max,
      )
      ranges.push({ from, to, value: Decoration.replace({ widget: figure, block: alone }) })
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
    backgroundColor: 'var(--cm-bg)',
    backgroundImage: 'var(--cm-bg-image)',
    backgroundRepeat: 'repeat',
    color: 'var(--cm-text)',
    fontSize: 'var(--doc-font)',
  },
  '.cm-scroller': {
    fontFamily: 'var(--sans)',
    lineHeight: 'var(--cm-line-height)',
  },
  '.cm-content': {
    padding: '1.4rem 0 4rem',
    maxWidth: 'var(--editor-width)',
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
  '.cm-lp-h5': { fontSize: '0.92em', fontWeight: '650', color: 'var(--cm-muted)' },
  '.cm-lp-h6': { fontSize: '0.86em', fontWeight: '650', color: 'var(--cm-muted)' },
  '.cm-lp-strong': { fontWeight: '700' },
  '.cm-lp-em': { fontStyle: 'italic' },
  '.cm-lp-strike': { textDecoration: 'line-through', color: 'var(--cm-muted)' },
  '.cm-lp-code': {
    fontFamily: 'var(--cm-font)',
    fontSize: '0.9em',
    color: 'var(--cm-text)',
    background: 'var(--cm-inline-code-bg, var(--cm-code-bg))',
    borderRadius: '4px',
    padding: '0.06em 0.3em',
    boxShadow: 'var(--cm-code-gloss, none)',
  },
  '.cm-lp-codeblock': {
    display: 'block',
    margin: '0.55em 0',
    padding: '0.6em 0.8em',
    border: '1px solid var(--cm-codeblock-border, var(--cm-border))',
    borderRadius: '7px',
    background: 'var(--cm-codeblock-bg, var(--cm-code-bg))',
    boxShadow: 'var(--cm-codeblock-shadow, none)',
    color: 'var(--cm-text)',
    fontFamily: 'var(--cm-font)',
    fontSize: '0.86em',
    lineHeight: '1.5',
    whiteSpace: 'pre',
    overflowX: 'auto',
    cursor: 'pointer',
    tabSize: '4',
  },
  '.cm-lp-codeblock code': {
    fontFamily: 'inherit',
    background: 'none',
    padding: '0',
    border: 'none',
    boxShadow: 'none',
    color: 'inherit',
  },
  '.cm-lp-link': {
    color: 'var(--cm-accent)',
    textDecoration: 'underline',
    textUnderlineOffset: '2px',
  },
  '.cm-lp-bullet': {
    color: 'var(--cm-muted)',
    paddingRight: '0.35em',
  },
  '.cm-lp-number': {
    color: 'var(--cm-muted)',
    paddingRight: '0.35em',
    fontVariantNumeric: 'tabular-nums',
  },
  '.cm-lp-quote': {
    borderLeft: '3px solid var(--cm-border)',
    paddingLeft: '0.6em',
    color: 'var(--cm-muted)',
  },
  '.cm-lp-frontmatter': {
    fontFamily: 'var(--cm-font)',
    fontSize: '0.82em',
    color: 'var(--cm-muted)',
  },
  '.cm-lp-table': {
    padding: '0.35em 0.2em',
    cursor: 'pointer',
    borderRadius: '4px',
  },
  '.cm-lp-table:hover': {
    outline: '1px solid var(--cm-border)',
    outlineOffset: '2px',
  },
  '.cm-lp-table-grid': {
    borderCollapse: 'collapse',
    width: '100%',
    fontSize: '0.86em',
  },
  '.cm-lp-table-grid th, .cm-lp-table-grid td': {
    border: '1px solid var(--cm-border)',
    padding: '0.28em 0.55em',
    verticalAlign: 'top',
  },
  '.cm-lp-table-grid th': {
    background: 'var(--cm-active-line)',
    fontWeight: '650',
  },
  '.cm-lp-table-grid code': {
    fontFamily: 'var(--cm-font)',
    fontSize: '0.9em',
    color: 'var(--cm-text)',
    background: 'var(--cm-inline-code-bg, var(--cm-code-bg))',
    borderRadius: '4px',
    padding: '0.06em 0.3em',
    boxShadow: 'var(--cm-code-gloss, none)',
  },
  '.cm-lp-table-grid br': {
    display: 'block',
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
  '.cm-lp-figure': {
    display: 'block',
    position: 'relative',
    margin: '0.5em 0 1em',
    cursor: 'pointer',
    borderRadius: '6px',
  },
  '.cm-lp-figure:hover': {
    outline: '1px solid var(--border-strong)',
    outlineOffset: '2px',
  },
  '.cm-lp-figure-inline': {
    display: 'inline-block',
    verticalAlign: 'middle',
    cursor: 'pointer',
  },
  '.cm-lp-plot': {
    display: 'block',
    width: '100%',
    height: '340px',
    border: '1px solid var(--border)',
    borderRadius: '6px',
    background: 'var(--panel)',
  },
  '.cm-lp-image': {
    maxWidth: '100%',
    borderRadius: '6px',
    border: '1px solid var(--border)',
  },
  '.cm-lp-figure-edit': {
    position: 'absolute',
    top: '6px',
    right: '6px',
    width: '1.6rem',
    height: '1.6rem',
    padding: '0',
    font: 'inherit',
    fontSize: '0.8rem',
    color: 'var(--text)',
    background: 'var(--panel)',
    border: '1px solid var(--border-strong)',
    borderRadius: '5px',
    cursor: 'pointer',
    opacity: '0',
    transition: 'opacity 120ms ease',
  },
  '.cm-lp-figure:hover .cm-lp-figure-edit': {
    opacity: '1',
  },
  '.cm-lp-plot-fullscreen': {
    position: 'absolute',
    top: '6px',
    right: '34px',
    width: '1.6rem',
    height: '1.6rem',
    padding: '0',
    font: 'inherit',
    fontSize: '0.8rem',
    color: 'var(--text)',
    background: 'var(--panel)',
    border: '1px solid var(--border-strong)',
    borderRadius: '5px',
    cursor: 'pointer',
    opacity: '0.55',
    transition: 'opacity 120ms ease',
  },
  '.cm-lp-figure:hover .cm-lp-plot-fullscreen, .cm-lp-plot-fullscreen:hover': {
    opacity: '1',
  },
  '.cm-lp-plot-reveal': {
    position: 'absolute',
    top: '6px',
    right: '62px',
    width: '1.6rem',
    height: '1.6rem',
    padding: '0',
    font: 'inherit',
    fontSize: '0.72rem',
    lineHeight: '1',
    color: 'var(--text)',
    background: 'var(--panel)',
    border: '1px solid var(--border-strong)',
    borderRadius: '5px',
    cursor: 'pointer',
    opacity: '0.55',
    transition: 'opacity 120ms ease',
  },
  '.cm-lp-figure:hover .cm-lp-plot-reveal, .cm-lp-plot-reveal:hover': {
    opacity: '1',
  },
  '.cm-lp-figure:fullscreen, .cm-lp-figure.cm-lp-plot-maximized': {
    display: 'block',
    position: 'relative',
    width: '100vw',
    height: '100vh',
    margin: '0',
    padding: '0',
    border: 'none',
    borderRadius: '0',
    background: '#fff',
    overflow: 'hidden',
    cursor: 'default',
  },
  '.cm-lp-figure.cm-lp-plot-maximized': {
    position: 'fixed',
    inset: '0',
    zIndex: '1000',
  },
  '.cm-lp-figure:fullscreen .cm-lp-plot, .cm-lp-figure.cm-lp-plot-maximized .cm-lp-plot': {
    maxWidth: 'none !important',
    maxHeight: 'none !important',
    border: 'none !important',
    borderRadius: '0',
    background: '#fff',
  },
  '.cm-lp-figure:fullscreen figcaption, .cm-lp-figure.cm-lp-plot-maximized figcaption, .cm-lp-figure:fullscreen .cm-lp-figure-edit, .cm-lp-figure.cm-lp-plot-maximized .cm-lp-figure-edit, .cm-lp-figure:fullscreen .cm-lp-plot-fullscreen, .cm-lp-figure.cm-lp-plot-maximized .cm-lp-plot-fullscreen, .cm-lp-figure:fullscreen .cm-lp-plot-reveal, .cm-lp-figure.cm-lp-plot-maximized .cm-lp-plot-reveal': {
    display: 'none',
  },
  '.cm-lp-figure figcaption': {
    fontSize: '0.78em',
    color: 'var(--muted)',
    textAlign: 'center',
    paddingTop: '0.35em',
  },
  '.cm-lp-figure-missing': {
    display: 'block',
    padding: '0.6em 0.8em',
    border: '1px dashed var(--border-strong)',
    borderRadius: '6px',
    color: 'var(--muted)',
    fontSize: '0.78em',
  },
})
