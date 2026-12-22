// Quarto-flavoured Markdown → sanitised HTML for the live preview.
//
// The preview is a *pure derived view*: it takes the editor buffer and returns
// HTML. It never writes back, and the result is sanitised with DOMPurify before
// it reaches `{@html}` because study files may come from collaborators or,
// later, from an agent.

import DOMPurify from 'dompurify'
import MarkdownIt from 'markdown-it'
import type { RendererRule } from 'markdown-it'
import { calloutPlugin } from './callout'
import { fencedDivPlugin } from './fenced-div'
import { parseFigureSize } from '../plotFit'
import { mathPlugin } from './math'

export interface RenderOptions {
  /**
   * Maps a `plots/…` reference to a URL the webview can load. Returning null
   * falls back to a plain `<img>`, which is what happens while the preview
   * server is unavailable.
   */
  resolvePlot?: (relative: string) => string | null
}

interface RenderEnv {
  resolvePlot?: (relative: string) => string | null
}

const md = new MarkdownIt({
  html: true,
  linkify: false,
  typographer: false,
  breaks: false,
})

md.use(mathPlugin).use(calloutPlugin).use(fencedDivPlugin)

// Stable ids on headings, so `#section` links and future TOCs work.
md.core.ruler.push('heading_ids', (state: any) => {
  const seen = new Map<string, number>()
  for (let index = 0; index < state.tokens.length; index += 1) {
    const token = state.tokens[index]
    if (token.type !== 'heading_open') continue
    const inline = state.tokens[index + 1]
    const base = slugify(inline?.content ?? '') || 'section'
    const count = seen.get(base) ?? 0
    seen.set(base, count + 1)
    token.attrSet('id', count === 0 ? base : `${base}-${count + 1}`)
  }
})

// Quarto figures: `![caption](plots/x.html){width=1100px}`. Pandoc's attribute
// block is not Markdown, so stash it in the image URL fragment for imageRule
// to read and strip before the plot URL is resolved.
const FIGURE_ATTRIBUTES = /(!\[[^\]]*\]\()([^)\n]+)(\))\{([^}]*)\}/g

function encodeFigureAttributes(source: string): string {
  return source.replace(
    FIGURE_ATTRIBUTES,
    (_full, head: string, url: string, tail: string, attributes: string) => {
      const clean = attributes.trim()
      if (!clean) return `${head}${url}${tail}`
      return `${head}${url}#numtac-attrs=${encodeURIComponent(clean)}${tail}`
    },
  )
}

/**
 * Quarto hides the `#|` option lines at the top of a code chunk. Mirror that,
 * but only immediately after a fence opener, so `#|` in prose is untouched.
 */
function stripChunkOptions(source: string): string {
  return source.replace(/(^```[^\n]*\n)((?:#\|[^\n]*\n)+)/gm, '$1')
}

/** Quarto never renders the YAML frontmatter; the preview must not either. */
function stripFrontmatter(source: string): string {
  const text = source.replace(/^\uFEFF/, '')
  const match = /^---\r?\n[\s\S]*?\r?\n---\r?\n?/.exec(text)
  return match ? text.slice(match[0].length) : source
}

const defaultImage = md.renderer.rules.image!

const imageRule: RendererRule = (tokens, index, options, env, self) => {
  const token = tokens[index]
  const raw = token.attrGet('src')
  let source = typeof raw === 'string' ? raw : ''
  let attributes = ''
  const marker = '#numtac-attrs='
  const markerAt = source.indexOf(marker)
  if (markerAt >= 0) {
    attributes = decodeURIComponent(source.slice(markerAt + marker.length))
    source = source.slice(0, markerAt)
  }
  const size = parseFigureSize(attributes)
  const resolve = (env as RenderEnv | undefined)?.resolvePlot
  const url = resolve?.(source)

  if (!url) return defaultImage(tokens, index, options, env, self)

  const caption = self.renderInlineAsText(token.children ?? [], options, env)
  const escapedUrl = md.utils.escapeHtml(url)
  const escapedCaption = md.utils.escapeHtml(caption)
  const escapedSource = md.utils.escapeHtml(source)

  if (/\.html?$/i.test(source)) {
    const sizeAttrs = [
      size.width ? ` data-plot-width="${size.width}"` : '',
      size.height ? ` data-plot-height="${size.height}"` : '',
      size.max ? ` data-fs-max="${size.max}"` : '',
    ].join('')
    return (
      `<iframe class="plot-embed" src="${escapedUrl}" title="${escapedCaption}"` +
      ` data-plot-source="${escapedSource}"${sizeAttrs}` +
      ` loading="lazy" sandbox="allow-scripts allow-popups allow-downloads"` +
      ` referrerpolicy="no-referrer"></iframe>`
    )
  }

  return `<img src="${escapedUrl}" alt="${escapedCaption}" loading="lazy">`
}

md.renderer.rules.image = imageRule

function slugify(text: string): string {
  return text
    .toLowerCase()
    .replace(/[`*_~[\](){}#$]/g, '')
    .replace(/[^a-z0-9\s-]/g, '')
    .trim()
    .replace(/\s+/g, '-')
    .slice(0, 64)
}

/** Renders inline Markdown (e.g. a table cell) to sanitised HTML. */
export function renderInline(source: string): string {
  const raw = md.renderInline(source)
  return DOMPurify.sanitize(raw, {
    USE_PROFILES: { html: true, mathMl: true },
  })
}

/** Renders one stage document to sanitised HTML. */
export function renderQmd(source: string, options: RenderOptions = {}): string {
  const prepared = encodeFigureAttributes(stripChunkOptions(stripFrontmatter(source)))
  const raw = md.render(prepared, { resolvePlot: options.resolvePlot } satisfies RenderEnv)

  return DOMPurify.sanitize(raw, {
    USE_PROFILES: { html: true, mathMl: true },
    ADD_TAGS: ['iframe'],
    ADD_ATTR: [
      'sandbox',
      'referrerpolicy',
      'loading',
      'data-plot-source',
      'data-plot-width',
      'data-plot-height',
      'data-fs-max',
    ],
  })
}
