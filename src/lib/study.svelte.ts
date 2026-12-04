// Single source of truth for the open study.
//
// Svelte 5 runes: `$state` fields are deeply reactive proxies, so components
// can read `study.index` / `study.selectedId` directly and stay in sync.

import {
  openStudy,
  pickStudyRoot,
  startPreviewServer,
  type ChapterEntry,
  type StudyIndex,
} from './api'
import { docs } from './docs.svelte'
import { editorCache } from './editor/cache'
import { describeError } from './errors'
import { STAGES, STAGE_LABELS, type Stage } from './stages'

export { STAGES, STAGE_LABELS }
export type { Stage }

class StudyStore {
  index = $state<StudyIndex | null>(null)
  selectedId = $state<string | null>(null)
  stage = $state<Stage>('instruct')
  /** Which view the right pane shows; kept across chapter/stage switches. */
  rightPane = $state<'preview' | 'plots' | 'provenance'>('preview')
  busy = $state(false)
  error = $state<string | null>(null)
  /** Loopback base URL of the plot server, once started. */
  previewBaseUrl = $state<string | null>(null)

  get selected(): ChapterEntry | null {
    if (!this.index || !this.selectedId) return null
    return this.index.chapters.find((c) => c.id === this.selectedId) ?? null
  }

  get validCount(): number {
    return this.index?.chapters.filter((c) => c.status.state === 'valid').length ?? 0
  }

  get invalidCount(): number {
    return this.index?.chapters.filter((c) => c.status.state === 'invalid').length ?? 0
  }

  async chooseRoot(): Promise<void> {
    this.error = null
    try {
      const root = await pickStudyRoot()
      if (root) await this.load(root)
    } catch (cause) {
      this.error = describeError(cause)
    }
  }

  async load(root: string): Promise<void> {
    this.busy = true
    this.error = null
    try {
      const index = await openStudy(root)
      this.index = index
      docs.clear()
      editorCache.clear()
      const keep = index.chapters.some((c) => c.id === this.selectedId)
      if (!keep) {
        this.selectedId =
          index.chapters.find((c) => c.status.state === 'valid')?.id ??
          index.chapters[0]?.id ??
          null
      }
      await this.startPreview(index)
    } catch (cause) {
      this.index = null
      this.selectedId = null
      this.previewBaseUrl = null
      this.error = describeError(cause)
    } finally {
      this.busy = false
    }
  }

  /** Re-validates the currently open study and drops cached stage files. */
  async reload(): Promise<void> {
    if (this.index) await this.load(this.index.root)
  }

  select(id: string): void {
    this.selectedId = id
  }

  setStage(stage: Stage): void {
    this.stage = stage
  }

  setRightPane(pane: 'preview' | 'plots' | 'provenance'): void {
    this.rightPane = pane
  }

  private async startPreview(index: StudyIndex): Promise<void> {
    try {
      const info = await startPreviewServer(index.root)
      this.previewBaseUrl = info.baseUrl
    } catch (cause) {
      // The plots pane degrades to a message; the studio itself still works.
      this.previewBaseUrl = null
      console.warn('preview server unavailable:', describeError(cause))
    }
  }
}

export const study = new StudyStore()
