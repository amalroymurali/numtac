/** A one-shot request to open the ScratchPad with a fresh decision draft.
 *
 * The Decisions panel sets it and switches stage; the ScratchPad consumes it
 * when its editor is ready, appends the template and puts the caret under
 * `### What`.
 */
class ScratchDraft {
  private pending = $state(false)

  request(): void {
    this.pending = true
  }

  peek(): boolean {
    return this.pending
  }

  take(): boolean {
    const value = this.pending
    this.pending = false
    return value
  }
}

export const scratchDraft = new ScratchDraft()
