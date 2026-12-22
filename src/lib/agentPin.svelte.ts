/** Per-stage OpenCode agent pins and the active pin's viewport measurement. */

export type AgentPinScrollState = 'visible' | 'above' | 'below'

export interface AgentPinView {
  /** `${chapter.path}:${stage}` of the editor that produced this view. */
  key: string
  /** File shown in the pin tooltip, e.g. `results.qmd`. */
  file: string
  offset: number
  /** 1-based line number of the pinned offset. */
  line: number
  state: AgentPinScrollState
  /** Pinned line's viewport top and bottom in client coordinates. */
  top: number
  bottom: number
  /** Marker top in pixels inside the editor viewport/scrollbar track. */
  scrollbarTop: number
}

class AgentPinStore {
  /** Character offset of the pin, keyed by chapter path + stage. */
  anchors = $state<Record<string, number>>({})
  /** Measurement of the currently mounted pinned editor. */
  view = $state<AgentPinView | null>(null)

  offset(key: string): number | undefined {
    return this.anchors[key]
  }

  /** Creates the end-of-document pin on first use and clamps removed text. */
  ensure(key: string, docLength: number): number {
    const length = Math.max(0, docLength)
    const existing = this.anchors[key]
    if (existing === undefined) {
      this.anchors[key] = length
      return length
    }
    if (existing > length) {
      this.anchors[key] = length
      return length
    }
    return existing
  }

  set(key: string, offset: number, docLength: number): void {
    this.anchors[key] = Math.max(0, Math.min(offset, Math.max(0, docLength)))
  }

  /** Keeps the pin on the same logical position through an edit. */
  map(
    key: string,
    mapPosition: (position: number, assoc?: number) => number,
    docLength: number,
  ): void {
    const existing = this.anchors[key]
    if (existing === undefined) return
    this.anchors[key] = Math.max(
      0,
      Math.min(mapPosition(existing, 1), Math.max(0, docLength)),
    )
  }

  setView(view: AgentPinView | null): void {
    this.view = view
  }

  clearView(key: string): void {
    if (this.view?.key === key) this.view = null
  }
}

export const agentPin = new AgentPinStore()
