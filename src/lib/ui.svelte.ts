/** Small, persisted UI preferences: document text size and panel widths. */

import { type Stage } from './stages'

const FONT_KEY = 'numtac.fontSize'
const UI_SCALE_KEY = 'numtac.uiScale'
const SPLIT_KEY = 'numtac.splitRatio'
const OPENCODE_WIDTH_KEY = 'numtac.opencodeWidth'
const OPENCODE_OPEN_KEY = 'numtac.opencodeOpen'
const OUTLINE_OPEN_KEY = 'numtac.outlineOpen'
const OUTLINE_WIDTH_KEY = 'numtac.outlineWidth'
const SIDEBAR_KEY = 'numtac.sidebarWidth'
const SIDEBAR_OPEN_KEY = 'numtac.sidebarOpen'
const EDITOR_WIDTH_KEY = 'numtac.editorWidth'
const EDITOR_FULL_KEY = 'numtac.editorFull'
const PREVIEW_WIDTH_KEY = 'numtac.previewWidth'
const PREVIEW_FULL_KEY = 'numtac.previewFull'
const EDITOR_FONT_KEY = 'numtac.editorFont'
const EDITOR_LINE_HEIGHT_KEY = 'numtac.editorLineHeight'
const CURSOR_STYLE_KEY = 'numtac.cursorStyle'
const TEXT_COLOR_KEY = 'numtac.editorTextColor'
const CURSOR_COLOR_KEY = 'numtac.cursorColor'
const CURSOR_BLINK_KEY = 'numtac.cursorBlink'
const SELECTION_COLOR_KEY = 'numtac.selectionColor'
const EDITOR_PALETTE_KEY = 'numtac.editorPalette'
const EDITOR_BACKGROUND_KEY = 'numtac.editorBackground'
const CODE_HIGHLIGHT_KEY = 'numtac.codeHighlight'
const CODE_HIGHLIGHT_TOP_KEY = 'numtac.codeHighlightTop'
const CODE_HIGHLIGHT_BOTTOM_KEY = 'numtac.codeHighlightBottom'
const LINE_NUMBERS_KEY = 'numtac.editorLineNumbers'
const ACTIVE_LINE_KEY = 'numtac.editorActiveLine'
const WORD_WRAP_KEY = 'numtac.editorWordWrap'
const STAGE_ORDER_KEY = 'numtac.stageOrder'

export const FONT_MIN = 10
export const FONT_MAX = 22
export const FONT_DEFAULT = 14
/** Interface scale: every rem in the app is measured against this root size. */
export const UI_SCALE_MIN = 0.8
export const UI_SCALE_MAX = 1.4
export const UI_SCALE_STEP = 0.05
export const UI_SCALE_DEFAULT = 1
const ROOT_FONT_PX = 16
export const SIDEBAR_DEFAULT = 240
export const SIDEBAR_MIN = 180
export const SIDEBAR_MAX = 420
/** The tabs on the left of the strip, in the order the scientist arranged. */
export const STAGE_ORDER_DEFAULT: readonly Stage[] = [
  'instruct',
  'scratchpad',
  'results',
  'present',
  'draft',
  'publish',
]

/** The tabs pinned to the right of the same strip: page, board and log. */
export const STAGE_PINNED: readonly Stage[] = ['dashboard', 'billboard', 'decisions']

export const SPLIT_DEFAULT = 0.5
export const SPLIT_MIN = 0.2
export const SPLIT_MAX = 0.85
export const OPENCODE_WIDTH_DEFAULT = 520
export const OPENCODE_WIDTH_MIN = 320
export const OPENCODE_WIDTH_MAX = 900
export const OUTLINE_WIDTH_DEFAULT = 220
export const OUTLINE_WIDTH_MIN = 140
export const OUTLINE_WIDTH_MAX = 360
export const EDITOR_WIDTH_DEFAULT = 44
export const PREVIEW_WIDTH_DEFAULT = 46
export const WIDTH_MIN = 30
export const WIDTH_MAX = 80

export const LINE_HEIGHT_MIN = 1.2
export const LINE_HEIGHT_MAX = 2.1
export const LINE_HEIGHT_DEFAULT = 1.65
export const EDITOR_FONT_DEFAULT = 'system'
export const CURSOR_DEFAULT: CursorStyle = 'line'
export const PALETTE_DEFAULT: EditorPaletteId = 'studio'
export const PAPER_BG = '#f9f4e2'
export const PAPER_INK = '#3b3226'
export const PAPER_BG_IMAGE = 'url("/paper-grain.png")'

export type CursorStyle = 'line' | 'block' | 'underline'
export type EditorPaletteId =
  | 'studio'
  | 'light'
  | 'dark'
  | 'sepia'
  | 'nord'
  | 'vscode-dark'
  | 'vscode-light'
  | 'obsidian-dark'
  | 'obsidian-light'
  | 'monokai'
  | 'lyx'
  | 'word'
export type EditorBackgroundId = 'palette' | 'paper'
export const BACKGROUND_DEFAULT: EditorBackgroundId = 'palette'
export const EDITOR_BACKGROUNDS: { id: EditorBackgroundId; label: string }[] = [
  { id: 'palette', label: 'Palette' },
  { id: 'paper', label: 'Paper (CERFACS)' },
]

export type CodeHighlightId =
  | 'parchment'
  | 'sage'
  | 'sky'
  | 'rose'
  | 'lavender'
  | 'graphite'
  | 'custom'

export const CODE_HIGHLIGHT_DEFAULT: CodeHighlightId = 'parchment'
export const CODE_HIGHLIGHT_DEFAULT_TOP = '#fff6c9'
export const CODE_HIGHLIGHT_DEFAULT_BOTTOM = '#f5dd8f'

interface CodeHighlightPreset {
  top: string
  bottom: string
  border: string
  shadow: string
}

const CODE_HIGHLIGHT_PRESETS: Record<
  Exclude<CodeHighlightId, 'custom'>,
  CodeHighlightPreset
> = {
  parchment: {
    top: CODE_HIGHLIGHT_DEFAULT_TOP,
    bottom: CODE_HIGHLIGHT_DEFAULT_BOTTOM,
    border: 'rgba(132, 92, 24, 0.38)',
    shadow: 'rgba(82, 62, 32, 0.14)',
  },
  sage: {
    top: '#f1f8e2',
    bottom: '#cfe3b6',
    border: 'rgba(74, 108, 54, 0.38)',
    shadow: 'rgba(50, 70, 35, 0.14)',
  },
  sky: {
    top: '#eef7ff',
    bottom: '#bfdcf2',
    border: 'rgba(46, 98, 142, 0.38)',
    shadow: 'rgba(35, 60, 85, 0.14)',
  },
  rose: {
    top: '#fff0f3',
    bottom: '#f3c3cd',
    border: 'rgba(146, 66, 84, 0.38)',
    shadow: 'rgba(90, 40, 50, 0.13)',
  },
  lavender: {
    top: '#f5f1ff',
    bottom: '#d8c9f2',
    border: 'rgba(92, 72, 146, 0.38)',
    shadow: 'rgba(60, 45, 90, 0.13)',
  },
  graphite: {
    top: '#f3f5f7',
    bottom: '#cbd2da',
    border: 'rgba(70, 82, 96, 0.38)',
    shadow: 'rgba(45, 55, 65, 0.14)',
  },
}

export const CODE_HIGHLIGHT_OPTIONS: { id: CodeHighlightId; label: string }[] = [
  { id: 'parchment', label: 'Parchment' },
  { id: 'sage', label: 'Sage' },
  { id: 'sky', label: 'Sky' },
  { id: 'rose', label: 'Rose' },
  { id: 'lavender', label: 'Lavender' },
  { id: 'graphite', label: 'Graphite' },
  { id: 'custom', label: 'Custom' },
]

export interface ResolvedCodeHighlight {
  inline: string
  block: string
  gloss: string
  border: string
  blockShadow: string
}

function normaliseHex(value: string, fallback: string): string {
  const trimmed = value.trim()
  return /^#[0-9a-f]{6}$/i.test(trimmed) ? trimmed.toLowerCase() : fallback
}

function hexRgb(hex: string): [number, number, number] {
  const clean = normaliseHex(hex, CODE_HIGHLIGHT_DEFAULT_TOP).slice(1)
  return [
    parseInt(clean.slice(0, 2), 16),
    parseInt(clean.slice(2, 4), 16),
    parseInt(clean.slice(4, 6), 16),
  ]
}

function rgba(hex: string, alpha: number): string {
  const [r, g, b] = hexRgb(hex)
  return `rgba(${r}, ${g}, ${b}, ${alpha})`
}

/** Builds the Paper highlight CSS strings for a preset or the two Custom colours. */
export function resolveCodeHighlight(
  id: CodeHighlightId,
  top: string,
  bottom: string,
): ResolvedCodeHighlight {
  const preset =
    id === 'custom'
      ? null
      : (CODE_HIGHLIGHT_PRESETS[id as Exclude<CodeHighlightId, 'custom'>] ??
        CODE_HIGHLIGHT_PRESETS.parchment)
  const topHex = preset ? preset.top : normaliseHex(top, CODE_HIGHLIGHT_DEFAULT_TOP)
  const bottomHex = preset
    ? preset.bottom
    : normaliseHex(bottom, CODE_HIGHLIGHT_DEFAULT_BOTTOM)
  const border = preset ? preset.border : 'rgba(108, 88, 56, 0.38)'
  const shadow = preset ? preset.shadow : 'rgba(70, 55, 35, 0.14)'
  return {
    inline: `linear-gradient(180deg, ${rgba(topHex, 0.97)} 0%, ${rgba(bottomHex, 0.82)} 100%)`,
    block: `linear-gradient(180deg, ${rgba(topHex, 0.99)} 0%, ${rgba(bottomHex, 0.86)} 100%)`,
    gloss: `inset 0 1px 0 rgba(255, 255, 255, 0.82), inset 0 0 0 1px ${border}, 0 1px 2px ${shadow}`,
    border,
    blockShadow: `inset 0 1px 0 rgba(255, 255, 255, 0.80), 0 2px 6px ${shadow}`,
  }
}

export interface EditorPalette {
  id: EditorPaletteId
  label: string
  bg: string
  text: string
  muted: string
  accent: string
  accent2: string
  warn: string
  selection: string
  cursor: string
  activeLine: string
  codeBg: string
  border: string
}

/** Editor colour palettes. `studio` follows the app's light/dark theme. */
export const EDITOR_PALETTES: EditorPalette[] = [
  {
    id: 'studio',
    label: 'Studio (app)',
    bg: 'var(--bg)',
    text: 'var(--text)',
    muted: 'var(--muted)',
    accent: 'var(--accent)',
    accent2: 'var(--accent-2)',
    warn: 'var(--warn)',
    selection: 'var(--selected)',
    cursor: 'var(--accent)',
    activeLine: 'var(--hover)',
    codeBg: 'var(--code-bg)',
    border: 'var(--border-strong)',
  },
  {
    id: 'light',
    label: 'Light',
    bg: '#ffffff',
    text: '#1f2328',
    muted: '#6b7280',
    accent: '#2563eb',
    accent2: '#0f766e',
    warn: '#b45309',
    selection: 'rgba(37, 99, 235, 0.22)',
    cursor: '#1f2328',
    activeLine: 'rgba(0, 0, 0, 0.035)',
    codeBg: 'rgba(0, 0, 0, 0.05)',
    border: 'rgba(0, 0, 0, 0.18)',
  },
  {
    id: 'dark',
    label: 'Dark',
    bg: '#16181d',
    text: '#e6e8ec',
    muted: '#9aa0aa',
    accent: '#7aa2ff',
    accent2: '#4fd1c5',
    warn: '#e0a63c',
    selection: 'rgba(122, 162, 255, 0.3)',
    cursor: '#e6e8ec',
    activeLine: 'rgba(255, 255, 255, 0.06)',
    codeBg: 'rgba(255, 255, 255, 0.08)',
    border: 'rgba(255, 255, 255, 0.2)',
  },
  {
    id: 'sepia',
    label: 'Sepia',
    bg: '#f6efe3',
    text: '#3b3226',
    muted: '#7a6a55',
    accent: '#8a5a2b',
    accent2: '#2f6f5e',
    warn: '#9a6a1f',
    selection: 'rgba(138, 90, 43, 0.22)',
    cursor: '#3b3226',
    activeLine: 'rgba(59, 50, 38, 0.06)',
    codeBg: 'rgba(59, 50, 38, 0.07)',
    border: 'rgba(59, 50, 38, 0.2)',
  },
  {
    id: 'nord',
    label: 'Nord',
    bg: '#2e3440',
    text: '#d8dee9',
    muted: '#8f9aab',
    accent: '#88c0d0',
    accent2: '#a3be8c',
    warn: '#ebcb8b',
    selection: 'rgba(136, 192, 208, 0.28)',
    cursor: '#d8dee9',
    activeLine: 'rgba(216, 222, 233, 0.07)',
    codeBg: 'rgba(216, 222, 233, 0.08)',
    border: 'rgba(216, 222, 233, 0.2)',
  },
  {
    id: 'vscode-dark',
    label: 'VS Code Dark',
    bg: '#1f1f1f',
    text: '#cccccc',
    muted: '#6e7681',
    accent: '#0078d4',
    accent2: '#4daafc',
    warn: '#cca700',
    selection: 'rgba(0, 120, 212, 0.30)',
    cursor: '#cccccc',
    activeLine: 'rgba(255, 255, 255, 0.06)',
    codeBg: '#2b2b2b',
    border: '#2b2b2b',
  },
  {
    id: 'vscode-light',
    label: 'VS Code Light',
    bg: '#ffffff',
    text: '#3b3b3b',
    muted: '#6e7681',
    accent: '#005fb8',
    accent2: '#0451a5',
    warn: '#bf8803',
    selection: 'rgba(0, 95, 184, 0.22)',
    cursor: '#3b3b3b',
    activeLine: '#f2f2f2',
    codeBg: '#f8f8f8',
    border: '#e5e5e5',
  },
  {
    id: 'obsidian-dark',
    label: 'Obsidian Dark',
    bg: '#1c1c1c',
    text: '#dadada',
    muted: '#b3b3b3',
    accent: '#a68af9',
    accent2: '#53dfdd',
    warn: '#e9973f',
    selection: 'rgba(166, 138, 249, 0.33)',
    cursor: '#dadada',
    activeLine: 'rgba(255, 255, 255, 0.065)',
    codeBg: '#232323',
    border: '#333333',
  },
  {
    id: 'obsidian-light',
    label: 'Obsidian Light',
    bg: '#ffffff',
    text: '#222222',
    muted: '#5c5c5c',
    accent: '#8a5cf5',
    accent2: '#00bfbc',
    warn: '#ec7500',
    selection: 'rgba(138, 92, 245, 0.20)',
    cursor: '#222222',
    activeLine: 'rgba(0, 0, 0, 0.04)',
    codeBg: '#fafafa',
    border: '#e4e4e4',
  },
  {
    id: 'monokai',
    label: 'Sublime Text (Monokai)',
    bg: '#272822',
    text: '#f8f8f2',
    muted: '#75715e',
    accent: '#66d9ef',
    accent2: '#a6e22e',
    warn: '#fd971f',
    selection: '#49483e',
    cursor: '#f8f8f2',
    activeLine: '#3e3d32',
    codeBg: '#3e3d32',
    border: '#49483e',
  },
  {
    id: 'lyx',
    label: 'LyX Classic',
    bg: '#faf0e6',
    text: '#000000',
    muted: '#666666',
    accent: '#00008b',
    accent2: '#008080',
    warn: '#8b0000',
    selection: '#add8e6',
    cursor: '#000000',
    activeLine: 'rgba(0, 0, 0, 0.045)',
    codeBg: '#f0ffff',
    border: '#bfbfbf',
  },
  {
    id: 'word',
    label: 'Word (Office)',
    bg: '#ffffff',
    text: '#323130',
    muted: '#605e5c',
    accent: '#0f6cbd',
    accent2: '#038387',
    warn: '#ca5010',
    selection: 'rgba(15, 108, 189, 0.20)',
    cursor: '#323130',
    activeLine: '#f3f2f1',
    codeBg: '#f3f2f1',
    border: '#d2d0ce',
  },
]

export const EDITOR_FONTS = [
  {
    id: 'system',
    label: 'System mono',
    stack: 'ui-monospace, SFMono-Regular, "SF Mono", Menlo, monospace',
  },
  {
    id: 'sfmono',
    label: 'SF Mono',
    stack: '"SF Mono", ui-monospace, Menlo, monospace',
  },
  { id: 'menlo', label: 'Menlo', stack: 'Menlo, "SF Mono", monospace' },
  {
    id: 'courier',
    label: 'Courier',
    stack: '"Courier New", Courier, monospace',
  },
] as const

export const CURSOR_STYLES: { id: CursorStyle; label: string }[] = [
  { id: 'line', label: 'Line' },
  { id: 'block', label: 'Block' },
  { id: 'underline', label: 'Underline' },
]

function editorFontStack(id: string): string {
  return (
    EDITOR_FONTS.find((font) => font.id === id)?.stack ??
    EDITOR_FONTS[0].stack
  )
}

function read(key: string, fallback: number, min: number, max: number): number {
  try {
    const raw = localStorage.getItem(key)
    if (raw === null) return fallback
    const value = Number(raw)
    return Number.isFinite(value) ? Math.min(max, Math.max(min, value)) : fallback
  } catch {
    return fallback
  }
}

function write(key: string, value: number | boolean): void {
  try {
    localStorage.setItem(key, typeof value === 'boolean' ? (value ? '1' : '0') : String(value))
  } catch {
    // A webview with storage disabled simply forgets the preference.
  }
}

function readFlag(key: string, fallback: boolean): boolean {
  try {
    const raw = localStorage.getItem(key)
    return raw === null ? fallback : raw === '1'
  } catch {
    return fallback
  }
}

function readString(key: string, fallback: string): string {
  try {
    return localStorage.getItem(key) ?? fallback
  } catch {
    return fallback
  }
}

/** Keeps a saved order usable: unknown ids dropped, missing ones appended. */
function normalizeStageOrder(value: unknown): Stage[] {
  const order: Stage[] = []
  const seen = new Set<Stage>()
  if (Array.isArray(value)) {
    for (const item of value) {
      if (typeof item !== 'string') continue
      const stage = STAGE_ORDER_DEFAULT.find((candidate) => candidate === item)
      if (stage && !seen.has(stage)) {
        order.push(stage)
        seen.add(stage)
      }
    }
  }
  for (const stage of STAGE_ORDER_DEFAULT) {
    if (seen.has(stage)) continue
    // Put a stage that an older saved order never knew about back at its
    // default position relative to the stages that are present.
    const base = STAGE_ORDER_DEFAULT.indexOf(stage)
    let insertAt = order.length
    for (let next = base + 1; next < STAGE_ORDER_DEFAULT.length; next += 1) {
      const position = order.indexOf(STAGE_ORDER_DEFAULT[next])
      if (position >= 0) {
        insertAt = position
        break
      }
    }
    order.splice(insertAt, 0, stage)
    seen.add(stage)
  }
  return order
}

function readStageOrder(): Stage[] {
  try {
    return normalizeStageOrder(JSON.parse(localStorage.getItem(STAGE_ORDER_KEY) ?? 'null'))
  } catch {
    return normalizeStageOrder(null)
  }
}

function writeStageOrder(order: Stage[]): void {
  try {
    localStorage.setItem(STAGE_ORDER_KEY, JSON.stringify(order))
  } catch {
    // A webview with storage disabled simply forgets the preference.
  }
}

function readChoice<T extends string>(
  key: string,
  fallback: T,
  allowed: readonly T[],
): T {
  const raw = readString(key, fallback)
  return (allowed as readonly string[]).includes(raw) ? (raw as T) : fallback
}

function readColor(key: string): string {
  const raw = readString(key, '')
  return /^#[0-9a-f]{6}$/i.test(raw) ? raw : ''
}

function writeString(key: string, value: string): void {
  try {
    localStorage.setItem(key, value)
  } catch {
    // A webview with storage disabled simply forgets the preference.
  }
}

function clampWidth(value: number): number {
  return Math.round(Math.min(WIDTH_MAX, Math.max(WIDTH_MIN, value)))
}

class UiStore {
  /** Document text size in px, applied to the editors and the previews. */
  fontSize = $state(FONT_DEFAULT)
  /** Interface scale: panels, tables, buttons and labels. */
  uiScale = $state(UI_SCALE_DEFAULT)
  /** Editor share of the split, 0.2 … 0.85. */
  splitRatio = $state(SPLIT_DEFAULT)

  /** Left-group tab order; Dashboard and Decisions stay pinned on the right. */
  stageOrder = $state<Stage[]>(readStageOrder())
  /** Shared OpenCode pane width in px. */
  opencodeWidth = $state(OPENCODE_WIDTH_DEFAULT)
  /** Whether the shared OpenCode pane is expanded on prose stages. */
  opencodeOpen = $state(true)
  /** Whether the live editor shows its heading outline. */
  outlineOpen = $state(true)
  /** Outline pane width in px. */
  outlineWidth = $state(OUTLINE_WIDTH_DEFAULT)
  /** Chapter list width in px. */
  sidebarWidth = $state(SIDEBAR_DEFAULT)
  /** Whether the chapter list pane is expanded. */
  sidebarOpen = $state(true)
  /** Editor text column in rem; ignored when `editorFull` is set. */
  editorWidth = $state(EDITOR_WIDTH_DEFAULT)
  editorFull = $state(false)
  /** Preview text column in rem; ignored when `previewFull` is set. */
  previewWidth = $state(PREVIEW_WIDTH_DEFAULT)
  previewFull = $state(false)
  /** Monospace family for the source editor. */
  editorFont = $state(EDITOR_FONT_DEFAULT)
  /** Source-editor line height, unitless. */
  editorLineHeight = $state(LINE_HEIGHT_DEFAULT)
  cursorStyle = $state<CursorStyle>(CURSOR_DEFAULT)
  /** `''` follows the palette (and the paper ink on Paper). */
  editorTextColor = $state('')
  /** `''` follows the palette. */
  cursorColor = $state('')
  cursorBlink = $state(true)
  /** `''` follows the palette. */
  selectionColor = $state('')
  editorPalette = $state<EditorPaletteId>(PALETTE_DEFAULT)
  editorBackground = $state<EditorBackgroundId>(BACKGROUND_DEFAULT)
  codeHighlight = $state<CodeHighlightId>(CODE_HIGHLIGHT_DEFAULT)
  codeHighlightTop = $state(CODE_HIGHLIGHT_DEFAULT_TOP)
  codeHighlightBottom = $state(CODE_HIGHLIGHT_DEFAULT_BOTTOM)
  lineNumbers = $state(true)
  activeLine = $state(true)
  wordWrap = $state(true)

  constructor() {
    this.fontSize = read(FONT_KEY, FONT_DEFAULT, FONT_MIN, FONT_MAX)
    this.uiScale = read(UI_SCALE_KEY, UI_SCALE_DEFAULT, UI_SCALE_MIN, UI_SCALE_MAX)
    this.splitRatio = read(SPLIT_KEY, SPLIT_DEFAULT, SPLIT_MIN, SPLIT_MAX)
    this.opencodeWidth = read(
      OPENCODE_WIDTH_KEY,
      OPENCODE_WIDTH_DEFAULT,
      OPENCODE_WIDTH_MIN,
      OPENCODE_WIDTH_MAX,
    )
    this.opencodeOpen = readFlag(OPENCODE_OPEN_KEY, true)
    this.outlineOpen = readFlag(OUTLINE_OPEN_KEY, true)
    this.outlineWidth = read(
      OUTLINE_WIDTH_KEY,
      OUTLINE_WIDTH_DEFAULT,
      OUTLINE_WIDTH_MIN,
      OUTLINE_WIDTH_MAX,
    )
    this.sidebarWidth = read(SIDEBAR_KEY, SIDEBAR_DEFAULT, SIDEBAR_MIN, SIDEBAR_MAX)
    this.sidebarOpen = readFlag(SIDEBAR_OPEN_KEY, true)
    this.editorWidth = read(EDITOR_WIDTH_KEY, EDITOR_WIDTH_DEFAULT, WIDTH_MIN, WIDTH_MAX)
    this.editorFull = readFlag(EDITOR_FULL_KEY, false)
    this.previewWidth = read(PREVIEW_WIDTH_KEY, PREVIEW_WIDTH_DEFAULT, WIDTH_MIN, WIDTH_MAX)
    this.previewFull = readFlag(PREVIEW_FULL_KEY, false)
    this.editorFont = readChoice(
      EDITOR_FONT_KEY,
      EDITOR_FONT_DEFAULT,
      EDITOR_FONTS.map((font) => font.id),
    )
    this.editorLineHeight = read(
      EDITOR_LINE_HEIGHT_KEY,
      LINE_HEIGHT_DEFAULT,
      LINE_HEIGHT_MIN,
      LINE_HEIGHT_MAX,
    )
    this.cursorStyle = readChoice(
      CURSOR_STYLE_KEY,
      CURSOR_DEFAULT,
      CURSOR_STYLES.map((style) => style.id),
    )
    this.editorTextColor = readColor(TEXT_COLOR_KEY)
    this.cursorColor = readColor(CURSOR_COLOR_KEY)
    this.cursorBlink = readFlag(CURSOR_BLINK_KEY, true)
    this.selectionColor = readColor(SELECTION_COLOR_KEY)
    this.editorPalette = readChoice(
      EDITOR_PALETTE_KEY,
      PALETTE_DEFAULT,
      EDITOR_PALETTES.map((palette) => palette.id),
    )
    this.editorBackground = readChoice(
      EDITOR_BACKGROUND_KEY,
      BACKGROUND_DEFAULT,
      EDITOR_BACKGROUNDS.map((background) => background.id),
    )
    this.codeHighlight = readChoice(
      CODE_HIGHLIGHT_KEY,
      CODE_HIGHLIGHT_DEFAULT,
      CODE_HIGHLIGHT_OPTIONS.map((option) => option.id),
    )
    this.codeHighlightTop = readColor(CODE_HIGHLIGHT_TOP_KEY) || CODE_HIGHLIGHT_DEFAULT_TOP
    this.codeHighlightBottom =
      readColor(CODE_HIGHLIGHT_BOTTOM_KEY) || CODE_HIGHLIGHT_DEFAULT_BOTTOM
    this.lineNumbers = readFlag(LINE_NUMBERS_KEY, true)
    this.activeLine = readFlag(ACTIVE_LINE_KEY, true)
    this.wordWrap = readFlag(WORD_WRAP_KEY, true)
    this.applyFont()
    this.applyUiScale()
    this.applyWidths()
    this.applyEditor()
  }

  /** Scales the whole interface; the document text keeps its own size. */
  setUiScale(value: number): void {
    const rounded = Math.round(Math.min(UI_SCALE_MAX, Math.max(UI_SCALE_MIN, value)) * 100) / 100
    this.uiScale = rounded
    write(UI_SCALE_KEY, rounded)
    this.applyUiScale()
  }

  resetUiScale(): void {
    this.setUiScale(UI_SCALE_DEFAULT)
  }

  setFontSize(value: number): void {
    this.fontSize = Math.round(Math.min(FONT_MAX, Math.max(FONT_MIN, value)))
    write(FONT_KEY, this.fontSize)
    this.applyFont()
  }

  stepFont(delta: number): void {
    this.setFontSize(this.fontSize + delta)
  }

  resetFont(): void {
    this.setFontSize(FONT_DEFAULT)
  }

  setSplitRatio(value: number): void {
    this.splitRatio = Math.min(SPLIT_MAX, Math.max(SPLIT_MIN, value))
    write(SPLIT_KEY, this.splitRatio)
  }

  resetSplit(): void {
    this.setSplitRatio(SPLIT_DEFAULT)
  }

  setStageOrder(order: Stage[]): void {
    this.stageOrder = normalizeStageOrder(order)
    writeStageOrder(this.stageOrder)
  }

  /** Moves the tab at `from` so that it lands at index `to`. */
  moveStage(from: number, to: number): void {
    const order = [...this.stageOrder]
    if (from < 0 || from >= order.length || to < 0 || to >= order.length) return
    if (from === to) return
    const [moved] = order.splice(from, 1)
    order.splice(to, 0, moved)
    this.setStageOrder(order)
  }

  resetStageOrder(): void {
    this.setStageOrder([...STAGE_ORDER_DEFAULT])
  }

  setOpencodeWidth(value: number): void {
    this.opencodeWidth = Math.round(
      Math.min(OPENCODE_WIDTH_MAX, Math.max(OPENCODE_WIDTH_MIN, value)),
    )
    write(OPENCODE_WIDTH_KEY, this.opencodeWidth)
  }

  resetOpencodeWidth(): void {
    this.setOpencodeWidth(OPENCODE_WIDTH_DEFAULT)
  }

  setOpencodeOpen(value: boolean): void {
    this.opencodeOpen = value
    write(OPENCODE_OPEN_KEY, value)
  }

  toggleOpencode(): void {
    this.setOpencodeOpen(!this.opencodeOpen)
  }

  setOutlineOpen(value: boolean): void {
    this.outlineOpen = value
    write(OUTLINE_OPEN_KEY, value)
  }

  setOutlineWidth(value: number): void {
    this.outlineWidth = Math.round(
      Math.min(OUTLINE_WIDTH_MAX, Math.max(OUTLINE_WIDTH_MIN, value)),
    )
    write(OUTLINE_WIDTH_KEY, this.outlineWidth)
  }

  resetOutlineWidth(): void {
    this.setOutlineWidth(OUTLINE_WIDTH_DEFAULT)
  }

  setEditorWidth(value: number): void {
    this.editorWidth = clampWidth(value)
    this.editorFull = false
    write(EDITOR_WIDTH_KEY, this.editorWidth)
    write(EDITOR_FULL_KEY, false)
    this.applyWidths()
  }

  setEditorFull(value: boolean): void {
    this.editorFull = value
    write(EDITOR_FULL_KEY, value)
    this.applyWidths()
  }

  setPreviewWidth(value: number): void {
    this.previewWidth = clampWidth(value)
    this.previewFull = false
    write(PREVIEW_WIDTH_KEY, this.previewWidth)
    write(PREVIEW_FULL_KEY, false)
    this.applyWidths()
  }

  setPreviewFull(value: boolean): void {
    this.previewFull = value
    write(PREVIEW_FULL_KEY, value)
    this.applyWidths()
  }

  setEditorFont(value: string): void {
    this.editorFont = EDITOR_FONTS.some((font) => font.id === value)
      ? value
      : EDITOR_FONT_DEFAULT
    writeString(EDITOR_FONT_KEY, this.editorFont)
    this.applyEditor()
  }

  setEditorLineHeight(value: number): void {
    this.editorLineHeight = Math.round(
      Math.min(LINE_HEIGHT_MAX, Math.max(LINE_HEIGHT_MIN, value)) * 100,
    ) / 100
    write(EDITOR_LINE_HEIGHT_KEY, this.editorLineHeight)
    this.applyEditor()
  }

  setCursorStyle(value: CursorStyle): void {
    this.cursorStyle = value
    writeString(CURSOR_STYLE_KEY, value)
    this.applyEditor()
  }

  setEditorTextColor(value: string): void {
    this.editorTextColor = /^#[0-9a-f]{6}$/i.test(value) ? value : ''
    writeString(TEXT_COLOR_KEY, this.editorTextColor)
    this.applyEditor()
  }

  setCursorColor(value: string): void {
    this.cursorColor = /^#[0-9a-f]{6}$/i.test(value) ? value : ''
    writeString(CURSOR_COLOR_KEY, this.cursorColor)
    this.applyEditor()
  }

  setCursorBlink(value: boolean): void {
    this.cursorBlink = value
    write(CURSOR_BLINK_KEY, value)
    this.applyEditor()
  }

  setSelectionColor(value: string): void {
    this.selectionColor = /^#[0-9a-f]{6}$/i.test(value) ? value : ''
    writeString(SELECTION_COLOR_KEY, this.selectionColor)
    this.applyEditor()
  }

  setEditorPalette(value: EditorPaletteId): void {
    this.editorPalette = EDITOR_PALETTES.some((palette) => palette.id === value)
      ? value
      : PALETTE_DEFAULT
    writeString(EDITOR_PALETTE_KEY, this.editorPalette)
    this.applyEditor()
  }

  setEditorBackground(value: EditorBackgroundId): void {
    this.editorBackground = EDITOR_BACKGROUNDS.some((background) => background.id === value)
      ? value
      : BACKGROUND_DEFAULT
    writeString(EDITOR_BACKGROUND_KEY, this.editorBackground)
    this.applyEditor()
  }

  setCodeHighlight(value: CodeHighlightId): void {
    this.codeHighlight = CODE_HIGHLIGHT_OPTIONS.some((option) => option.id === value)
      ? value
      : CODE_HIGHLIGHT_DEFAULT
    writeString(CODE_HIGHLIGHT_KEY, this.codeHighlight)
    this.applyEditor()
  }

  setCodeHighlightTop(value: string): void {
    this.codeHighlightTop = normaliseHex(value, CODE_HIGHLIGHT_DEFAULT_TOP)
    writeString(CODE_HIGHLIGHT_TOP_KEY, this.codeHighlightTop)
    this.applyEditor()
  }

  setCodeHighlightBottom(value: string): void {
    this.codeHighlightBottom = normaliseHex(value, CODE_HIGHLIGHT_DEFAULT_BOTTOM)
    writeString(CODE_HIGHLIGHT_BOTTOM_KEY, this.codeHighlightBottom)
    this.applyEditor()
  }

  resetCodeHighlight(): void {
    this.codeHighlight = CODE_HIGHLIGHT_DEFAULT
    this.codeHighlightTop = CODE_HIGHLIGHT_DEFAULT_TOP
    this.codeHighlightBottom = CODE_HIGHLIGHT_DEFAULT_BOTTOM
    writeString(CODE_HIGHLIGHT_KEY, this.codeHighlight)
    writeString(CODE_HIGHLIGHT_TOP_KEY, this.codeHighlightTop)
    writeString(CODE_HIGHLIGHT_BOTTOM_KEY, this.codeHighlightBottom)
    this.applyEditor()
  }

  setLineNumbers(value: boolean): void {
    this.lineNumbers = value
    write(LINE_NUMBERS_KEY, value)
  }

  setActiveLine(value: boolean): void {
    this.activeLine = value
    write(ACTIVE_LINE_KEY, value)
    this.applyEditor()
  }

  setWordWrap(value: boolean): void {
    this.wordWrap = value
    write(WORD_WRAP_KEY, value)
  }

  resetEditor(): void {
    this.setEditorFont(EDITOR_FONT_DEFAULT)
    this.setEditorLineHeight(LINE_HEIGHT_DEFAULT)
    this.setCursorStyle(CURSOR_DEFAULT)
    this.setEditorTextColor('')
    this.setCursorColor('')
    this.setCursorBlink(true)
    this.setSelectionColor('')
    this.setEditorPalette(PALETTE_DEFAULT)
    this.setEditorBackground(BACKGROUND_DEFAULT)
    this.resetCodeHighlight()
    this.setLineNumbers(true)
    this.setActiveLine(true)
    this.setWordWrap(true)
  }

  resetText(): void {
    this.setFontSize(FONT_DEFAULT)
    this.setEditorWidth(EDITOR_WIDTH_DEFAULT)
    this.setEditorFull(false)
    this.setPreviewWidth(PREVIEW_WIDTH_DEFAULT)
    this.setPreviewFull(false)
  }

  resetPreferences(): void {
    this.resetText()
    this.resetEditor()
    this.resetLayout()
  }

  resetLayout(): void {
    this.setSidebarWidth(SIDEBAR_DEFAULT)
    this.setSidebarOpen(true)
    this.resetSplit()
    this.resetOpencodeWidth()
    this.setOpencodeOpen(true)
    this.setOutlineOpen(true)
    this.resetOutlineWidth()
    this.resetStageOrder()
  }

  setSidebarWidth(value: number): void {
    this.sidebarWidth = Math.round(
      Math.min(SIDEBAR_MAX, Math.max(SIDEBAR_MIN, value)),
    )
    write(SIDEBAR_KEY, this.sidebarWidth)
  }

  resetSidebar(): void {
    this.setSidebarWidth(SIDEBAR_DEFAULT)
  }

  setSidebarOpen(value: boolean): void {
    this.sidebarOpen = value
    write(SIDEBAR_OPEN_KEY, value)
  }

  toggleSidebar(): void {
    this.setSidebarOpen(!this.sidebarOpen)
  }

  private applyEditor(): void {
    const root = document.documentElement
    const palette =
      EDITOR_PALETTES.find((entry) => entry.id === this.editorPalette) ??
      EDITOR_PALETTES[0]
    const paper = this.editorBackground === 'paper'
    const inkOnPaper =
      paper &&
      ['studio', 'dark', 'nord', 'vscode-dark', 'obsidian-dark', 'monokai'].includes(
        palette.id,
      )
    const sepia =
      EDITOR_PALETTES.find((entry) => entry.id === 'sepia') ?? EDITOR_PALETTES[0]
    const source = inkOnPaper ? sepia : palette
    const text = this.editorTextColor || (inkOnPaper ? PAPER_INK : palette.text)
    root.style.setProperty('--cm-bg', paper ? PAPER_BG : palette.bg)
    root.style.setProperty('--cm-bg-image', paper ? PAPER_BG_IMAGE : 'none')
    root.style.setProperty('--cm-text', text)
    root.style.setProperty('--cm-muted', source.muted)
    root.style.setProperty('--cm-accent', source.accent)
    root.style.setProperty('--cm-accent-2', source.accent2)
    root.style.setProperty('--cm-warn', source.warn)
    root.style.setProperty(
      '--cm-selection',
      this.selectionColor || source.selection,
    )
    root.style.setProperty('--cm-cursor', this.cursorColor || (inkOnPaper ? text : palette.cursor))
    root.style.setProperty(
      '--cm-active-line',
      this.activeLine ? source.activeLine : 'transparent',
    )
    root.style.setProperty('--cm-code-bg', source.codeBg)
    const highlight = resolveCodeHighlight(
      this.codeHighlight,
      this.codeHighlightTop,
      this.codeHighlightBottom,
    )
    root.style.setProperty(
      '--cm-inline-code-bg',
      paper ? highlight.inline : source.codeBg,
    )
    root.style.setProperty(
      '--cm-codeblock-bg',
      paper ? highlight.block : source.codeBg,
    )
    root.style.setProperty(
      '--cm-code-gloss',
      paper ? highlight.gloss : 'none',
    )
    root.style.setProperty(
      '--cm-codeblock-border',
      paper ? highlight.border : source.border,
    )
    root.style.setProperty(
      '--cm-codeblock-shadow',
      paper ? highlight.blockShadow : 'none',
    )
    root.style.setProperty('--cm-border', source.border)
    // The editor draws its own slim scrollbar: a native dark-scheme overlay
    // thumb disappears on the light Paper surface, and WebKit can drop it in
    // the source editor. Track/thumb follow the active editor surface.
    root.style.setProperty(
      '--cm-scrollbar-track',
      paper ? 'rgba(126,99,52,0.06)' : 'transparent',
    )
    root.style.setProperty(
      '--cm-scrollbar-thumb',
      paper ? 'rgba(78,64,43,0.42)' : source.muted,
    )
    root.style.setProperty(
      '--cm-scrollbar-thumb-hover',
      paper ? 'rgba(78,64,43,0.68)' : source.accent,
    )
    if (paper) {
      root.style.setProperty('--outline-bg', '#f0ead9')
      root.style.setProperty(
        '--outline-bg-image',
        'linear-gradient(180deg, rgba(255,255,255,0.26) 0%, rgba(255,255,255,0) 42%), var(--cm-bg-image)',
      )
      root.style.setProperty('--outline-backdrop', 'blur(12px) saturate(1.08)')
      root.style.setProperty('--outline-text', PAPER_INK)
      root.style.setProperty('--outline-muted', '#7a6a55')
      root.style.setProperty('--outline-border', 'rgba(78,64,43,0.18)')
      root.style.setProperty('--outline-border-strong', 'rgba(78,64,43,0.28)')
      root.style.setProperty('--outline-hover', 'rgba(59,50,38,0.06)')
      root.style.setProperty('--outline-selected', 'rgba(138,90,43,0.17)')
      root.style.setProperty('--outline-accent', '#8a5a2b')
      root.style.setProperty(
        '--outline-head-bg',
        'linear-gradient(180deg, rgba(255,255,255,0.22), rgba(255,255,255,0.02))',
      )
      root.style.setProperty(
        '--outline-shadow',
        'inset -1px 0 0 rgba(78,64,43,0.14), inset 0 1px 0 rgba(255,255,255,0.5), 2px 0 12px rgba(70,55,30,0.08)',
      )
    } else {
      for (const name of [
        '--outline-bg',
        '--outline-bg-image',
        '--outline-backdrop',
        '--outline-text',
        '--outline-muted',
        '--outline-border',
        '--outline-border-strong',
        '--outline-hover',
        '--outline-selected',
        '--outline-accent',
        '--outline-head-bg',
        '--outline-shadow',
      ]) {
        root.style.removeProperty(name)
      }
    }
    root.style.setProperty('--cm-font', editorFontStack(this.editorFont))
    root.style.setProperty('--cm-line-height', String(this.editorLineHeight))
  }

  private applyFont(): void {
    document.documentElement.style.setProperty('--doc-font', `${this.fontSize}px`)
  }

  /**
   * The app's CSS is written in rem, so one root size scales every panel,
   * table and button. The document text is a separate px setting and is left
   * alone.
   */
  private applyUiScale(): void {
    document.documentElement.style.fontSize = `${(ROOT_FONT_PX * this.uiScale).toFixed(2)}px`
  }

  private applyWidths(): void {
    const root = document.documentElement
    root.style.setProperty(
      '--editor-width',
      this.editorFull ? '100%' : `${this.editorWidth}rem`,
    )
    root.style.setProperty(
      '--preview-width',
      this.previewFull ? '100%' : `${this.previewWidth}rem`,
    )
  }
}

export const ui = new UiStore()
