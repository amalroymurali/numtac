// Editor state that must outlive the component instance.
//
// StageWorkspace unmounts the editor while a document loads, so keeping the
// per-document `EditorState` and scroll offset inside the component would lose
// them on every chapter/stage switch. They live here instead, keyed by
// `chapterId::stage`, and are cleared when a different study is opened.

import type { EditorState } from '@codemirror/state'

const states = new Map<string, EditorState>()
const scrollTops = new Map<string, number>()

export const editorCache = {
  state(key: string): EditorState | undefined {
    return states.get(key)
  },
  rememberState(key: string, state: EditorState): void {
    states.set(key, state)
  },
  scrollTop(key: string): number {
    return scrollTops.get(key) ?? 0
  },
  rememberScrollTop(key: string, top: number): void {
    scrollTops.set(key, top)
  },
  clear(): void {
    states.clear()
    scrollTops.clear()
  },
}
