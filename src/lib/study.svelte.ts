// Single source of truth for the open study.
//
// Svelte 5 runes: `$state` fields are deeply reactive proxies, so components
// can read `study.index` / `study.selectedId` directly and stay in sync.

import {
  isStudyError,
  openStudy,
  pickStudyRoot,
  type ChapterEntry,
  type StudyIndex,
} from './api'

/** The six fixed stages of a chapter, in canonical order. */
export const STAGES = [
  'instruct',
  'workbench',
  'results',
  'draft',
  'publish',
  'present',
] as const

export type Stage = (typeof STAGES)[number]

export const STAGE_LABELS: Record<Stage, string> = {
  instruct: 'Instruct',
  workbench: 'Workbench',
  results: 'Results',
  draft: 'Draft',
  publish: 'Publish',
  present: 'Present',
}

class StudyStore {
  index = $state<StudyIndex | null>(null)
  selectedId = $state<string | null>(null)
  stage = $state<Stage>('instruct')
  busy = $state(false)
  error = $state<string | null>(null)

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
      this.error = describe(cause)
    }
  }

  async load(root: string): Promise<void> {
    this.busy = true
    this.error = null
    try {
      const index = await openStudy(root)
      this.index = index
      const keep = index.chapters.some((c) => c.id === this.selectedId)
      if (!keep) {
        this.selectedId =
          index.chapters.find((c) => c.status.state === 'valid')?.id ??
          index.chapters[0]?.id ??
          null
      }
    } catch (cause) {
      this.index = null
      this.selectedId = null
      this.error = describe(cause)
    } finally {
      this.busy = false
    }
  }

  /** Re-validates the currently open study (no filesystem watching yet). */
  async reload(): Promise<void> {
    if (this.index) await this.load(this.index.root)
  }

  select(id: string): void {
    this.selectedId = id
  }

  setStage(stage: Stage): void {
    this.stage = stage
  }
}

export const study = new StudyStore()

function describe(cause: unknown): string {
  if (isStudyError(cause)) return `${cause.message} (${cause.code})`
  if (cause instanceof Error) return cause.message
  return String(cause)
}
