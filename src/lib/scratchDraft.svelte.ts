/** A one-shot request to open the ScratchPad with a fresh decision draft.
 *
 * The Decisions panel sets it and switches stage; the ScratchPad consumes it
 * when its editor is ready, appends the draft and puts the caret under
 * `### What`. A conflict block passes a prefilled draft and a notice.
 */
export interface ScratchDraftRequest {
  /** Draft Markdown; omitted means the empty What/Why/Details template. */
  text?: string
  /** Status notice shown in the ScratchPad after inserting the draft. */
  notice?: string
}

class ScratchDraft {
  private pending = $state<ScratchDraftRequest | null>(null)

  request(request: ScratchDraftRequest = {}): void {
    this.pending = request
  }

  peek(): ScratchDraftRequest | null {
    return this.pending
  }

  take(): ScratchDraftRequest | null {
    const value = this.pending
    this.pending = null
    return value
  }
}

export const scratchDraft = new ScratchDraft()
