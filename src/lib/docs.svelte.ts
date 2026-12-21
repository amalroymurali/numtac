// Per-chapter, per-stage document cache.
//
// The buffer is the single mutable representation of a document: the editor
// writes into it, the preview derives from it, and only `save()` sends it to
// the Rust backend. `file` always mirrors what is on disk, so `dirty` is simply
// "the buffer differs from the file".

import {
  checkProvenance,
  readStageFile,
  saveStageFile,
  type ProvenanceReport,
  type StageFile,
} from './api'
import { formatTables } from './editor/tableFormat'
import { describeError } from './errors'
import { isTextStage, type Stage } from './stages'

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
  /** Bumped after a successful save; the Present panel watches it to rebuild. */
  saveEpoch: number
  /**
   * Unsaved text that was set aside when an external write replaced the
   * buffer. `null` when there is nothing to restore.
   */
  recovery: string | null
  error: string | null
  notice: string | null
  /** Last provenance report, when the stage is `results`. */
  provenance: ProvenanceReport | null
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
    if (!isTextStage(stage)) return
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
      saveEpoch: existing?.saveEpoch ?? 0,
      recovery: null,
      error: null,
      notice: null,
      provenance: existing?.provenance ?? null,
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

  /**
   * Applies a programmatic edit (a helper action, not typing) to the buffer.
   * Bumping `revision` is what makes the editor adopt the new text.
   */
  applyEdit(chapterId: string, stage: Stage, text: string): void {
    const key = DocsStore.key(chapterId, stage)
    const entry = this.entries[key]
    if (!entry) return

    this.entries[key] = {
      ...entry,
      buffer: text,
      dirty: text !== (entry.file?.text ?? ''),
      revision: entry.revision + 1,
      notice: null,
    }
  }

  /** Sends the buffer to the backend; the backend verifies it byte for byte. */
  async save(chapterId: string, stage: Stage): Promise<void> {
    const key = DocsStore.key(chapterId, stage)
    const entry = this.entries[key]
    if (!entry || !entry.file || entry.saving || !entry.dirty) return

    this.entries[key] = { ...entry, saving: true, error: null, notice: null }
    const formatted =
      entry.stage === 'decisions' ? entry.buffer : formatTables(entry.buffer)
    const aligned = formatted !== entry.buffer

    try {
      const outcome = await saveStageFile(
        entry.chapterPath,
        entry.stage,
        formatted,
        entry.file.fingerprint,
      )
      this.entries[key] = {
        ...this.entries[key],
        file: outcome.file,
        buffer: outcome.file.text,
        dirty: false,
        saving: false,
        revision: this.entries[key].revision + (aligned ? 1 : 0),
        saveEpoch: this.entries[key].saveEpoch + 1,
        notice: aligned ? 'Saved — tables aligned' : 'Saved',
        provenance: outcome.provenance ?? this.entries[key].provenance,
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

  /**
   * Re-reads a stage file and folds the result into the cache. Used after a
   * build run, which may append a progress snippet to the ScratchPad.
   */
  async refresh(chapter: ChapterRef, stage: Stage): Promise<void> {
    if (!isTextStage(stage)) return
    const entry = this.peek(chapter.id, stage)
    if (!entry || entry.status !== 'ready') return
    try {
      this.observe(chapter.id, stage, await readStageFile(chapter.path, stage))
    } catch {
      // Best effort; an explicit Reload reports the real error.
    }
  }

  /**
   * Folds one observation of the on-disk file into the cache. The watcher calls
   * this every tick, so the editor follows writes made outside the app — the
   * agent's own edits included.
   *
   * The file always wins: that is the live update, and it is what lets an agent
   * write straight into the open buffer. Unsaved text is never thrown away
   * silently — it is kept in `recovery`, and the editor offers Restore.
   */
  observe(chapterId: string, stage: Stage, file: StageFile): void {
    if (!isTextStage(stage)) return
    const key = DocsStore.key(chapterId, stage)
    const entry = this.entries[key]
    if (!entry || entry.status !== 'ready' || !entry.file || entry.saving) return
    if (file.fingerprint === entry.file.fingerprint) return

    const setAside =
      entry.dirty && entry.buffer !== file.text ? entry.buffer : entry.recovery

    this.entries[key] = {
      ...entry,
      file,
      buffer: file.text,
      dirty: false,
      recovery: setAside,
      revision: entry.revision + 1,
      error: null,
      notice: null,
    }
  }

  /** Puts the set-aside unsaved text back into the buffer. */
  restoreRecovery(chapterId: string, stage: Stage): void {
    const key = DocsStore.key(chapterId, stage)
    const entry = this.entries[key]
    if (!entry?.recovery) return
    this.entries[key] = {
      ...entry,
      buffer: entry.recovery,
      dirty: entry.recovery !== (entry.file?.text ?? ''),
      recovery: null,
      revision: entry.revision + 1,
      error: null,
      notice: null,
    }
  }

  /** Drops the set-aside text; the file version stays. */
  dismissRecovery(chapterId: string, stage: Stage): void {
    const key = DocsStore.key(chapterId, stage)
    const entry = this.entries[key]
    if (!entry?.recovery) return
    this.entries[key] = { ...entry, recovery: null }
  }

  /** Re-runs provenance validation for `results` and stores the report. */
  async refreshProvenance(chapterId: string, stage: Stage): Promise<void> {
    const key = DocsStore.key(chapterId, stage)
    const entry = this.entries[key]
    if (!entry || entry.stage !== 'results') return

    try {
      const report = await checkProvenance(entry.chapterPath)
      this.entries[key] = { ...this.entries[key], provenance: report }
    } catch (cause) {
      this.entries[key] = { ...this.entries[key], error: describeError(cause) }
    }
  }

  hasDirty(): boolean {
    return Object.values(this.entries).some((entry) => entry.dirty)
  }

  clear(): void {
    this.entries = {}
  }
}

export const docs = new DocsStore()
