<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { Compartment, EditorState } from '@codemirror/state'
  import { EditorView, keymap } from '@codemirror/view'
  import { redo, undo } from '@codemirror/commands'
  import { basicSetup } from 'codemirror'
  import { markdown, markdownLanguage } from '@codemirror/lang-markdown'
  import { editorBridge } from '../editor/bridge'
  import { editorCache } from '../editor/cache'
  import {
    applyEdit,
    insertLink,
    wrapSelection,
  } from '../editor/format'
  import type { EditorHandle } from '../editor/handle'
  import {
    livePreview,
    livePreviewAtomic,
    livePreviewKeymap,
    livePreviewTheme,
  } from '../editor/livePreview'
  import { quartoDecorations, studioTheme } from '../editor/quarto'
  import { ui } from '../ui.svelte'

  let {
    text,
    docKey,
    revision,
    onChange,
    onSelection,
    mode = 'source',
    onAgentKey,
    onMathKey,
    onTableKey,
    handle = $bindable(null),
  }: {
    text: string
    docKey: string
    /** Bumped when the buffer is replaced from disk; not on user edits. */
    revision: number
    onChange?: (text: string) => void
    /** Cursor offset after a move or edit; drives the outline highlight. */
    onSelection?: (offset: number) => void
    /** `live` hides markdown syntax away from the cursor and styles the result. */
    mode?: 'source' | 'live'
    /** ⌘⏎ inside the editor. */
    onAgentKey?: () => void
    /** ⇧⌘M inside the editor. */
    onMathKey?: () => void
    /** ⌥⇧F inside the editor. */
    onTableKey?: () => void
    handle?: EditorHandle | null
  } = $props()

  let host = $state<HTMLDivElement>()
  let view: EditorView | null = null
  let appliedKey = ''
  let appliedRevision = -1
  const readOnly = new Compartment()
  const wrap = new Compartment()

  $effect(() => {
    editorBridge.setHandler(onChange)
  })

  function extensions() {
    return [
      basicSetup,
      markdown({ base: markdownLanguage }),
      quartoDecorations,
      studioTheme,
      mode === 'live' ? livePreview : [],
      mode === 'live' ? livePreviewAtomic : [],
      mode === 'live' ? livePreviewKeymap : [],
      mode === 'live' ? livePreviewTheme : [],
      readOnly.of([EditorState.readOnly.of(false), EditorView.editable.of(true)]),
      keymap.of([
        {
          key: 'Mod-Enter',
          run: () => {
            onAgentKey?.()
            return true
          },
        },
        {
          key: 'Mod-Shift-m',
          run: () => {
            onMathKey?.()
            return true
          },
        },
        {
          key: 'Mod-b',
          run: () => {
            if (!handle) return false
            const { from, to } = handle.selection()
            applyEdit(handle, wrapSelection(handle.text(), from, to, '**', '**', 'bold text'))
            return true
          },
        },
        {
          key: 'Mod-i',
          run: () => {
            if (!handle) return false
            const { from, to } = handle.selection()
            applyEdit(handle, wrapSelection(handle.text(), from, to, '*', '*', 'italic text'))
            return true
          },
        },
        {
          key: 'Mod-k',
          run: () => {
            if (!handle) return false
            const { from, to } = handle.selection()
            applyEdit(handle, insertLink(handle.text(), from, to))
            return true
          },
        },
      ]),
      EditorView.domEventHandlers({
        keydown(event) {
          if (event.altKey && event.shiftKey && event.code === 'KeyF') {
            event.preventDefault()
            onTableKey?.()
            return true
          }
          return false
        },
      }),
      wrap.of(ui.wordWrap ? EditorView.lineWrapping : []),
      EditorView.updateListener.of((update) => {
        if (update.docChanged) editorBridge.notify(update.state.doc.toString())
        if (update.docChanged || update.selectionSet) {
          onSelection?.(update.state.selection.main.head)
        }
      }),
    ]
  }

  function onScroll() {
    if (view) editorCache.rememberScrollTop(appliedKey, view.scrollDOM.scrollTop)
  }

  onMount(() => {
    if (!host) return

    const initial = untrack(() => ({ text, docKey, revision }))
    appliedKey = initial.docKey
    appliedRevision = initial.revision

    const cached = editorCache.state(initial.docKey)
    view = new EditorView({
      state:
        cached ??
        EditorState.create({ doc: initial.text, extensions: extensions() }),
      parent: host,
    })
    view.scrollDOM.scrollTop = editorCache.scrollTop(initial.docKey)
    view.scrollDOM.addEventListener('scroll', onScroll, { passive: true })
    onSelection?.(view.state.selection.main.head)

    handle = {
      insert(offset: number, insertText: string): number {
        if (!view) return offset
        const end = offset + insertText.length
        view.dispatch({
          changes: { from: offset, insert: insertText },
          selection: { anchor: offset, head: end },
          scrollIntoView: true,
          userEvent: 'input.agent',
        })
        view.focus()
        return end
      },
      cursorOffset(): number {
        return view?.state.selection.main.head ?? 0
      },
      selection() {
        const range = view?.state.selection.main
        return { from: range?.from ?? 0, to: range?.to ?? 0 }
      },
      replaceRange(from: number, to: number, text: string): void {
        if (!view) return
        view.dispatch({
          changes: { from, to, insert: text },
          selection: { anchor: from + text.length },
          scrollIntoView: true,
          userEvent: 'input.format',
        })
        view.focus()
      },
      selectRange(from: number, to: number): void {
        if (!view) return
        view.dispatch({
          selection: { anchor: from, head: to },
          scrollIntoView: true,
        })
        view.focus()
      },
      text(): string {
        return view?.state.doc.toString() ?? ''
      },
      select(offset: number): void {
        if (!view) return
        view.dispatch({
          selection: { anchor: offset },
          scrollIntoView: true,
        })
        view.focus()
      },
      coords(offset: number) {
        const rect = view?.coordsAtPos(offset)
        return rect ? { left: rect.left, top: rect.top, bottom: rect.bottom } : null
      },
      focus(): void {
        view?.focus()
      },
      setReadOnly(value: boolean): void {
        view?.dispatch({
          effects: readOnly.reconfigure([
            EditorState.readOnly.of(value),
            EditorView.editable.of(!value),
          ]),
        })
      },
      undo(): void {
        if (view) undo(view)
      },
      redo(): void {
        if (view) redo(view)
      },
    }

    return () => {
      if (view) editorCache.rememberState(appliedKey, view.state)
      view?.scrollDOM.removeEventListener('scroll', onScroll)
      view?.destroy()
      view = null
      handle = null
      editorBridge.setHandler(undefined)
    }
  })

  // Swapping documents reuses the single EditorView, so the DOM is never
  // rebuilt and each document keeps its own state and scroll position.
  $effect(() => {
    const key = docKey
    const rev = revision
    if (!view) return
    if (key === appliedKey && rev === appliedRevision) return

    const nextText = untrack(() => text)
    editorCache.rememberState(appliedKey, view.state)

    appliedKey = key
    appliedRevision = rev

    const cached = editorCache.state(key)
    editorBridge.beginSwap()
    if (cached && cached.doc.toString() === nextText) {
      view.setState(cached)
    } else {
      view.setState(EditorState.create({ doc: nextText, extensions: extensions() }))
    }
    editorBridge.endSwap()

    view.scrollDOM.scrollTop = editorCache.scrollTop(key)
    onSelection?.(view.state.selection.main.head)
  })

  // Word wrap is the one editor preference CodeMirror cannot express in CSS.
  $effect(() => {
    const on = ui.wordWrap
    view?.dispatch({
      effects: wrap.reconfigure(on ? EditorView.lineWrapping : []),
    })
  })
</script>

<div
  class="editor-host"
  class:live={mode === 'live'}
  class:source={mode === 'source'}
  data-cursor={ui.cursorStyle}
  data-blink={ui.cursorBlink ? 'on' : 'off'}
  data-gutters={ui.lineNumbers ? 'on' : 'off'}
  bind:this={host}
></div>

<style>
  .editor-host {
    height: 100%;
    min-height: 0;
    overflow: hidden;
    background-color: var(--cm-bg);
    background-image: var(--cm-bg-image);
    background-repeat: repeat;
  }

  .editor-host :global(.cm-editor) {
    height: 100%;
  }

  .editor-host.live {
    background-color: var(--cm-bg);
    background-image: var(--cm-bg-image);
    background-repeat: repeat;
  }

  .editor-host :global(.cm-cursor) {
    border-left-color: var(--cm-cursor);
    border-left-width: 2px;
    margin-left: -1px;
  }

  .editor-host[data-cursor='block'] :global(.cm-cursor) {
    border-left: none;
    width: 0.62em;
    margin-left: 0;
    background: var(--cm-cursor);
    opacity: 0.55;
  }

  .editor-host[data-cursor='underline'] :global(.cm-cursor) {
    border-left: none;
    border-bottom: 2px solid var(--cm-cursor);
    width: 0.62em;
    margin-left: 0;
  }

  .editor-host[data-blink='off']
    :global(.cm-editor.cm-focused > .cm-scroller > .cm-cursorLayer) {
    animation: none;
  }

  .editor-host[data-gutters='off'] :global(.cm-gutters) {
    display: none;
  }

  /* The source editor's text column, gutters included, is centred at the
     configured width. The live editor constrains `.cm-content` instead. */
  .editor-host.source {
    display: flex;
    justify-content: center;
  }

  .editor-host.source :global(.cm-editor) {
    width: var(--editor-width);
    max-width: 100%;
    height: 100%;
  }
</style>
