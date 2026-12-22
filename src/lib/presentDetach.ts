// Shared plumbing for the detached Present preview window.
//
// The main window stays the single owner of the deck and sends a small state
// snapshot to the preview window. The preview window draws the slide tree and
// the Present preview toolbar, and asks the main window to perform actions.
// In the real Tauri app the messages travel over Tauri events (and a same-origin
// BroadcastChannel as a fallback); in the browser demo harness they use the
// BroadcastChannel.

import type { PresentDeck, PresentRunView } from './api'

export const PRESENT_PREVIEW_CHANNEL = 'numtac-present-preview'
export const PRESENT_PREVIEW_LABEL = 'present-preview'
export const PRESENT_PREVIEW_PATH = '/index.html?present-preview=1'

const PRESENT_STATE_EVENT = 'numtac-present-preview-state'
const PRESENT_REQUEST_EVENT = 'numtac-present-preview-request'

export interface DetachedPresentState {
  chapterId: string
  chapterPath: string
  chapterTitle: string
  selected: number | 'full'
  deck: PresentDeck | null
  fullUrl: string | null
  fullStale: boolean
  fullExists: boolean
  slidePreviewUrl: string | null
  loading: boolean
  building: boolean
  fullBuilding: boolean
  renderingSlide: boolean
  exportingPdf: string | null
  dirty: boolean
  error: string | null
  fullError: string | null
  notice: string | null
  slideRenderError: string | null
  pdfError: string | null
  run: PresentRunView | null
  canRenderFull: boolean
  enabledCount: number
  consoleRequested: boolean
}

export type PresentPreviewRequest =
  | { type: 'ready' }
  | { type: 'closed' }
  | { type: 'select'; selected: number | 'full' }
  | { type: 'toggleRender'; file: string }
  | { type: 'openSource'; file: string }
  | { type: 'build' }
  | { type: 'rebuild' }
  | { type: 'renderSlide' }
  | { type: 'renderFull' }
  | { type: 'exportPdf'; which: 'full' | number }
  | { type: 'cancelRun' }
  | { type: 'chat'; message: string }
  | { type: 'console'; open: boolean }
  | { type: 'consoleAck' }

const SIMPLE_REQUESTS = [
  'ready',
  'closed',
  'build',
  'rebuild',
  'renderSlide',
  'renderFull',
  'cancelRun',
  'consoleAck',
] as const

function parseRequest(data: Record<string, unknown> | null | undefined): PresentPreviewRequest | null {
  if (!data || typeof data.type !== 'string') return null
  const type = data.type
  if ((SIMPLE_REQUESTS as readonly string[]).includes(type)) {
    return { type } as PresentPreviewRequest
  }
  if (type === 'select') {
    const selected = data.selected
    if (selected === 'full' || typeof selected === 'number') {
      return { type: 'select', selected }
    }
    return null
  }
  if (type === 'toggleRender' || type === 'openSource') {
    if (typeof data.file === 'string') {
      return { type, file: data.file }
    }
    return null
  }
  if (type === 'exportPdf') {
    const which = data.which
    if (which === 'full' || typeof which === 'number') {
      return { type: 'exportPdf', which }
    }
    return null
  }
  if (type === 'chat') {
    if (typeof data.message === 'string') {
      return { type: 'chat', message: data.message }
    }
    return null
  }
  if (type === 'console') {
    if (typeof data.open === 'boolean') {
      return { type: 'console', open: data.open }
    }
    return null
  }
  return null
}

function isDemoHarness(): boolean {
  return Boolean((window as unknown as { __NUMTAC_DEMO__?: unknown }).__NUMTAC_DEMO__)
}

/** True only inside the real Tauri webview, not in the demo IPC harness. */
export function isRealTauri(): boolean {
  return !isDemoHarness() && '__TAURI_INTERNALS__' in window
}

let broadcastChannel: BroadcastChannel | null = null

function channel(): BroadcastChannel | null {
  if (typeof BroadcastChannel === 'undefined') return null
  if (!broadcastChannel) broadcastChannel = new BroadcastChannel(PRESENT_PREVIEW_CHANNEL)
  return broadcastChannel
}

function subscribeBroadcastState(
  handler: (state: DetachedPresentState) => void,
): () => void {
  if (typeof BroadcastChannel === 'undefined') return () => {}
  const ch = new BroadcastChannel(PRESENT_PREVIEW_CHANNEL)
  ch.onmessage = (event: MessageEvent<{ type?: string; state?: DetachedPresentState }>) => {
    if (event.data?.type === 'state' && event.data.state) handler(event.data.state)
  }
  return () => ch.close()
}

function subscribeBroadcastRequests(
  handler: (request: PresentPreviewRequest) => void,
): () => void {
  if (typeof BroadcastChannel === 'undefined') return () => {}
  const ch = new BroadcastChannel(PRESENT_PREVIEW_CHANNEL)
  ch.onmessage = (event: MessageEvent<Record<string, unknown>>) => {
    const request = parseRequest(event.data)
    if (request) handler(request)
  }
  return () => ch.close()
}

export async function subscribePresentState(
  handler: (state: DetachedPresentState) => void,
): Promise<() => void> {
  const cleanups: Array<() => void> = []
  if (isRealTauri()) {
    try {
      const { listen } = await import('@tauri-apps/api/event')
      cleanups.push(
        await listen<DetachedPresentState>(PRESENT_STATE_EVENT, (event) => {
          handler(event.payload)
        }),
      )
    } catch {
      // Fall through to BroadcastChannel if the event bridge is unavailable.
    }
  }
  cleanups.push(subscribeBroadcastState(handler))
  return () => {
    for (const cleanup of cleanups) cleanup()
  }
}

export function publishPresentState(state: DetachedPresentState): Promise<void> {
  const sendBroadcast = () => channel()?.postMessage({ type: 'state', state })
  if (isRealTauri()) {
    return import('@tauri-apps/api/event')
      .then(({ emit }) => emit(PRESENT_STATE_EVENT, state))
      .catch(() => {
        // The BroadcastChannel path below still carries the message.
      })
      .then(sendBroadcast)
  }
  sendBroadcast()
  return Promise.resolve()
}

export async function subscribePresentRequests(
  handler: (request: PresentPreviewRequest) => void,
): Promise<() => void> {
  const cleanups: Array<() => void> = []
  if (isRealTauri()) {
    try {
      const { listen } = await import('@tauri-apps/api/event')
      cleanups.push(
        await listen<PresentPreviewRequest>(PRESENT_REQUEST_EVENT, (event) => {
          handler(event.payload)
        }),
      )
    } catch {
      // Fall through to BroadcastChannel if the event bridge is unavailable.
    }
  }
  cleanups.push(subscribeBroadcastRequests(handler))
  return () => {
    for (const cleanup of cleanups) cleanup()
  }
}

export function publishPresentRequest(request: PresentPreviewRequest): Promise<void> {
  const sendBroadcast = () => channel()?.postMessage(request)
  if (isRealTauri()) {
    return import('@tauri-apps/api/event')
      .then(({ emit }) => emit(PRESENT_REQUEST_EVENT, request))
      .catch(() => {
        // The BroadcastChannel path below still carries the message.
      })
      .then(sendBroadcast)
  }
  sendBroadcast()
  return Promise.resolve()
}

// Browser popup reference, kept in the main window's module scope.
let browserPopup: Window | null = null

/** Opens the detached preview window, or focuses the existing one. */
export async function openDetachedPresentPreview(
  onError?: (message: string) => void,
): Promise<boolean> {
  if (isRealTauri()) {
    try {
      const { WebviewWindow } = await import('@tauri-apps/api/webviewWindow')
      const existing = await WebviewWindow.getByLabel(PRESENT_PREVIEW_LABEL)
      if (existing) {
        await existing.show().catch(() => {})
        await existing.unminimize().catch(() => {})
        await existing.setFocus().catch(() => {})
        return true
      }
      const preview = new WebviewWindow(PRESENT_PREVIEW_LABEL, {
        url: PRESENT_PREVIEW_PATH,
        title: 'NumTacStudio — Present preview',
        width: 1280,
        height: 800,
        minWidth: 480,
        minHeight: 300,
        resizable: true,
        focus: true,
      })
      const created = await new Promise<{ ok: boolean; detail?: string }>((resolve) => {
        let settled = false
        const finish = (value: { ok: boolean; detail?: string }) => {
          if (settled) return
          settled = true
          clearTimeout(timer)
          resolve(value)
        }
        const timer = setTimeout(
          () => finish({ ok: false, detail: 'window creation timed out' }),
          5000,
        )
        void preview.once('tauri://created', () => finish({ ok: true }))
        void preview.once('tauri://error', (event) => {
          const detail = event.payload
            ? String(event.payload)
            : 'window creation failed'
          finish({ ok: false, detail })
        })
      })
      if (!created.ok) {
        onError?.(`Could not open the detached preview: ${created.detail ?? 'unknown error'}`)
        return false
      }
      return true
    } catch (cause) {
      onError?.(
        `Could not open the detached preview: ${
          cause instanceof Error ? cause.message : String(cause)
        }`,
      )
      return false
    }
  }

  // Plain browser / demo harness fallback so the separate window is testable.
  const popup = window.open(
    PRESENT_PREVIEW_PATH,
    PRESENT_PREVIEW_LABEL,
    'popup=yes,width=1280,height=800,resizable=yes',
  )
  if (!popup) {
    onError?.('Allow pop-ups to open the detached preview window.')
    return false
  }
  browserPopup = popup
  popup.focus()
  return true
}

/** Focuses the detached preview window, if it is still open. */
export async function focusDetachedPresentPreview(): Promise<boolean> {
  if (isRealTauri()) {
    try {
      const { WebviewWindow } = await import('@tauri-apps/api/webviewWindow')
      const existing = await WebviewWindow.getByLabel(PRESENT_PREVIEW_LABEL)
      if (!existing) return false
      await existing.show().catch(() => {})
      await existing.unminimize().catch(() => {})
      await existing.setFocus().catch(() => {})
      return true
    } catch {
      return false
    }
  }
  if (!browserPopup || browserPopup.closed) return false
  browserPopup.focus()
  return true
}

/** Closes the detached preview window, if it is open. */
export async function closeDetachedPresentPreview(): Promise<void> {
  if (isRealTauri()) {
    try {
      const { WebviewWindow } = await import('@tauri-apps/api/webviewWindow')
      const existing = await WebviewWindow.getByLabel(PRESENT_PREVIEW_LABEL)
      if (existing) await existing.close()
    } catch {
      // The window may already be gone.
    }
    return
  }
  const popup = browserPopup
  browserPopup = null
  if (popup && !popup.closed) popup.close()
}

/**
 * Watches for the user closing the detached window from its own title bar.
 * Returns a cleanup function synchronously.
 */
export function watchDetachedPresentPreview(onClosed: () => void): () => void {
  let stopped = false
  let timer: ReturnType<typeof setInterval> | null = null

  const stop = () => {
    stopped = true
    if (timer !== null) {
      clearInterval(timer)
      timer = null
    }
  }

  if (isRealTauri()) {
    let checking = false
    // openDetachedPresentPreview already confirmed the window was created.
    let seenOpen = true
    const check = async () => {
      if (stopped || checking) return
      checking = true
      try {
        const { WebviewWindow } = await import('@tauri-apps/api/webviewWindow')
        const existing = await WebviewWindow.getByLabel(PRESENT_PREVIEW_LABEL)
        if (existing) {
          seenOpen = true
        } else if (seenOpen && !stopped) {
          stop()
          onClosed()
        }
      } catch {
        // Ignore transient IPC failures; the next poll can recover.
      } finally {
        checking = false
      }
    }
    timer = setInterval(() => void check(), 700)
    return stop
  }

  if (!browserPopup) {
    onClosed()
    return stop
  }
  timer = setInterval(() => {
    if (stopped) return
    if (!browserPopup || browserPopup.closed) {
      browserPopup = null
      stop()
      onClosed()
    }
  }, 350)
  return stop
}
