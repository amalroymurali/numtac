// Per-chapter, per-stage document cache.
//
// The buffer is the single mutable representation of a document: the editor
// writes into it, the preview derives from it, and only `save()` sends it to
// the Rust backend. `file` always mirrors what is on disk, so `dirty` is simply
// "the buffer differs from the file".

import { readStageFile, saveStageFile, type StageFile } from './api'
import { describeError } from './errors'
import type { Stage } from './stages'

export type DocStatus = 'loading' | 'ready' | 'error'

/** Minimal chapter reference: `ChapterEntry` satisfies it. */
export interface ChapterRef {
  id: string
  path: string
}

export interface DocEntry {
  key: string
  chapterId: string
  chapterPath: string
  stage: Stage
  status: DocStatus
  /** Last known on-disk state, including its fingerprint. */
  file: StageFile | null
  /** Current editor content — the source of truth for the preview. */
  buffer: string
  dirty: boolean
  saving: boolean
  /** Bumped whenever the buffer is replaced from disk; the editor watches it. */
  revision: number
  error: string | null
  notice: string | null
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
   * Loads a stage file once and caches it. Never clobbers unsaved edits: a
   * dirty buffer is only replaced by an explicit `reload`.
   */
  async load(
    chapter: ChapterRef,
    stage: Stage,
    options: { force?: boolean } = {},
  ): Promise<void> {
    const key = DocsStore.key(chapter.id, stage)
    const existing = this.entries[key]

    if (!options.force) {
      if (existing?.status === 'ready') return
      if (existing?.dirty) return
    }

    this.entries[key] = {
      key,
      chapterId: chapter.id,
      chapterPath: chapter.path,
      stage,
      status: 'loading',
      file: options.force ? null : (existing?.file ?? null),
      buffer: options.force ? '' : (existing?.buffer ?? ''),
      dirty: options.force ? false : (existing?.dirty ?? false),
      saving: false,
      revision: (existing?.revision ?? 0) + (options.force ? 1 : 0),
      error: null,
      notice: null,
    }

    try {
      const file = await readStageFile(chapter.path, stage)
      this.entries[key] = {
        ...this.entries[key],
        status: 'ready',
        file,
        buffer: file.text,
        dirty: false,
        revision: this.entries[key].revision + 1,
        error: null,
      }
    } catch (cause) {
      this.entries[key] = {
        ...this.entries[key],
        status: 'error',
        file: null,
        buffer: '',
        dirty: false,
        error: describeError(cause),
      }
    }
  }

  /** Editor → store. Called on every keystroke. */
  setText(chapterId: string, stage: Stage, text: string): void {
    const key = DocsStore.key(chapterId, stage)
    const entry = this.entries[key]
    if (!entry) return

    this.entries[key] = {
      ...entry,
      buffer: text,
      dirty: text !== (entry.file?.text ?? ''),
      notice: null,
    }
  }

  /** Sends the buffer to the backend; the backend verifies it byte for byte. */
  async save(chapterId: string, stage: Stage): Promise<void> {
    const key = DocsStore.key(chapterId, stage)
    const entry = this.entries[key]
    if (!entry || !entry.file || entry.saving || !entry.dirty) return

    this.entries[key] = { ...entry, saving: true, error: null, notice: null }

    try {
      const saved = await saveStageFile(
        entry.chapterPath,
        entry.stage,
        entry.buffer,
        entry.file.fingerprint,
      )
      this.entries[key] = {
        ...this.entries[key],
        file: saved,
        buffer: saved.text,
        dirty: false,
        saving: false,
        notice: 'Saved',
      }
    } catch (cause) {
      this.entries[key] = {
        ...this.entries[key],
        saving: false,
        error: describeError(cause),
      }
    }
  }

  /** Discards the buffer and re-reads the file from disk. */
  async reload(chapterId: string, stage: Stage): Promise<void> {
    const entry = this.peek(chapterId, stage)
    if (!entry) return
    await this.load(
      { id: entry.chapterId, path: entry.chapterPath },
      stage,
      { force: true },
    )
  }

  hasDirty(): boolean {
    return Object.values(this.entries).some((entry) => entry.dirty)
  }

  clear(): void {
    this.entries = {}
  }
}

export const docs = new DocsStore()
