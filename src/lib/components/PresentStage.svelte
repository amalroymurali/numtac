<script lang="ts">
  import { onDestroy, onMount, untrack } from 'svelte'
  import {
    buildPresent,
    cancelPresentRun,
    exportPresentPdf,
    loadPresent,
    presentChat,
    presentRun,
    renderPresentFull,
    renderPresentSlide,
    setPresentSlideRender,
    type ChapterEntry,
    type PresentDeck,
    type PresentFullView,
    type PresentRunView,
    type PresentSlide,
  } from '../api'
  import { activity } from '../activity.svelte'
  import { docs } from '../docs.svelte'
  import { describeError, errorCode } from '../errors'
  import { panels } from '../panels.svelte'
  import {
    closeDetachedPresentPreview,
    openDetachedPresentPreview,
    publishPresentState,
    subscribePresentRequests,
    watchDetachedPresentPreview,
    type DetachedPresentState,
  } from '../presentDetach'
  import { study } from '../study.svelte'
  import PresentSource from './PresentSource.svelte'
  import ProseStage from './ProseStage.svelte'

  let { chapter }: { chapter: ChapterEntry } = $props()

  let deck = $state<PresentDeck | null>(null)
  let full = $state<PresentFullView | null>(null)
  let selected = $state<number | 'full'>(0)
  let loading = $state(true)
  let building = $state(false)
  let fullBuilding = $state(false)
  let error = $state<string | null>(null)
  let fullError = $state<string | null>(null)
  let notice = $state<string | null>(null)
  let pendingBuild = $state(false)
  let run = $state<PresentRunView | null>(null)
  let sending = $state(false)
  let renderingSlide = $state(false)
  let slideRenderError = $state<string | null>(null)
  let exportingPdf = $state<string | null>(null)
  let pdfError = $state<string | null>(null)
  let detached = $state(false)
  let detachError = $state<string | null>(null)
  let consoleRequested = $state(false)
  let remoteConsoleOpen = $state(false)
  let buildSeq = 0
  let loadSeq = 0
  let lastSaveEpoch = -1
  let editorTab = $state<'builder' | 'source'>('builder')
  let sourceTarget = $state<{ id: string; nonce: number } | null>(null)
  let sourceNonce = 0

  let activeRun = $derived(run?.status === 'running')
  let busyIndicator = $derived(
    building || fullBuilding || renderingSlide || sending || activeRun,
  )

  $effect(() => {
    if (!busyIndicator) return
    return activity.begin('present')
  })

  let entry = $derived(docs.peek(chapter.id, 'present'))
  let dirty = $derived(entry?.dirty ?? false)
  let slide = $derived(
    typeof selected === 'number' ? (deck?.slides[selected] ?? null) : null,
  )
  let fullUrl = $derived(
    full && study.previewBaseUrl !== null
      ? `${study.previewBaseUrl}${full.url}?t=${full.builtAtMs}`
      : null,
  )
  let slidePreview = $derived(slide?.preview ?? null)
  let slidePreviewUrl = $derived(
    slidePreview && !slidePreview.embedded && study.previewBaseUrl !== null
      ? `${study.previewBaseUrl}${slidePreview.url}${
          slidePreview.url.includes('?') ? '&' : '?'
        }t=${slidePreview.builtAtMs}`
      : null,
  )
  let canRenderFull = $derived(
    Boolean(deck?.slides.some((item) => item.render)),
  )
  let enabledCount = $derived(
    deck?.slides.filter((item) => item.render).length ?? 0,
  )
  let detachedDeck = $derived(deck ? $state.snapshot(deck) : null)
  let detachedRun = $derived(run ? $state.snapshot(run) : null)
  let detachedState = $derived<DetachedPresentState>({
    chapterId: chapter.id,
    chapterPath: chapter.path,
    chapterTitle: chapter.title ?? chapter.id,
    selected,
    deck: detachedDeck,
    fullUrl,
    fullStale: full?.stale ?? false,
    fullExists: full !== null,
    slidePreviewUrl,
    loading,
    building,
    fullBuilding,
    renderingSlide,
    exportingPdf,
    dirty,
    error,
    fullError,
    notice,
    slideRenderError,
    pdfError,
    run: detachedRun,
    canRenderFull,
    enabledCount,
    consoleRequested,
  })

  $effect(() => {
    if (!detached) return
    void publishPresentState(detachedState)
  })

  $effect(() => {
    if (!detached) return
    return watchDetachedPresentPreview(() => {
      detached = false
      remoteConsoleOpen = false
      consoleRequested = false
    })
  })

  onMount(() => {
    let disposed = false
    let offRequests: (() => void) | null = null
    void subscribePresentRequests((message) => {
      if (disposed) return
      if (message.type === 'ready') {
        detached = true
        detachError = null
        void publishPresentState(detachedState)
        return
      }
      if (!detached) return
      switch (message.type) {
        case 'closed':
          detached = false
          remoteConsoleOpen = false
          consoleRequested = false
          break
        case 'select': {
          const value = message.selected
          if (value === 'full') {
            select('full')
          } else if (
            Number.isInteger(value) &&
            value >= 0 &&
            value < (deck?.slides.length ?? 0)
          ) {
            select(value)
          }
          break
        }
        case 'toggleRender': {
          const item = deck?.slides.find((candidate) => candidate.file === message.file)
          if (item) void toggleRender(item)
          break
        }
        case 'openSource': {
          const item = deck?.slides.find((candidate) => candidate.file === message.file)
          if (item) openSlideSource(item)
          break
        }
        case 'build':
        case 'rebuild':
          void buildDeck()
          break
        case 'renderSlide':
          void renderSlide()
          break
        case 'renderFull':
          void renderFull()
          break
        case 'exportPdf':
          void exportPdf(message.which)
          break
        case 'cancelRun':
          void cancelRun()
          break
        case 'chat':
          void sendMessage(message.message)
          break
        case 'console':
          remoteConsoleOpen = message.open
          if (message.open) void refreshRun()
          break
        case 'consoleAck':
          consoleRequested = false
          break
      }
    })
      .then((off) => {
        if (disposed) off()
        else offRequests = off
      })
      .catch(() => {
        // The preview window is optional; a missing event bridge is not fatal.
      })
    return () => {
      disposed = true
      offRequests?.()
      offRequests = null
    }
  })

  onDestroy(() => {
    if (detached) void closeDetachedPresentPreview()
  })

  $effect(() => {
    const target = chapter
    untrack(() => {
      void load(target)
    })
  })

  // A successful save bumps `saveEpoch`, whether it came from the panel button
  // or the global ⌘S handler. Rebuild the deck from the saved file.
  $effect(() => {
    const epoch = entry?.saveEpoch ?? 0
    if (lastSaveEpoch === -1) {
      lastSaveEpoch = epoch
      return
    }
    if (epoch === lastSaveEpoch) return
    lastSaveEpoch = epoch
    if (epoch > 0) {
      untrack(() => {
        void buildDeck(false)
      })
    }
  })

  // The backend keeps the live run in memory. Poll it while the preview
  // console is open or a run is active, so phases, reasoning and tool calls
  // arrive without a Tauri event channel.
  $effect(() => {
    const target = chapter
    const active = remoteConsoleOpen || building || fullBuilding || activeRun
    if (!active) return
    let stopped = false
    const poll = async () => {
      try {
        const next = await presentRun(target.path)
        if (!stopped && chapter.path === target.path) run = next
      } catch {
        // Polling is best-effort; the command that started the run reports
        // the real error.
      }
    }
    void poll()
    const timer = setInterval(poll, 350)
    return () => {
      stopped = true
      clearInterval(timer)
    }
  })

  async function load(target: ChapterEntry): Promise<void> {
    const seq = ++loadSeq
    lastSaveEpoch = -1
    loading = true
    remoteConsoleOpen = false
    consoleRequested = false
    renderingSlide = false
    slideRenderError = null
    deck = null
    full = null
    run = null
    selected = 0
    error = null
    fullError = null
    notice = null
    try {
      const next = await loadPresent(target.path)
      if (seq !== loadSeq) return
      deck = next
      full = next?.full ?? null
      selected = 0
      void refreshRun(target)
    } catch (cause) {
      if (seq !== loadSeq) return
      deck = null
      full = null
      error = describeError(cause)
    } finally {
      if (seq === loadSeq) {
        loading = false
        if (pendingBuild) {
          pendingBuild = false
          void buildDeck(false)
        }
      }
    }
  }

  async function refreshRun(target: ChapterEntry = chapter): Promise<void> {
    try {
      const next = await presentRun(target.path)
      if (chapter.path === target.path) run = next
    } catch {
      // Best-effort: the run view is a convenience, not the source of truth.
    }
  }

  async function openPreview(): Promise<void> {
    detachError = null
    const opened = await openDetachedPresentPreview((message) => {
      detachError = message
    })
    if (opened) {
      detached = true
    } else {
      consoleRequested = false
      if (!detachError) detachError = 'Could not open the preview window.'
    }
  }

  $effect(() => {
    if (loading) return
    if (panels.take('present')) {
      consoleRequested = true
      void openPreview()
    }
  })

  async function buildDeck(open = true): Promise<void> {
    if (open) consoleRequested = true
    if (building || fullBuilding || loading || activeRun || renderingSlide) {
      pendingBuild = true
      return
    }

    const target = chapter
    building = true
    pendingBuild = false
    error = null
    notice = null
    const seq = ++buildSeq

    try {
      const result = await buildPresent(target.path)
      if (seq !== buildSeq || chapter.path !== target.path) return
      deck = result.deck
      full = result.deck.full
      selected = 0
      const count = result.deck.slides.length
      notice = `Deck built: ${count} slide${count === 1 ? '' : 's'}.`
    } catch (cause) {
      if (seq === buildSeq && chapter.path === target.path) {
        if (errorCode(cause) === 'cancelled') {
          notice = 'Build cancelled.'
          error = null
        } else {
          error = describeError(cause)
        }
      }
    } finally {
      if (seq === buildSeq) {
        building = false
        void refreshRun(target)
        if (pendingBuild) {
          pendingBuild = false
          void buildDeck(false)
        }
      }
    }
  }

  async function exportPdf(which: 'full' | number): Promise<void> {
    if (!deck || exportingPdf !== null) return
    const base = study.previewBaseUrl ?? ''
    const target = chapter
    const item = which === 'full' ? null : (deck.slides[which] ?? null)
    if (which !== 'full' && !item) return
    exportingPdf = which === 'full' ? 'full' : (item?.file ?? 'slide')
    pdfError = null
    notice = null
    try {
      const path = await exportPresentPdf(
        target.path,
        item?.file ?? null,
        base,
      )
      if (chapter.path !== target.path) return
      notice = `PDF written: ${path}`
    } catch (cause) {
      if (chapter.path === target.path) pdfError = describeError(cause)
    } finally {
      exportingPdf = null
    }
  }

  async function renderFull(): Promise<void> {
    consoleRequested = true
    if (fullBuilding || building || activeRun || renderingSlide || !deck) return
    if (!canRenderFull) {
      error = 'Enable at least one slide before Render-Full.'
      return
    }

    const target = chapter
    fullBuilding = true
    fullError = null
    notice = null

    try {
      const result = await renderPresentFull(target.path)
      if (chapter.path !== target.path) return
      full = {
        url: result.url,
        builtAtMs: result.builtAtMs,
        stale: false,
      }
      selected = 'full'
      notice = result.warning
        ? `Full deck rendered. ${result.warning}`
        : 'Full deck rendered.'

      // The master check may have reordered the slides; reload the manifest so
      // the slide list matches the deck that was just rendered.
      try {
        const refreshed = await loadPresent(target.path)
        if (chapter.path === target.path && refreshed) {
          deck = refreshed
          full = refreshed.full ?? full
        }
      } catch {
        // The render succeeded; a stale list is better than a false error.
      }
    } catch (cause) {
      if (chapter.path === target.path) {
        if (errorCode(cause) === 'cancelled') {
          notice = 'Render cancelled.'
          fullError = null
        } else {
          fullError = describeError(cause)
        }
      }
    } finally {
      fullBuilding = false
      void refreshRun(target)
      if (pendingBuild) {
        pendingBuild = false
        void buildDeck(false)
      }
    }
  }

  async function cancelRun(): Promise<void> {
    const target = chapter
    try {
      const stopped = await cancelPresentRun(target.path)
      if (chapter.path !== target.path) return
      if (stopped) {
        pendingBuild = false
        notice = 'Stopping…'
        error = null
        fullError = null
      }
    } catch (cause) {
      if (chapter.path === target.path) error = describeError(cause)
    } finally {
      void refreshRun(target)
      if (pendingBuild) {
        pendingBuild = false
        void buildDeck(false)
      }
    }
  }

  async function sendMessage(text: string): Promise<void> {
    if (sending || building || fullBuilding || activeRun || renderingSlide) return
    const target = chapter
    sending = true
    error = null
    fullError = null
    notice = null

    try {
      const result = await presentChat(target.path, text)
      if (chapter.path !== target.path) return
      if (result.deck) {
        deck = result.deck
        full = result.deck.full
        selected = 0
        notice = 'Deck updated from the conversation.'
      } else {
        notice = 'Reply received.'
      }
      if (result.warning) notice = result.warning
    } catch (cause) {
      if (chapter.path === target.path) {
        if (errorCode(cause) === 'cancelled') {
          notice = 'Chat cancelled.'
          error = null
        } else {
          error = describeError(cause)
        }
      }
    } finally {
      sending = false
      void refreshRun(target)
      if (pendingBuild) {
        pendingBuild = false
        void buildDeck(false)
      }
    }
  }

  function select(value: number | 'full'): void {
    selected = value
    fullError = null
    slideRenderError = null
    if (editorTab === 'source' && typeof value === 'number') {
      const item = deck?.slides[value]
      if (item) openSlideSource(item)
    }
  }

  function openSlideSource(item: PresentSlide): void {
    editorTab = 'source'
    sourceTarget = { id: `slide:${item.file}`, nonce: ++sourceNonce }
  }

  // Rendering a slide is explicit: selecting one only opens the last render,
  // because Quarto on a heavy slide should never run just from a click.
  async function renderSlide(): Promise<void> {
    if (
      typeof selected !== 'number' ||
      !deck ||
      renderingSlide ||
      building ||
      fullBuilding ||
      activeRun
    ) {
      return
    }

    const target = chapter
    const index = selected
    const item = deck.slides[index]
    if (!item) return

    renderingSlide = true
    slideRenderError = null
    try {
      const result = await renderPresentSlide(target.path, index)
      if (chapter.path !== target.path) return
      const current = deck
      if (!current || current.slides[index]?.file !== item.file) return
      deck = {
        ...current,
        slides: current.slides.map((slideItem, slideIndex) =>
          slideIndex === index
            ? {
                ...slideItem,
                preview: {
                  url: result.url,
                  builtAtMs: result.builtAtMs,
                  stale: false,
                  embedded: result.embedded,
                },
              }
            : slideItem,
        ),
      }
    } catch (cause) {
      if (chapter.path === target.path) {
        slideRenderError = describeError(cause)
      }
    } finally {
      renderingSlide = false
    }
  }

  async function toggleRender(item: PresentSlide): Promise<void> {
    if (!deck || building || fullBuilding || activeRun || renderingSlide) return
    const target = chapter
    try {
      const next = await setPresentSlideRender(
        target.path,
        item.file,
        !item.render,
      )
      if (chapter.path === target.path) {
        deck = next
        full = next.full ?? full
      }
    } catch (cause) {
      if (chapter.path === target.path) error = describeError(cause)
    }
  }
</script>

<div class="present">
  <div class="pane editor">
    <div class="pane-tabs" role="tablist" aria-label="Present editor source">
      <button
        type="button"
        role="tab"
        class="pane-tab"
        class:active={editorTab === 'builder'}
        aria-selected={editorTab === 'builder'}
        title="The scientist's present.qmd (content and layout intent)"
        onclick={() => (editorTab = 'builder')}
      >Builder</button>
      <button
        type="button"
        role="tab"
        class="pane-tab"
        class:active={editorTab === 'source'}
        aria-selected={editorTab === 'source'}
        title="The generated presentation qmd, title slide and slide qmds"
        onclick={() => (editorTab = 'source')}
      >Source</button>
      <span class="tab-spacer"></span>
      <span class="tab-hint">{editorTab === 'builder'
          ? 'present.qmd · instruct'
          : 'present-master.qmd · generated'}</span>
      <button
        type="button"
        class="preview-open"
        class:active={detached}
        title={detached
          ? 'Focus the slides and Present Preview window'
          : 'Open the slides tree and Present Preview in a separate window'}
        onclick={() => void openPreview()}
      >Preview</button>
    </div>

    {#if detachError}
      <div class="banner error" role="alert">{detachError}</div>
    {:else if !detached && error}
      <div class="banner error" role="alert">{error}</div>
    {:else if !detached && fullError}
      <div class="banner error" role="alert">{fullError}</div>
    {:else if !detached && notice}
      <div class="banner ok" role="status">{notice}</div>
    {/if}

    <div class="pane-body">
      {#if editorTab === 'builder'}
        <ProseStage {chapter} stage="present" />
      {:else}
        <PresentSource
          {chapter}
          {deck}
          target={sourceTarget}
          onupdated={(next) => {
            deck = next
            full = next.full ?? full
          }}
          onnotice={(message) => {
            notice = message
            error = null
          }}
        />
      {/if}
    </div>
  </div>
</div>

<style>
  .present {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg);
  }

  .pane {
    min-height: 0;
    min-width: 0;
  }

  .pane.editor {
    flex: 1;
    display: flex;
    flex-direction: column;
    background: var(--panel-alt);
    overflow: hidden;
  }

  .pane-tabs {
    flex: none;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.25rem;
    padding: 0.22rem 0.45rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel);
    font-size: 0.72rem;
  }

  .pane-tab {
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    color: var(--muted);
    font: inherit;
    padding: 0.18rem 0.55rem;
    cursor: pointer;
  }

  .pane-tab:hover {
    color: var(--text);
  }

  .pane-tab.active {
    color: var(--text);
    background: var(--accent-soft, rgba(80, 140, 255, 0.14));
    border-color: var(--accent, #4b7bec);
    font-weight: 600;
  }

  .tab-spacer {
    flex: 1;
  }

  .tab-hint {
    color: var(--muted);
    font-size: 0.66rem;
    font-family: var(--mono, ui-monospace, monospace);
  }

  .preview-open {
    margin-left: 0.35rem;
    font: inherit;
    font-size: 0.7rem;
    font-weight: 500;
    color: var(--text);
    background: var(--panel-alt);
    border: 1px solid var(--accent, #4b7bec);
    border-radius: 5px;
    padding: 0.16rem 0.62rem;
    cursor: pointer;
    white-space: nowrap;
  }

  .preview-open:hover {
    background: var(--hover);
  }

  .preview-open.active {
    background: color-mix(in srgb, var(--accent, #4b7bec) 20%, var(--panel));
    color: var(--text);
  }

  .pane-body {
    flex: 1;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  .banner {
    padding: 0.3rem 0.7rem;
    font-size: 0.72rem;
    border-bottom: 1px solid var(--border);
    flex: none;
  }

  .banner.ok {
    color: var(--ok);
    background: color-mix(in srgb, var(--ok) 10%, var(--panel));
  }

  .banner.error {
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 10%, var(--panel));
  }
</style>
