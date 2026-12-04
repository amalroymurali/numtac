/** Imperative surface a mounted CodeMirror editor exposes to its host. */
export interface EditorHandle {
  /** Inserts text and selects it; returns the offset just after the insert. */
  insert(offset: number, text: string): number
  cursorOffset(): number
  /** Current selection, as document offsets. */
  selection(): { from: number; to: number }
  /** Replaces a range and puts the caret after the replacement. */
  replaceRange(from: number, to: number, text: string): void
  /** Selects a range (or places the caret when `from === to`). */
  selectRange(from: number, to: number): void
  /** Full document text, for line-aware formatting. */
  text(): string
  /** Moves the caret to a position (used to reveal a figure's source). */
  select(offset: number): void
  /** Viewport coordinates of a position, for anchoring a popover. */
  coords(offset: number): { left: number; top: number; bottom: number } | null
  focus(): void
  setReadOnly(readOnly: boolean): void
  undo(): void
  redo(): void
}
