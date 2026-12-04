// Bridge between the CodeMirror update listener and the mounted editor.
//
// The listener is installed inside the document's extensions, which may be a
// cached `EditorState` restored after the component remounted. Routing through a
// module-level active handler keeps a restored state from calling into a
// destroyed component instance.

let swapping = false
let activeHandler: ((text: string) => void) | undefined

export const editorBridge = {
  setHandler(handler?: (text: string) => void): void {
    activeHandler = handler
  },
  /** Called by the update listener; ignored while we replace the document. */
  notify(text: string): void {
    if (swapping) return
    activeHandler?.(text)
  },
  beginSwap(): void {
    swapping = true
  },
  endSwap(): void {
    swapping = false
  },
}
