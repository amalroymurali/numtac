// Hand-off from the ScratchPad chat to the Decisions composer.
//
// The ScratchPad never signs a chat reply. "Make decision" only stages the
// text; the scientist reviews it in the Decisions composer and presses
// "Add proposal" and then "Sign" when they mean it.

class PromoteStore {
  /** A reply waiting to be reviewed as a decision, or null. */
  decisionDraft = $state<string | null>(null)

  /** Stages a reply for the Decisions composer. It does not write a file. */
  proposeDecision(text: string): void {
    this.decisionDraft = text
  }

  /** Takes the staged reply and clears it, so it is consumed exactly once. */
  takeDecisionDraft(): string | null {
    const draft = this.decisionDraft
    this.decisionDraft = null
    return draft
  }
}

export const promote = new PromoteStore()
