// Long-running work per stage, so the tab strip can show a spinner.
//
// Components register while their process is active and call the returned
// function when it ends. A count keeps overlapping work (for example the
// Execute queue and the ad-hoc Build dialog) from clearing the spinner early.

import type { Stage } from './stages'

class ActivityStore {
  private counts = $state<Record<string, number>>({})

  isRunning(stage: Stage): boolean {
    return (this.counts[stage] ?? 0) > 0
  }

  begin(stage: Stage): () => void {
    this.counts[stage] = (this.counts[stage] ?? 0) + 1
    let released = false
    return () => {
      if (released) return
      released = true
      const next = (this.counts[stage] ?? 1) - 1
      if (next <= 0) delete this.counts[stage]
      else this.counts[stage] = next
    }
  }
}

export const activity = new ActivityStore()
