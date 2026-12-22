// Shared BillBoard state: the canvas view resolved from the Decision log,
// action notices, sign-conflict drafts and the cross-stage Decision focus.

import {
  billboardAddCard,
  billboardCheckSign,
  billboardMoveCard,
  billboardMoveSection,
  billboardProposeRetire,
  billboardProposeSign,
  billboardRead,
  billboardRemoveCard,
  billboardRestoreCard,
  billboardUpdateCard,
  type BillboardView,
  type CardConflictReport,
  type CardProposalResult,
  type CardRetireResult,
  type CardRow,
} from './api'
import { describeError } from './errors'
import { scratchDraft } from './scratchDraft.svelte'
import { study } from './study.svelte'

class BillboardStore {
  view = $state<BillboardView | null>(null)
  loading = $state(false)
  error = $state<string | null>(null)
  notice = $state<string | null>(null)
  conflicts = $state<CardConflictReport | null>(null)
  checking = $state<string | null>(null)
  /** Epoch milliseconds when the active conflict scan started. */
  scanStartedAt = $state(0)
  chapterPath = $state<string | null>(null)
  /** A Decision to reveal when the Decisions panel mounts. */
  focusDecisionId = $state<string | null>(null)
  focusNonce = $state(0)
  pendingNotice = $state<string | null>(null)
  private loadSeq = 0

  async load(chapterPath: string, force = false): Promise<void> {
    if (!force && this.chapterPath === chapterPath && this.view) return
    const seq = ++this.loadSeq
    const changed = this.chapterPath !== chapterPath
    this.chapterPath = chapterPath
    this.loading = true
    this.error = null
    if (changed) {
      this.view = null
      this.notice = null
      this.conflicts = null
    }
    try {
      const view = await billboardRead(chapterPath)
      if (seq !== this.loadSeq) return
      this.view = view
    } catch (cause) {
      if (seq !== this.loadSeq) return
      this.view = null
      this.error = describeError(cause)
    } finally {
      if (seq === this.loadSeq) this.loading = false
    }
  }

  adopt(view: BillboardView): void {
    this.view = view
    this.error = null
  }

  clearMessage(): void {
    this.error = null
    this.notice = null
  }

  /** Writes the prefilled resolution draft into the ScratchPad and shows it. */
  openConflictDraft(report: CardConflictReport): void {
    this.conflicts = report
    this.error = null
    this.notice = null
    const count = report.prose.length + report.code.length
    scratchDraft.request({
      text: report.draft,
      notice: `Signing blocked by ${count} conflict${count === 1 ? '' : 's'} — review the resolution draft, save, then Push as proposal.`,
    })
    study.setStage('scratchpad')
  }

  async addCard(
    chapterPath: string,
    section: string,
    title: string,
    rows: CardRow[],
    source: string | null,
  ): Promise<boolean> {
    this.error = null
    this.notice = null
    try {
      this.view = await billboardAddCard(chapterPath, section, title, rows, source)
      this.notice = `Added "${title.trim()}" to BillBoard — unsigned, not in force.`
      return true
    } catch (cause) {
      this.error = describeError(cause)
      return false
    }
  }

  async updateCard(
    chapterPath: string,
    title: string,
    rows: CardRow[],
    revise: boolean,
    newTitle: string | null = null,
  ): Promise<boolean> {
    this.error = null
    this.notice = null
    try {
      this.view = await billboardUpdateCard(
        chapterPath,
        title,
        rows,
        revise,
        newTitle && newTitle.trim() && newTitle.trim() !== title ? newTitle.trim() : null,
      )
      this.notice = revise
        ? `Updated "${title}" — the signed mandate stays in force until a new signature is signed.`
        : `Updated "${newTitle?.trim() || title}".`
      return true
    } catch (cause) {
      this.error = describeError(cause)
      return false
    }
  }

  async removeCard(chapterPath: string, title: string): Promise<boolean> {
    this.error = null
    this.notice = null
    try {
      this.view = await billboardRemoveCard(chapterPath, title)
      this.notice = `Removed "${title}".`
      return true
    } catch (cause) {
      this.error = describeError(cause)
      return false
    }
  }

  async restoreCard(chapterPath: string, title: string): Promise<boolean> {
    this.error = null
    this.notice = null
    try {
      this.view = await billboardRestoreCard(chapterPath, title)
      this.notice = `Restored "${title}" from its signed mandate.`
      return true
    } catch (cause) {
      this.error = describeError(cause)
      return false
    }
  }

  async moveCard(
    chapterPath: string,
    title: string,
    section: string,
    index: number,
  ): Promise<boolean> {
    this.error = null
    try {
      this.view = await billboardMoveCard(chapterPath, title, section, index)
      return true
    } catch (cause) {
      this.error = describeError(cause)
      return false
    }
  }

  async moveSection(chapterPath: string, title: string, index: number): Promise<boolean> {
    this.error = null
    try {
      this.view = await billboardMoveSection(chapterPath, title, index)
      return true
    } catch (cause) {
      this.error = describeError(cause)
      return false
    }
  }

  /**
   * Runs the signing conflict scan while exposing a single shared busy state
   * so BillBoard and Decisions can show the same banner and prevent duplicate
   * scans. Concurrent calls return null until the active scan finishes.
   */
  async checkSign(
    chapterPath: string,
    title: string,
  ): Promise<CardConflictReport | null> {
    if (this.checking !== null) return null
    this.checking = title
    this.scanStartedAt = Date.now()
    try {
      return await billboardCheckSign(chapterPath, title)
    } finally {
      this.checking = null
      this.scanStartedAt = 0
    }
  }

  async proposeSign(
    chapterPath: string,
    title: string,
  ): Promise<CardProposalResult | null> {
    if (this.checking !== null) return null
    this.error = null
    this.notice = null
    this.conflicts = null
    try {
      const report = await this.checkSign(chapterPath, title)
      if (!report) return null
      if (!report.clean) {
        this.openConflictDraft(report)
        return null
      }
      const result = await billboardProposeSign(chapterPath, title)
      this.adopt(result.view)
      this.pendingNotice = `Proposed signing BillBoard card "${title}". Sign it below to put it in force.`
      if (result.decision.id) {
        this.focusDecisionId = result.decision.id
        this.focusNonce += 1
      }
      study.setStage('decisions')
      return result
    } catch (cause) {
      this.error = describeError(cause)
      return null
    }
  }

  async proposeRetire(
    chapterPath: string,
    title: string,
  ): Promise<CardRetireResult | null> {
    this.error = null
    this.notice = null
    try {
      const result = await billboardProposeRetire(chapterPath, title)
      this.adopt(result.view)
      this.conflicts = null
      this.pendingNotice = `Proposed retiring BillBoard card "${title}". The mandate stays in force until the Decision is signed.`
      if (result.decision.id) {
        this.focusDecisionId = result.decision.id
        this.focusNonce += 1
      }
      study.setStage('decisions')
      return result
    } catch (cause) {
      this.error = describeError(cause)
      return null
    }
  }

  focusDecision(id: string): void {
    this.focusDecisionId = id
    this.focusNonce += 1
    study.setStage('decisions')
  }

  takeNotice(): string | null {
    const value = this.pendingNotice
    this.pendingNotice = null
    return value
  }

}

export const billboard = new BillboardStore()
