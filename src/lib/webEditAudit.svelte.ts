import {
  auditWebEdit,
  opencodeChatUrl,
  readStageFile,
  type ChapterEntry,
} from './api'
import { docs } from './docs.svelte'
import { describeError } from './errors'
import { AUDITED_STAGES } from './stages'
import { study } from './study.svelte'

const INTERVAL_MS = 1500

/**
 * Watches the five writable prose files of the open chapter and appends one
 * unsigned `[web edit]` block per external change.
 *
 * It lives at the shell level, not in the OpenCode pane: the pane is absent on
 * Decisions and Dashboard, which is exactly when a running agent writes.
 */
class WebEditAuditStore {
  /** The last audit failure, shown by the pane when it is mounted. */
  error = $state<string | null>(null)

  private chapterId: string | null = null
  private path = ''
  private session: string | null = null
  private seen = new Map<string, { fingerprint: string; text: string }>()
  private attempted = new Set<string>()
  private inFlight = new Set<string>()
  private stopped = true
  private timer: ReturnType<typeof setInterval> | null = null

  start(chapter: ChapterEntry): void {
    if (this.chapterId === chapter.id && !this.stopped) return
    this.stop()
    this.chapterId = chapter.id
    this.path = chapter.path
    this.stopped = false
    void this.poll()
    this.timer = setInterval(() => void this.poll(), INTERVAL_MS)
  }

  stop(): void {
    this.stopped = true
    if (this.timer) clearInterval(this.timer)
    this.timer = null
    this.chapterId = null
    this.path = ''
    this.session = null
    this.seen = new Map()
    this.attempted = new Set()
    this.inFlight = new Set()
  }

  /** The chapter's shared chat session, found or created by title. */
  private async resolveSession(): Promise<string | null> {
    if (!this.chapterId || !this.path) return null
    try {
      const title = `Studio · ${study.index?.name ?? 'study'} · ${this.chapterId}`
      const chat = await opencodeChatUrl(title, this.path, false, 'stage-write')
      return chat.sessionId
    } catch {
      // No chat yet is not an error: the next tick tries again.
      return null
    }
  }

  private async poll(): Promise<void> {
    const chapterId = this.chapterId
    const path = this.path
    if (this.stopped || !chapterId || !path) return

    if (!this.session) this.session = await this.resolveSession()
    if (!this.session || this.stopped) return

    for (const stage of AUDITED_STAGES) {
      const key = `${chapterId}::${stage}`
      if (this.inFlight.has(key)) continue
      try {
        const file = await readStageFile(path, stage)
        if (this.stopped) return

        const previous = this.seen.get(key)
        if (!previous) {
          // First sight of this file: record it, never audit what was there.
          this.seen.set(key, { fingerprint: file.fingerprint, text: file.text })
          continue
        }
        if (previous.fingerprint === file.fingerprint) continue

        const known = docs.peek(chapterId, stage)
        const appSaved =
          Boolean(known?.saving) || known?.file?.fingerprint === file.fingerprint

        // Advance before awaiting: a second tick or a remount must not audit
        // the same change twice.
        this.seen.set(key, { fingerprint: file.fingerprint, text: file.text })
        if (appSaved || this.attempted.has(file.fingerprint)) continue

        this.inFlight.add(key)
        try {
          await auditWebEdit(path, stage, this.session, previous.text, file.text)
          this.error = null
        } catch (cause) {
          // A broken audit must never stop the scientist working, and it must
          // not retry every tick.
          this.attempted.add(file.fingerprint)
          this.error = describeError(cause)
        } finally {
          this.inFlight.delete(key)
        }
      } catch {
        // Best effort: a chapter being rewritten on disk is not fatal.
      }
    }
  }
}

export const webEditAudit = new WebEditAuditStore()
