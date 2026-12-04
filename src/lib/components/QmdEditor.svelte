<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { EditorState } from '@codemirror/state'
  import { EditorView } from '@codemirror/view'
  import { basicSetup } from 'codemirror'
  import { markdown, markdownLanguage } from '@codemirror/lang-markdown'
  import { editorBridge } from '../editor/bridge'
  import { editorCache } from '../editor/cache'
  import { quartoDecorations, studioTheme } from '../editor/quarto'

  let {
    text,
    docKey,
    revision,
    onChange,
  }: {
    text: string
    docKey: string
    /** Bumped when the buffer is replaced from disk; not on user edits. */
    revision: number
    onChange?: (text: string) => void
  } = $props()

  let host = $state<HTMLDivElement>()
  let view: EditorView | null = null
  let appliedKey = ''
  let appliedRevision = -1

  $effect(() => {
    editorBridge.setHandler(onChange)
  })

  function extensions() {
    return [
      basicSetup,
      markdown({ base: markdownLanguage }),
      quartoDecorations,
      studioTheme,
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

    return () => {
      if (view) editorCache.rememberState(appliedKey, view.state)
      view?.scrollDOM.removeEventListener('scroll', onScroll)
      view?.destroy()
      view = null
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

<div class="editor-host" bind:this={host}></div>

<style>
  .editor-host {
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }

  .editor-host :global(.cm-editor) {
    height: 100%;
  }
</style>
