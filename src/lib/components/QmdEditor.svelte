<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { Compartment, EditorState } from '@codemirror/state'
  import { EditorView } from '@codemirror/view'
  import { redo, undo } from '@codemirror/commands'
  import { basicSetup } from 'codemirror'
  import { markdown, markdownLanguage } from '@codemirror/lang-markdown'
  import { agentPin } from '../agentPin.svelte'
  import { keybindings } from '../keybindings.svelte'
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
  import { formatTableAt } from '../editor/tableFormat'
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
    pinKey = null,
    pinFile = '',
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
    /** Chapter+stage key of the shared OpenCode pin; null for unpinned docs. */
    pinKey?: string | null
    /** File name shown in the pin tooltip, e.g. `results.qmd`. */
    pinFile?: string
    handle?: EditorHandle | null
  } = $props()

  let host = $state<HTMLDivElement>()
  let view: EditorView | null = null
  let appliedKey = ''
  let appliedRevision = -1
  let pinFrame = 0
  const readOnly = new Compartment()
  const wrap = new Compartment()

  let activePin = $derived(
    pinKey && agentPin.view?.key === pinKey ? agentPin.view : null,
  )

  $effect(() => {
    editorBridge.setHandler(onChange)
  })

  /** Keeps the caret on the same line/cell while a table gains padding. */
  function mapTableCursor(oldText: string, newText: string, offset: number): number {
    const before = oldText.slice(0, offset)
    const lineIndex = before.split('\n').length - 1
    const oldLineStart = before.lastIndexOf('\n') + 1
    const oldCol = offset - oldLineStart
    const oldLine = oldText.split('\n')[lineIndex] ?? ''
    const newLine = newText.split('\n')[lineIndex] ?? ''
    let cellIndex = 0
    let segStartOld = 0
    for (let index = 0; index < oldCol && index < oldLine.length; index += 1) {
      if (oldLine[index] === '|') {
        cellIndex += 1
        segStartOld = index + 1
      }
    }
    let segStartNew = 0
    for (let count = 0; count < cellIndex; count += 1) {
      const next = newLine.indexOf('|', segStartNew)
      segStartNew = next < 0 ? newLine.length : next + 1
    }
    const oldSegEnd = oldLine.indexOf('|', oldCol)
    const newSegEnd = newLine.indexOf('|', segStartNew)
    const oldSeg = oldLine.slice(segStartOld, oldSegEnd < 0 ? oldLine.length : oldSegEnd)
    const newSeg = newLine.slice(segStartNew, newSegEnd < 0 ? newLine.length : newSegEnd)
    const oldLead = oldSeg.length - oldSeg.trimStart().length
    const newLead = newSeg.length - newSeg.trimStart().length
    const offsetInSeg = Math.max(0, oldCol - segStartOld)
    const mappedInSeg =
      offsetInSeg <= oldLead
        ? Math.min(offsetInSeg, newLead)
        : Math.min(newSeg.length, newLead + (offsetInSeg - oldLead))
    const newCol = Math.min(newLine.length, segStartNew + mappedInSeg)
    const prior = newText.split('\n').slice(0, lineIndex)
    return prior.reduce((sum, line) => sum + line.length + 1, 0) + newCol
  }

  function alignTableAtCursor(view: EditorView): void {
    const range = view.state.selection.main
    if (!range.empty) return
    const doc = view.state.doc.toString()
    const edit = formatTableAt(doc, range.head)
    if (!edit) return
    const oldBlock = doc.slice(edit.from, edit.to)
    const cursor = edit.from + mapTableCursor(oldBlock, edit.insert, range.head - edit.from)
    view.dispatch({
      changes: { from: edit.from, to: edit.to, insert: edit.insert },
      selection: { anchor: cursor },
    })
  }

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
      EditorView.domEventHandlers({
        keydown(event) {
          const action = keybindings.matchEvent(event)
          if (!action) return false
          if (action === 'agent-at-cursor') {
            if (!onAgentKey) return false
            event.preventDefault()
            event.stopPropagation()
            onAgentKey()
            return true
          }
          if (action === 'insert-math') {
            if (!onMathKey) return false
            event.preventDefault()
            event.stopPropagation()
            onMathKey()
            return true
          }
          if (action === 'align-tables') {
            if (!onTableKey) return false
            event.preventDefault()
            event.stopPropagation()
            onTableKey()
            return true
          }
          if (!handle) return false
          const { from, to } = handle.selection()
          if (action === 'bold') {
            event.preventDefault()
            event.stopPropagation()
            applyEdit(handle, wrapSelection(handle.text(), from, to, '**', '**', 'bold text'))
            return true
          }
          if (action === 'italic') {
            event.preventDefault()
            event.stopPropagation()
            applyEdit(handle, wrapSelection(handle.text(), from, to, '*', '*', 'italic text'))
            return true
          }
          if (action === 'insert-link') {
            event.preventDefault()
            event.stopPropagation()
            applyEdit(handle, insertLink(handle.text(), from, to))
            return true
          }
          return false
        },
        mousedown(event, targetView) {
          const key = pinKey
          if (!key || !event.altKey || event.button !== 0) return false
          const pos = targetView.posAtCoords({ x: event.clientX, y: event.clientY })
          if (pos === null) return false
          agentPin.set(key, pos, targetView.state.doc.length)
          event.preventDefault()
          return true
        },
      }),
      wrap.of(ui.wordWrap ? EditorView.lineWrapping : []),
      EditorView.updateListener.of((update) => {
        if (update.docChanged) {
          const key = pinKey
          if (key) {
            agentPin.map(
              key,
              (position, assoc) => update.changes.mapPos(position, assoc ?? 1),
              update.state.doc.length,
            )
          }
          editorBridge.notify(update.state.doc.toString())
          schedulePinMeasure()
        } else if (update.viewportChanged || update.geometryChanged) {
          schedulePinMeasure()
        }
        if (update.docChanged || update.selectionSet) {
          onSelection?.(update.state.selection.main.head)
        }
        if (update.selectionSet && !update.docChanged) {
          const target = update.view
          queueMicrotask(() => {
            if (view === target && target.dom.isConnected) alignTableAtCursor(target)
          })
        }
      }),
    ]
  }

  function onScroll() {
    if (view) editorCache.rememberScrollTop(appliedKey, view.scrollDOM.scrollTop)
    schedulePinMeasure()
  }

  /** Measures the pinned line and publishes the brace/scrollbar geometry. */
  function measurePin(): void {
    const current = view
    const key = pinKey
    if (!current || !key) return

    const docLength = current.state.doc.length
    const offset = agentPin.ensure(key, docLength)
    const line = current.state.doc.lineAt(offset)
    const block = current.lineBlockAt(offset)
    const lineTop = current.documentTop + block.top
    const lineBottom = lineTop + block.height
    const rect = current.scrollDOM.getBoundingClientRect()
    const scrollState: 'visible' | 'above' | 'below' =
      lineBottom <= rect.top ? 'above' : lineTop >= rect.bottom ? 'below' : 'visible'
    const contentHeight = Math.max(1, current.contentHeight)
    const fraction = Math.min(
      1,
      Math.max(0, (block.top + block.height / 2) / contentHeight),
    )
    const trackHeight = Math.max(1, rect.height)
    const markerPad = 11
    const scrollbarTop = Math.min(
      trackHeight - markerPad,
      Math.max(markerPad, fraction * trackHeight),
    )

    agentPin.setView({
      key,
      file: pinFile,
      offset,
      line: line.number,
      state: scrollState,
      top: lineTop,
      bottom: lineBottom,
      scrollbarTop,
    })
  }

  function schedulePinMeasure(): void {
    if (!view || !pinKey || pinFrame) return
    pinFrame = requestAnimationFrame(() => {
      pinFrame = 0
      measurePin()
    })
  }

  function jumpToPin(): void {
    const current = view
    const key = pinKey
    if (!current || !key) return
    const offset = agentPin.ensure(key, current.state.doc.length)
    const block = current.lineBlockAt(offset)
    const scroller = current.scrollDOM
    const target = block.top + block.height / 2 - scroller.clientHeight / 2
    scroller.scrollTop = Math.max(
      0,
      Math.min(target, Math.max(0, scroller.scrollHeight - scroller.clientHeight)),
    )
    schedulePinMeasure()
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
    const observer = new ResizeObserver(() => schedulePinMeasure())
    observer.observe(host)
    window.addEventListener('resize', schedulePinMeasure)
    onSelection?.(view.state.selection.main.head)
    if (pinKey) agentPin.ensure(pinKey, view.state.doc.length)
    schedulePinMeasure()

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
      if (pinFrame) cancelAnimationFrame(pinFrame)
      pinFrame = 0
      observer.disconnect()
      window.removeEventListener('resize', schedulePinMeasure)
      view?.scrollDOM.removeEventListener('scroll', onScroll)
      if (pinKey) agentPin.clearView(pinKey)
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
    if (pinKey) agentPin.ensure(pinKey, view.state.doc.length)
    schedulePinMeasure()
  })

  // A pin move or a stage/chapter swap must refresh the brace and scrollbar
  // marker immediately, without waiting for the next scroll.
  $effect(() => {
    const key = pinKey
    if (!view) return
    if (key) {
      void agentPin.anchors[key]
      agentPin.ensure(key, view.state.doc.length)
    }
    schedulePinMeasure()
  })

  // Word wrap is the one editor preference CodeMirror cannot express in CSS.
  $effect(() => {
    const on = ui.wordWrap
    view?.dispatch({
      effects: wrap.reconfigure(on ? EditorView.lineWrapping : []),
    })
  })
</script>

<div class="qmd-editor">
  <div
    class="editor-host"
    class:live={mode === 'live'}
    class:source={mode === 'source'}
    data-cursor={ui.cursorStyle}
    data-blink={ui.cursorBlink ? 'on' : 'off'}
    data-gutters={ui.lineNumbers ? 'on' : 'off'}
    bind:this={host}
  ></div>
  {#if activePin}
    <button
      type="button"
      class="editor-pin"
      data-pin-state={activePin.state}
      style="top: {activePin.scrollbarTop}px"
      title="OpenCode pin · {activePin.file || 'editor'} line {activePin.line}"
      aria-label="Jump to the OpenCode pin at {activePin.file || 'editor'} line {activePin.line}"
      onclick={jumpToPin}
    >✦</button>
  {/if}
</div>

<style>
  .qmd-editor {
    position: relative;
    height: 100%;
    min-height: 0;
  }

  .editor-pin {
    position: absolute;
    right: 1px;
    z-index: 5;
    width: 20px;
    height: 22px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    border: 1.5px solid color-mix(in srgb, var(--accent) 70%, white);
    border-radius: 999px;
    background: var(--accent);
    color: #fff;
    font: inherit;
    font-size: 0.88rem;
    font-weight: 700;
    line-height: 1;
    cursor: pointer;
    transform: translateY(-50%);
    box-shadow:
      0 0 0 2px color-mix(in srgb, var(--cm-bg) 70%, transparent),
      0 2px 7px rgb(0 0 0 / 38%);
  }

  .editor-pin:hover,
  .editor-pin:focus-visible {
    outline: none;
    background: color-mix(in srgb, var(--accent) 86%, black);
    box-shadow:
      0 0 0 2px color-mix(in srgb, var(--cm-bg) 70%, transparent),
      0 0 0 4px color-mix(in srgb, var(--accent) 35%, transparent),
      0 2px 8px rgb(0 0 0 / 42%);
  }

  .editor-pin[data-pin-state='above'],
  .editor-pin[data-pin-state='below'] {
    opacity: 0.88;
  }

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

  /* Keep a slim, theme-aware scrollbar visible on the editor's right edge.
     Native overlay scrollbars are light-on-dark in the dark colour scheme and
     vanish against the Paper background; in the source editor WebKit can also
     drop a scrollbar inside a flex-centred host. */
  .editor-host :global(.cm-scroller)::-webkit-scrollbar {
    width: 12px;
    height: 12px;
  }

  .editor-host :global(.cm-scroller)::-webkit-scrollbar-track {
    background: var(--cm-scrollbar-track, transparent);
  }

  .editor-host :global(.cm-scroller)::-webkit-scrollbar-thumb {
    background-color: var(--cm-scrollbar-thumb, var(--cm-muted));
    border: 3px solid transparent;
    border-radius: 999px;
    background-clip: padding-box;
  }

  .editor-host :global(.cm-scroller)::-webkit-scrollbar-thumb:hover {
    background-color: var(--cm-scrollbar-thumb-hover, var(--cm-accent));
    background-clip: padding-box;
  }

  .editor-host :global(.cm-scroller)::-webkit-scrollbar-corner {
    background: transparent;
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
     configured width. The live editor constrains `.cm-content` instead.
     Block + auto margins (not flex centring): WebKit otherwise suppresses the
     scrollbar inside the scroller. */
  .editor-host.source {
    display: block;
  }

  .editor-host.source :global(.cm-editor) {
    width: var(--editor-width);
    max-width: 100%;
    height: 100%;
    margin: 0 auto;
  }
</style>
