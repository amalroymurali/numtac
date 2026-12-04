/** Small, persisted UI preferences: document text size and panel widths. */

const FONT_KEY = 'numtac.fontSize'
const SPLIT_KEY = 'numtac.splitRatio'
const SIDEBAR_KEY = 'numtac.sidebarWidth'

export const FONT_MIN = 10
export const FONT_MAX = 22
export const FONT_DEFAULT = 14
export const SIDEBAR_DEFAULT = 240
export const SIDEBAR_MIN = 180
export const SIDEBAR_MAX = 420
export const SPLIT_DEFAULT = 0.5
export const SPLIT_MIN = 0.2
export const SPLIT_MAX = 0.85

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

function write(key: string, value: number): void {
  try {
    localStorage.setItem(key, String(value))
  } catch {
    // A webview with storage disabled simply forgets the preference.
  }
}

class UiStore {
  /** Document text size in px, applied to the editors and the previews. */
  fontSize = $state(FONT_DEFAULT)
  /** Editor share of the split, 0.2 … 0.85. */
  splitRatio = $state(SPLIT_DEFAULT)
  /** Chapter list width in px. */
  sidebarWidth = $state(SIDEBAR_DEFAULT)

  constructor() {
    this.fontSize = read(FONT_KEY, FONT_DEFAULT, FONT_MIN, FONT_MAX)
    this.splitRatio = read(SPLIT_KEY, SPLIT_DEFAULT, SPLIT_MIN, SPLIT_MAX)
    this.sidebarWidth = read(SIDEBAR_KEY, SIDEBAR_DEFAULT, SIDEBAR_MIN, SIDEBAR_MAX)
    this.applyFont()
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

  setSidebarWidth(value: number): void {
    this.sidebarWidth = Math.round(
      Math.min(SIDEBAR_MAX, Math.max(SIDEBAR_MIN, value)),
    )
    write(SIDEBAR_KEY, this.sidebarWidth)
  }

  resetSidebar(): void {
    this.setSidebarWidth(SIDEBAR_DEFAULT)
  }

  private applyFont(): void {
    document.documentElement.style.setProperty('--doc-font', `${this.fontSize}px`)
  }
}

export const ui = new UiStore()
