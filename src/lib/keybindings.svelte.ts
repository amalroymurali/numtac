/** Editable keyboard shortcuts for every studio command. */

import { invoke } from '@tauri-apps/api/core'

export type KeybindingGroup = 'File' | 'View' | 'Panels' | 'Consoles' | 'Editor'

export interface KeybindingAction {
  id: string
  group: KeybindingGroup
  label: string
  default: string | null
}

export const KEYBINDING_GROUPS: KeybindingGroup[] = [
  'File',
  'View',
  'Panels',
  'Consoles',
  'Editor',
]

/** Modifier order for canonical bindings and platform display. */
const MODIFIERS = ['Meta', 'Ctrl', 'Alt', 'Shift'] as const
type Modifier = (typeof MODIFIERS)[number]

const MODIFIER_KEYS = new Set([
  'MetaLeft',
  'MetaRight',
  'ControlLeft',
  'ControlRight',
  'AltLeft',
  'AltRight',
  'ShiftLeft',
  'ShiftRight',
  'OSLeft',
  'OSRight',
])

export const IS_MAC: boolean =
  typeof navigator !== 'undefined' &&
  /Mac|iPhone|iPad|iPod/i.test(
    (
      navigator as Navigator & {
        userAgentData?: { platform?: string }
      }
    ).userAgentData?.platform ||
      navigator.platform ||
      navigator.userAgent,
  )

function modifierLabel(mod: Modifier): string {
  if (IS_MAC) {
    return { Ctrl: '⌃', Alt: '⌥', Shift: '⇧', Meta: '⌘' }[mod]
  }
  return { Ctrl: 'Ctrl', Alt: 'Alt', Shift: 'Shift', Meta: 'Ctrl' }[mod]
}

const KEY_LABELS: Record<string, string> = {
  Enter: '⏎',
  NumpadEnter: '⏎',
  Escape: 'Esc',
  Backspace: '⌫',
  Delete: '⌦',
  Tab: '⇥',
  Space: 'Space',
  ArrowLeft: '←',
  ArrowRight: '→',
  ArrowUp: '↑',
  ArrowDown: '↓',
  Home: '↖',
  End: '↘',
  PageUp: '⇞',
  PageDown: '⇟',
  Backslash: '\\',
  Slash: '/',
  Comma: ',',
  Period: '.',
  Semicolon: ';',
  Quote: "'",
  BracketLeft: '[',
  BracketRight: ']',
  Backquote: '`',
  Minus: '−',
  Equal: '=',
}

const RESERVED = new Set([
  'Meta+KeyZ',
  'Meta+Shift+KeyZ',
  'Meta+KeyX',
  'Meta+KeyC',
  'Meta+KeyV',
  'Meta+KeyA',
  'Meta+KeyQ',
  'Meta+KeyW',
  'Meta+KeyH',
  'Meta+KeyM',
  'Meta+Tab',
  'Meta+Space',
  'Meta+Backquote',
])

export const KEYBINDING_ACTIONS: KeybindingAction[] = [
  // File
  { id: 'new-chapter', group: 'File', label: 'New chapter in the open study', default: 'Meta+KeyN' },
  { id: 'open-study', group: 'File', label: 'Open a study folder', default: 'Meta+KeyO' },
  { id: 'save', group: 'File', label: 'Save the current document', default: 'Meta+KeyS' },
  { id: 'rescan', group: 'File', label: 'Rescan the study', default: 'Meta+KeyR' },

  // View
  { id: 'toggle-sidebar', group: 'View', label: 'Show or hide the chapter list', default: 'Meta+Backslash' },
  { id: 'toggle-opencode', group: 'View', label: 'Show or hide the OpenCode pane', default: 'Meta+Shift+KeyO' },
  { id: 'toggle-outline', group: 'View', label: 'Show or hide the heading outline', default: null },
  { id: 'font-larger', group: 'View', label: 'Larger document text', default: 'Meta+Equal' },
  { id: 'font-smaller', group: 'View', label: 'Smaller document text', default: 'Meta+Minus' },
  { id: 'font-reset', group: 'View', label: 'Reset the document text size', default: 'Meta+Digit0' },
  { id: 'preferences', group: 'View', label: 'Preferences', default: 'Meta+Comma' },
  { id: 'shortcuts', group: 'View', label: 'Keyboard shortcuts', default: 'Meta+Slash' },

  // Panels — defaults follow the default tab-strip order
  { id: 'go-instruct', group: 'Panels', label: 'Go to Instructions', default: 'Meta+Digit1' },
  { id: 'go-scratchpad', group: 'Panels', label: 'Go to ScratchPad', default: 'Meta+Digit2' },
  { id: 'go-results', group: 'Panels', label: 'Go to Results', default: 'Meta+Digit3' },
  { id: 'go-present', group: 'Panels', label: 'Go to Present', default: 'Meta+Digit4' },
  { id: 'go-draft', group: 'Panels', label: 'Go to Draft', default: 'Meta+Digit5' },
  { id: 'go-publish', group: 'Panels', label: 'Go to Publish', default: 'Meta+Digit6' },
  { id: 'go-dashboard', group: 'Panels', label: 'Go to Dashboard', default: 'Meta+Digit7' },
  { id: 'go-billboard', group: 'Panels', label: 'Go to BillBoard', default: 'Meta+Digit8' },
  { id: 'go-decisions', group: 'Panels', label: 'Go to Decisions', default: 'Meta+Digit9' },

  // Consoles
  { id: 'open-decisions-console', group: 'Consoles', label: 'Open Decisions console', default: 'Meta+Shift+KeyD' },
  { id: 'open-present-console', group: 'Consoles', label: 'Open Present build console', default: 'Meta+Shift+KeyP' },

  // Editor
  { id: 'align-tables', group: 'Editor', label: 'Align Markdown tables', default: 'Alt+Shift+KeyF' },
  { id: 'bold', group: 'Editor', label: 'Bold', default: 'Meta+KeyB' },
  { id: 'italic', group: 'Editor', label: 'Italic', default: 'Meta+KeyI' },
  { id: 'insert-link', group: 'Editor', label: 'Insert link', default: 'Meta+KeyK' },
  { id: 'insert-math', group: 'Editor', label: 'Insert math', default: 'Meta+Shift+KeyM' },
]

export const EDITOR_ACTIONS = new Set([
  'align-tables',
  'bold',
  'italic',
  'insert-link',
  'insert-math',
])

const ACTION_BY_ID = new Map(KEYBINDING_ACTIONS.map((action) => [action.id, action]))

/** Tauri menu item id -> keybinding action id. */
const MENU_ACTIONS: Record<string, string> = {
  settings: 'preferences',
  'new-chapter': 'new-chapter',
  open: 'open-study',
  save: 'save',
  rescan: 'rescan',
  'hide-sidebar': 'toggle-sidebar',
  'font-larger': 'font-larger',
  'font-smaller': 'font-smaller',
  'font-reset': 'font-reset',
  shortcuts: 'shortcuts',
}

const STORAGE_KEY = 'numtac.keybindings'

function codeFromKey(key: string): string {
  if (/^[a-z]$/i.test(key)) return `Key${key.toUpperCase()}`
  if (/^[0-9]$/.test(key)) return `Digit${key}`
  const map: Record<string, string> = {
    '\\': 'Backslash',
    '/': 'Slash',
    ',': 'Comma',
    '.': 'Period',
    ';': 'Semicolon',
    "'": 'Quote',
    '[': 'BracketLeft',
    ']': 'BracketRight',
    '`': 'Backquote',
    '-': 'Minus',
    '−': 'Minus',
    '=': 'Equal',
    Enter: 'Enter',
    Tab: 'Tab',
    ' ': 'Space',
    ArrowLeft: 'ArrowLeft',
    ArrowRight: 'ArrowRight',
    ArrowUp: 'ArrowUp',
    ArrowDown: 'ArrowDown',
    Backspace: 'Backspace',
    Delete: 'Delete',
    Home: 'Home',
    End: 'End',
    PageUp: 'PageUp',
    PageDown: 'PageDown',
  }
  if (map[key]) return map[key]
  if (/^F([1-9]|1[0-2])$/.test(key)) return key
  return ''
}

function eventCode(event: KeyboardEvent): string {
  if (event.code && event.code !== 'Unidentified') return event.code
  return codeFromKey(event.key)
}

function keyboardModifiers(event: KeyboardEvent): Modifier[] {
  const mods: Modifier[] = []
  if (IS_MAC) {
    if (event.metaKey) mods.push('Meta')
    if (event.ctrlKey) mods.push('Ctrl')
  } else if (event.ctrlKey) {
    // On Linux/Windows the platform-primary modifier is Ctrl. Keep the
    // canonical binding vocabulary ("Meta") so defaults stay portable.
    mods.push('Meta')
  }
  if (event.altKey) mods.push('Alt')
  if (event.shiftKey) mods.push('Shift')
  return mods
}

export type CaptureResult =
  | { ok: true; binding: string }
  | { ok: false; pending?: boolean; reason: string }

/** Converts a keydown event into the canonical stored binding string. */
export function bindingFromEvent(event: KeyboardEvent): CaptureResult {
  if (MODIFIER_KEYS.has(event.code)) return { ok: false, pending: true, reason: '' }
  const code = eventCode(event)
  if (!code) return { ok: false, reason: 'That key cannot be used as a shortcut.' }
  if (code === 'Escape') return { ok: false, reason: 'Esc closes dialogs; choose another key.' }
  const mods = keyboardModifiers(event)
  const hasCommandModifier = mods.some((mod) => mod !== 'Shift')
  const isFunctionKey = /^F([1-9]|1[0-2])$/.test(code)
  if (!hasCommandModifier && !isFunctionKey) {
    return {
      ok: false,
      reason: IS_MAC
        ? 'Use ⌘, ⌃, ⌥ or a function key.'
        : 'Use Ctrl, Alt or a function key.',
    }
  }
  const binding = [...mods, code].join('+')
  if (RESERVED.has(binding)) {
    return { ok: false, reason: 'That shortcut is reserved by the system or text editing.' }
  }
  return { ok: true, binding }
}

export function parseBinding(value: string): { modifiers: Modifier[]; code: string } | null {
  const parts = value.split('+').filter(Boolean)
  if (parts.length < 2) {
    // Allow a bare function key binding such as F2.
    if (parts.length === 1 && /^F([1-9]|1[0-2])$/.test(parts[0])) {
      return { modifiers: [], code: parts[0] }
    }
    return null
  }
  const code = parts[parts.length - 1]
  const mods: Modifier[] = []
  for (const part of parts.slice(0, -1)) {
    if (!MODIFIERS.includes(part as Modifier)) return null
    mods.push(part as Modifier)
  }
  const ordered = MODIFIERS.filter((mod) => mods.includes(mod))
  return { modifiers: ordered, code }
}

export function formatKeybinding(binding: string): string[] {
  const parsed = parseBinding(binding)
  if (!parsed) return [binding]
  const keys = parsed.modifiers.map((mod) => modifierLabel(mod))
  keys.push(keyLabel(parsed.code))
  return keys
}

export function formatKeybindingText(binding: string | null): string {
  if (!binding) return ''
  return formatKeybinding(binding).join(IS_MAC ? '' : '+')
}

export function keyLabel(code: string): string {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3)
  if (/^Digit[0-9]$/.test(code)) return code.slice(5)
  if (/^Numpad/.test(code)) return code.slice(6)
  return KEY_LABELS[code] ?? code
}

/** Canonical matching value for a DOM keyboard event, or null. */
export function bindingFromKeyboardEvent(event: KeyboardEvent): string | null {
  if (MODIFIER_KEYS.has(event.code)) return null
  const code = eventCode(event)
  if (!code) return null
  return [...keyboardModifiers(event), code].join('+')
}

function acceleratorFor(binding: string | null): string | null {
  if (!binding) return null
  const parsed = parseBinding(binding)
  if (!parsed) return null
  const mods: string[] = []
  for (const mod of parsed.modifiers) {
    if (mod === 'Meta') mods.push('CmdOrCtrl')
    else if (mod === 'Ctrl') mods.push('Ctrl')
    else if (mod === 'Alt') mods.push('Alt')
    else mods.push('Shift')
  }
  const menuKeys: Record<string, string> = {
    Slash: '/',
    Backslash: '\\',
    Comma: ',',
    Period: '.',
    Semicolon: ';',
    Quote: "'",
    BracketLeft: '[',
    BracketRight: ']',
    Backquote: '`',
    Minus: '-',
    Equal: '=',
    Enter: 'Enter',
    Space: 'Space',
    Tab: 'Tab',
    ArrowLeft: 'Left',
    ArrowRight: 'Right',
    ArrowUp: 'Up',
    ArrowDown: 'Down',
  }
  let key: string
  if (/^Key[A-Z]$/.test(parsed.code)) key = parsed.code.slice(3)
  else if (/^Digit[0-9]$/.test(parsed.code)) key = parsed.code.slice(5)
  else if (menuKeys[parsed.code]) key = menuKeys[parsed.code]
  else if (/^F([1-9]|1[0-2])$/.test(parsed.code)) key = parsed.code
  else return null
  return [...mods, key].join('+')
}

function sanitizeOverrides(value: unknown): Record<string, string | null> {
  const result: Record<string, string | null> = {}
  if (!value || typeof value !== 'object' || Array.isArray(value)) return result
  for (const [id, raw] of Object.entries(value as Record<string, unknown>)) {
    if (!ACTION_BY_ID.has(id)) continue
    if (raw === null) {
      result[id] = null
      continue
    }
    if (typeof raw !== 'string') continue
    const parsed = parseBinding(raw)
    if (!parsed) continue
    result[id] = [...parsed.modifiers, parsed.code].join('+')
  }
  return result
}

function readOverrides(): Record<string, string | null> {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (!raw) return {}
    return sanitizeOverrides(JSON.parse(raw))
  } catch {
    return {}
  }
}

class KeybindingStore {
  overrides = $state<Record<string, string | null>>({})

  constructor() {
    this.overrides = readOverrides()
  }

  binding(id: string): string | null {
    if (Object.prototype.hasOwnProperty.call(this.overrides, id)) {
      return this.overrides[id] ?? null
    }
    return ACTION_BY_ID.get(id)?.default ?? null
  }

  defaultBinding(id: string): string | null {
    return ACTION_BY_ID.get(id)?.default ?? null
  }

  isDefault(id: string): boolean {
    return this.binding(id) === this.defaultBinding(id)
  }

  label(id: string): string {
    return ACTION_BY_ID.get(id)?.label ?? id
  }

  conflictFor(id: string, binding: string): string | null {
    for (const action of KEYBINDING_ACTIONS) {
      if (action.id === id) continue
      if (this.binding(action.id) === binding) return action.id
    }
    return null
  }

  matchEvent(event: KeyboardEvent): string | null {
    if (event.isComposing) return null
    const binding = bindingFromKeyboardEvent(event)
    if (!binding) return null
    for (const action of KEYBINDING_ACTIONS) {
      if (this.binding(action.id) === binding) return action.id
    }
    return null
  }

  assign(id: string, binding: string): void {
    if (!ACTION_BY_ID.has(id)) return
    this.overrides = { ...this.overrides, [id]: binding }
    this.persist()
  }

  unbind(id: string): void {
    if (!ACTION_BY_ID.has(id)) return
    this.overrides = { ...this.overrides, [id]: null }
    this.persist()
  }

  /** Gives `id` the chord and unbinds the action that held it. */
  replace(id: string, otherId: string, binding: string): void {
    if (!ACTION_BY_ID.has(id)) return
    const next = { ...this.overrides, [id]: binding }
    if (ACTION_BY_ID.has(otherId)) next[otherId] = null
    this.overrides = next
    this.persist()
  }

  reset(id: string): void {
    if (!ACTION_BY_ID.has(id)) return
    const next = { ...this.overrides }
    delete next[id]
    this.overrides = next
    this.persist()
  }

  resetAll(): void {
    this.overrides = {}
    this.persist()
  }

  /** Pushes menu-driven bindings to the native menu. */
  syncMenu(): void {
    const accelerators: Record<string, string | null> = {}
    for (const [menuId, actionId] of Object.entries(MENU_ACTIONS)) {
      accelerators[menuId] = acceleratorFor(this.binding(actionId))
    }
    this.sendMenu(accelerators)
  }

  /** While capturing a chord, native menu key-equivalents must not swallow it. */
  setCaptureMode(active: boolean): void {
    if (!active) {
      this.syncMenu()
      return
    }
    const accelerators: Record<string, string | null> = {}
    for (const menuId of Object.keys(MENU_ACTIONS)) accelerators[menuId] = null
    this.sendMenu(accelerators)
  }

  private sendMenu(accelerators: Record<string, string | null>): void {
    void invoke('set_menu_shortcuts', { accelerators }).catch(() => {
      // The demo harness and a plain browser have no Tauri menu.
    })
  }

  private persist(): void {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(this.overrides))
    } catch {
      // A webview with storage disabled simply forgets the override.
    }
    this.syncMenu()
  }
}

export const keybindings = new KeybindingStore()

/** Platform-aware display text for an action's current binding. */
export function shortcutText(id: string): string {
  return formatKeybindingText(keybindings.binding(id))
}
