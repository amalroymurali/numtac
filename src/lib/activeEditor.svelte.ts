/** The editor currently visible in the stage pane, for the shared OpenCode
 * pane's "Add to <stage>" action. Only one prose stage is visible at a time. */

import type { EditorHandle } from './editor/handle'
import type { Stage } from './stages'

class ActiveEditorStore {
  handle = $state<EditorHandle | null>(null)
  stage = $state<Stage | null>(null)
  chapterId = $state<string | null>(null)

  set(handle: EditorHandle, stage: Stage, chapterId: string): void {
    this.handle = handle
    this.stage = stage
    this.chapterId = chapterId
  }

  /** Clears only if this is still the registered editor, so a late unmount
   * from the previous stage cannot erase the new stage's handle. */
  clear(handle: EditorHandle | null): void {
    if (this.handle !== handle) return
    this.handle = null
    this.stage = null
    this.chapterId = null
  }
}

export const activeEditor = new ActiveEditorStore()
