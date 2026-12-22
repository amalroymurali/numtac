/** One-shot requests from global shortcuts to open a stage's console. */

export type ConsoleTarget = 'decisions' | 'present'

class PanelRequests {
  pending = $state<ConsoleTarget | null>(null)

  request(target: ConsoleTarget): void {
    this.pending = target
  }

  take(target: ConsoleTarget): boolean {
    if (this.pending !== target) return false
    this.pending = null
    return true
  }
}

export const panels = new PanelRequests()
