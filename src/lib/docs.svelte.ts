// Per-chapter, per-stage document cache.
//
// Phase 1 is read-only, so "no data loss" means: switching chapter or stage
// never re-fetches unnecessarily and never discards a loaded document. The
// editor keeps its own scroll position per document key.

import { readStageFile, type ChapterEntry, type StageFile } from './api'
import { describeError } from './errors'
import type { Stage } from './stages'

export type DocStatus = 'loading' | 'ready' | 'error'

export interface DocEntry {
  key: string
  chapterId: string
  stage: Stage
  status: DocStatus
  file: StageFile | null
  error: string | null
}

class DocsStore {
  entries = $state<Record<string, DocEntry>>({})

  static key(chapterId: string, stage: Stage): string {
    return `${chapterId}::${stage}`
  }

  peek(chapterId: string, stage: Stage): DocEntry | undefined {
    return this.entries[DocsStore.key(chapterId, stage)]
  }

  /**
   * Loads a stage file once and caches it. Concurrent calls for the same key
   * are harmless: both write the same result.
   */
  async load(chapter: ChapterEntry, stage: Stage, options: { force?: boolean } = {}): Promise<void> {
    const key = DocsStore.key(chapter.id, stage)
    const existing = this.entries[key]

    if (existing?.status === 'ready' && !options.force) return

    this.entries[key] = {
      key,
      chapterId: chapter.id,
      stage,
      status: 'loading',
      file: options.force ? null : (existing?.file ?? null),
      error: null,
    }

    try {
      const file = await readStageFile(chapter.path, stage)
      this.entries[key] = {
        key,
        chapterId: chapter.id,
        stage,
        status: 'ready',
        file,
        error: null,
      }
    } catch (cause) {
      this.entries[key] = {
        key,
        chapterId: chapter.id,
        stage,
        status: 'error',
        file: null,
        error: describeError(cause),
      }
    }
  }

  clear(): void {
    this.entries = {}
  }
}

export const docs = new DocsStore()
