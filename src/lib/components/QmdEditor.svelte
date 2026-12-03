<script lang="ts">
  import { onMount } from 'svelte'
  import { EditorState } from '@codemirror/state'
  import { EditorView } from '@codemirror/view'
  import { basicSetup } from 'codemirror'
  import { markdown, markdownLanguage } from '@codemirror/lang-markdown'
  import { quartoDecorations, studioTheme } from '../editor/quarto'

  let { text, docKey }: { text: string; docKey: string } = $props()

  let host = $state<HTMLDivElement>()
  let view: EditorView | null = null
  let currentKey = ''
  const scrollPositions = new Map<string, number>()
  const stateCache = new Map<string, EditorState>()

  function extensions() {
    return [
      basicSetup,
      markdown({ base: markdownLanguage }),
      quartoDecorations,
      studioTheme,
      // Phase 1: strictly read-only.
      EditorState.readOnly.of(true),
      EditorView.editable.of(false),
      EditorView.lineWrapping,
    ]
  }

  function onScroll() {
    if (view) scrollPositions.set(currentKey, view.scrollDOM.scrollTop)
  }

  onMount(() => {
    if (!host) return
    currentKey = docKey
    view = new EditorView({ doc: text, extensions: extensions(), parent: host })
    view.scrollDOM.addEventListener('scroll', onScroll, { passive: true })

    return () => {
      view?.scrollDOM.removeEventListener('scroll', onScroll)
      view?.destroy()
      view = null
    }
  })

  // Swapping documents reuses the single EditorView, so the DOM is never
  // rebuilt and each document keeps its own scroll position.
  $effect(() => {
    const nextText = text
    const nextKey = docKey
    if (!view) return
    if (nextKey === currentKey && view.state.doc.toString() === nextText) return

    stateCache.set(currentKey, view.state)
    currentKey = nextKey

    const cached = stateCache.get(nextKey)
    if (cached && cached.doc.toString() === nextText) {
      view.setState(cached)
    } else {
      view.setState(EditorState.create({ doc: nextText, extensions: extensions() }))
    }
    view.scrollDOM.scrollTop = scrollPositions.get(nextKey) ?? 0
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
