/** Small, persisted UI preferences: document text size and panel widths. */

const FONT_KEY = 'numtac.fontSize'
const SPLIT_KEY = 'numtac.splitRatio'
const SCRATCH_KEY = 'numtac.scratchRatio'
const OUTLINE_OPEN_KEY = 'numtac.outlineOpen'
const OUTLINE_WIDTH_KEY = 'numtac.outlineWidth'
const SIDEBAR_KEY = 'numtac.sidebarWidth'
const SIDEBAR_OPEN_KEY = 'numtac.sidebarOpen'
const EDITOR_WIDTH_KEY = 'numtac.editorWidth'
const EDITOR_FULL_KEY = 'numtac.editorFull'
const PREVIEW_WIDTH_KEY = 'numtac.previewWidth'
const PREVIEW_FULL_KEY = 'numtac.previewFull'

export const FONT_MIN = 10
export const FONT_MAX = 22
export const FONT_DEFAULT = 14
export const SIDEBAR_DEFAULT = 240
export const SIDEBAR_MIN = 180
export const SIDEBAR_MAX = 420
export const SPLIT_DEFAULT = 0.5
export const SPLIT_MIN = 0.2
export const SPLIT_MAX = 0.85
export const SCRATCH_DEFAULT = 0.5
export const SCRATCH_MIN = 0.25
export const SCRATCH_MAX = 0.8
export const OUTLINE_WIDTH_DEFAULT = 220
export const OUTLINE_WIDTH_MIN = 140
export const OUTLINE_WIDTH_MAX = 360
export const EDITOR_WIDTH_DEFAULT = 44
export const PREVIEW_WIDTH_DEFAULT = 46
export const WIDTH_MIN = 30
export const WIDTH_MAX = 80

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

function clampWidth(value: number): number {
  return Math.round(Math.min(WIDTH_MAX, Math.max(WIDTH_MIN, value)))
}

class UiStore {
  /** Document text size in px, applied to the editors and the previews. */
  fontSize = $state(FONT_DEFAULT)
  /** Editor share of the split, 0.2 … 0.85. */
  splitRatio = $state(SPLIT_DEFAULT)
  /** Editor share of the ScratchPad split, 0.25 … 0.8. */
  scratchRatio = $state(SCRATCH_DEFAULT)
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

  constructor() {
    this.fontSize = read(FONT_KEY, FONT_DEFAULT, FONT_MIN, FONT_MAX)
    this.splitRatio = read(SPLIT_KEY, SPLIT_DEFAULT, SPLIT_MIN, SPLIT_MAX)
    this.scratchRatio = read(SCRATCH_KEY, SCRATCH_DEFAULT, SCRATCH_MIN, SCRATCH_MAX)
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
    this.applyFont()
    this.applyWidths()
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

  setScratchRatio(value: number): void {
    this.scratchRatio = Math.min(SCRATCH_MAX, Math.max(SCRATCH_MIN, value))
    write(SCRATCH_KEY, this.scratchRatio)
  }

  resetScratch(): void {
    this.setScratchRatio(SCRATCH_DEFAULT)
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

  resetText(): void {
    this.setFontSize(FONT_DEFAULT)
    this.setEditorWidth(EDITOR_WIDTH_DEFAULT)
    this.setEditorFull(false)
    this.setPreviewWidth(PREVIEW_WIDTH_DEFAULT)
    this.setPreviewFull(false)
  }

  resetLayout(): void {
    this.setSidebarWidth(SIDEBAR_DEFAULT)
    this.setSidebarOpen(true)
    this.resetSplit()
    this.resetScratch()
    this.setOutlineOpen(true)
    this.resetOutlineWidth()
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

  private applyFont(): void {
    document.documentElement.style.setProperty('--doc-font', `${this.fontSize}px`)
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
