<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { Compartment, EditorState } from '@codemirror/state'
  import { EditorView, keymap } from '@codemirror/view'
  import { basicSetup } from 'codemirror'
  import { markdown, markdownLanguage } from '@codemirror/lang-markdown'
  import { editorBridge } from '../editor/bridge'
  import { editorCache } from '../editor/cache'
  import type { EditorHandle } from '../editor/handle'
  import { livePreview, livePreviewTheme } from '../editor/livePreview'
  import { quartoDecorations, studioTheme } from '../editor/quarto'

  let {
    text,
    docKey,
    revision,
    onChange,
    mode = 'source',
    onAgentKey,
    handle = $bindable(null),
  }: {
    text: string
    docKey: string
    /** Bumped when the buffer is replaced from disk; not on user edits. */
    revision: number
    onChange?: (text: string) => void
    /** `live` hides markdown syntax away from the cursor and styles the result. */
    mode?: 'source' | 'live'
    /** ⌘⏎ inside the editor. */
    onAgentKey?: () => void
    handle?: EditorHandle | null
  } = $props()

  let host = $state<HTMLDivElement>()
  let view: EditorView | null = null
  let appliedKey = ''
  let appliedRevision = -1
  const readOnly = new Compartment()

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
      ]),
      EditorView.lineWrapping,
      EditorView.updateListener.of((update) => {
        if (update.docChanged) editorBridge.notify(update.state.doc.toString())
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
  })
</script>

<div class="editor-host" class:live={mode === 'live'} bind:this={host}></div>

<style>
  .editor-host {
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }

  .editor-host :global(.cm-editor) {
    height: 100%;
  }

  .editor-host.live {
    background: var(--bg);
  }
</style>
