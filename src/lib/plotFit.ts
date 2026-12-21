// Full-screen plot fitting, ported from the CERFACS notebook template's
// figure-fullscreen.html.
//
// A full-screen figure is centred and uniformly scaled to fit — never
// stretched. A fixed-size Bokeh/Plotly page keeps its aspect ratio, and the
// scale is capped at 2x by default so small figures are not blown up into
// unreadable type. The iframe may override the cap with data-fs-max="1.5".

export const DEFAULT_PLOT_FIT_MAX = 2

export interface FigureSize {
  width?: number
  height?: number
  max?: number
}

function parsePx(value: string | undefined): number | undefined {
  if (!value) return undefined
  const match = /^\s*(\d+(?:\.\d+)?)(?:px)?\s*$/i.exec(value)
  if (!match) return undefined
  const number = Number(match[1])
  return Number.isFinite(number) && number > 0 ? number : undefined
}

/** Reads Quarto figure attributes like `{width=1100px data-fs-max=1.5}`. */
export function parseFigureSize(attributes: string | undefined): FigureSize {
  const result: FigureSize = {}
  if (!attributes) return result
  const pattern = /([a-zA-Z0-9_-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s}]+))/g
  for (const match of attributes.matchAll(pattern)) {
    const key = match[1].toLowerCase()
    const raw = match[2] ?? match[3] ?? match[4] ?? ''
    if (key === 'width') result.width = parsePx(raw)
    else if (key === 'height') result.height = parsePx(raw)
    else if (key === 'data-fs-max' || key === 'fs-max') {
      const number = Number(raw)
      if (Number.isFinite(number) && number > 0) result.max = number
    }
  }
  return result
}

export interface PlotFit {
  width: number
  height: number
  scale: number
}

export function computePlotFit(
  width: number,
  height: number,
  boxWidth: number,
  boxHeight: number,
  max = DEFAULT_PLOT_FIT_MAX,
): PlotFit {
  const limit = Number.isFinite(max) && max > 0 ? max : DEFAULT_PLOT_FIT_MAX
  const k = Math.min(boxWidth / width, boxHeight / height, limit)
  const scale = Number.isFinite(k) && k > 0 ? k : 1
  return { width, height, scale }
}

function attrSize(frame: HTMLIFrameElement, name: 'width' | 'height', fallback: number): number {
  const raw = parseFloat(frame.getAttribute(name) ?? '')
  return Number.isFinite(raw) && raw > 0 ? raw : fallback
}

/** Captures the iframe's normal layout size before full-screen styles apply. */
export function preparePlotFit(frame: HTMLIFrameElement): void {
  const declaredWidth = Number(frame.dataset.plotWidth) || attrSize(frame, 'width', 0)
  const declaredHeight = Number(frame.dataset.plotHeight) || attrSize(frame, 'height', 0)
  const width = declaredWidth || frame.offsetWidth || 605
  const height = declaredHeight || frame.offsetHeight || 355
  frame.dataset.numtacPlotW = String(width)
  frame.dataset.numtacPlotH = String(height)
}

/** Applies the centred, uniformly scaled full-screen state; false restores it. */
export function applyPlotFit(root: HTMLElement, frame: HTMLIFrameElement, on: boolean): void {
  if (!on) {
    resetPlotFit(frame)
    return
  }

  const width =
    Number(frame.dataset.numtacPlotW) || frame.offsetWidth || attrSize(frame, 'width', 605)
  const height =
    Number(frame.dataset.numtacPlotH) || frame.offsetHeight || attrSize(frame, 'height', 355)
  const boxWidth = root.clientWidth || window.innerWidth
  const boxHeight = root.clientHeight || window.innerHeight
  const max = parseFloat(frame.getAttribute('data-fs-max') ?? '')
  const fit = computePlotFit(width, height, boxWidth, boxHeight, max)

  frame.style.position = 'absolute'
  frame.style.left = '50%'
  frame.style.top = '50%'
  frame.style.width = `${width}px`
  frame.style.height = `${height}px`
  frame.style.transformOrigin = 'center center'
  frame.style.transform = `translate(-50%, -50%) scale(${fit.scale})`
  frame.style.maxWidth = 'none'
  frame.style.maxHeight = 'none'
  frame.style.margin = '0'
  frame.style.border = 'none'
  frame.style.borderRadius = '0'
  frame.style.background = '#fff'
}

export function resetPlotFit(frame: HTMLIFrameElement): void {
  for (const property of [
    'position',
    'left',
    'top',
    'width',
    'height',
    'transform-origin',
    'transform',
    'max-width',
    'max-height',
    'margin',
    'border',
    'border-radius',
    'background',
  ]) {
    frame.style.removeProperty(property)
  }
}
