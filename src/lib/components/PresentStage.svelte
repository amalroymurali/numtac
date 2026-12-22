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
  import { startColumnDrag } from '../drag'
  import { describeError, errorCode } from '../errors'
  import { panels } from '../panels.svelte'
  import {
    closeDetachedPresentPreview,
    focusDetachedPresentPreview,
    openDetachedPresentPreview,
    publishPresentState,
    subscribePresentRequests,
    watchDetachedPresentPreview,
    type DetachedPresentState,
  } from '../presentDetach'
  import { study } from '../study.svelte'
  import { ui } from '../ui.svelte'
  import PresentConsole from './PresentConsole.svelte'
  import PresentPreview from './PresentPreview.svelte'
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
  let consoleOpen = $state(false)
  let run = $state<PresentRunView | null>(null)
  let sending = $state(false)
  let renderingSlide = $state(false)
  let slideRenderError = $state<string | null>(null)
  let exportingPdf = $state<string | null>(null)
  let pdfError = $state<string | null>(null)
  let detached = $state(false)
  let detachError = $state<string | null>(null)
  let buildSeq = 0
  let loadSeq = 0
  let lastSaveEpoch = -1
  let splitEl = $state<HTMLDivElement>()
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
  // A fresh full deck already contains every enabled slide. The isolated
  // per-slide preview may be older, but the slide itself has been rendered.
  let fullFresh = $derived(full !== null && !full.stale)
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
  let detachedBusy = $derived(
    building
      ? 'building…'
      : fullBuilding
        ? 'rendering…'
        : renderingSlide
          ? 'rendering slide…'
          : null,
  )
  let detachedState = $derived<DetachedPresentState>({
    chapterPath: chapter.path,
    chapterTitle: chapter.title ?? chapter.id,
    deckTitle: deck?.title ?? '',
    selected,
    slides: (deck?.slides ?? []).map((item) => ({
      title: item.title,
      file: item.file,
    })),
    hasDeck: Boolean(deck),
    fullUrl,
    fullStale: full?.stale ?? false,
    slidePreviewUrl,
    slidePreviewStale: slidePreview?.stale ?? false,
    slideEmbedded: slidePreview?.embedded ?? false,
    busy: detachedBusy,
    dirty,
  })

  $effect(() => {
    if (!detached) return
    void publishPresentState(detachedState)
  })

  $effect(() => {
    if (!detached) return
    return watchDetachedPresentPreview(() => {
      detached = false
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
      if (message.type === 'select') {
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
      } else if (message.type === 'closed') {
        detached = false
      }
    })
      .then((off) => {
        if (disposed) off()
        else offRequests = off
      })
      .catch(() => {
        // The detached window is optional; a missing event bridge is not fatal.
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

  // The backend keeps the live run in memory. Poll it while the console is
  // open or a run is active, so phases, reasoning and tool calls arrive
  // without a Tauri event channel.
  $effect(() => {
    const target = chapter
    const active = consoleOpen || building || fullBuilding || activeRun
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
    consoleOpen = false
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

  function openConsole(): void {
    consoleOpen = true
    void refreshRun()
  }

  $effect(() => {
    if (loading) return
    if (panels.take('present')) openConsole()
  })

  async function buildDeck(open = true): Promise<void> {
    if (open) consoleOpen = true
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
    consoleOpen = true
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

  async function detachPreview(): Promise<void> {
    detachError = null
    const opened = await openDetachedPresentPreview((message) => {
      detachError = message
    })
    if (opened) detached = true
  }

  async function reattachPreview(): Promise<void> {
    detachError = null
    detached = false
    await closeDetachedPresentPreview()
  }

  async function focusDetached(): Promise<void> {
    detachError = null
    const focused = await focusDetachedPresentPreview()
    if (!focused) {
      detachError =
        'The detached preview window is not open. Bring the preview back and detach it again.'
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
      if (chapter.path === target.path) deck = next
    } catch (cause) {
      if (chapter.path === target.path) error = describeError(cause)
    }
  }

  function startSplitDrag(event: PointerEvent): void {
    const rect = splitEl?.getBoundingClientRect()
    if (!rect) return
    startColumnDrag(event, (clientX) => {
      ui.setSplitRatio((clientX - rect.left) / rect.width)
    })
  }

  function onSplitKey(event: KeyboardEvent): void {
    if (event.key === 'ArrowLeft') {
      event.preventDefault()
      ui.setSplitRatio(ui.splitRatio - 0.02)
    } else if (event.key === 'ArrowRight') {
      event.preventDefault()
      ui.setSplitRatio(ui.splitRatio + 0.02)
    }
  }
</script>

<div class="present">
  <div
    class="workspace"
    bind:this={splitEl}
    style="grid-template-columns: {ui.splitRatio * 100}% 6px minmax(0, 1fr)"
  >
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
      </div>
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

    <!-- A splitter is an interactive separator; the ARIA pattern needs both. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      class="gutter"
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize the present editor and preview"
      tabindex="0"
      title="Drag to resize · double-click to reset"
      onpointerdown={startSplitDrag}
      ondblclick={() => ui.resetSplit()}
      onkeydown={onSplitKey}
    ></div>

    <div class="pane preview">
      <aside class="slides" aria-label="Presentation slides">
        <header class="side-head">
          <span>Slides</span>
          <span class="count">{deck?.slides.length ?? 0}</span>
        </header>
        <p
          class="side-note"
          title="Every slide file is a complete Quarto document with the deck template; the isolated preview is the slide as it appears in the full deck."
        >One presentation qmd; each slide view is its extracted section.</p>

        {#if loading}
          <p class="side-state">Loading…</p>
        {:else if deck}
          <button
            type="button"
            class="slide-item full"
            class:active={selected === 'full'}
            onclick={() => select('full')}
          >
            <span class="glyph" aria-hidden="true">▣</span>
            <span class="label">Full deck</span>
            {#if enabledCount !== deck.slides.length}
              <span
                class="subset"
                title="{enabledCount} of {deck.slides.length} slides enabled for Render-Full"
              >{enabledCount}/{deck.slides.length}</span>
            {/if}
            {#if full}
              <span
                class="mark"
                class:latest={!full.stale}
                class:stale={full.stale}
                title={full.stale
                  ? 'The rendered deck does not match the current selection'
                  : 'The full deck render is current'}
              ></span>
            {/if}
          </button>
          <div class="slide-list">
            {#each deck.slides as item, index (item.file)}
              {@const inFullDeck = fullFresh && item.render}
              {@const previewStale = item.preview?.stale ?? false}
              {@const rendered = inFullDeck || item.preview !== null}
              {@const current = inFullDeck || (item.preview !== null && !previewStale)}
              <div class="slide-row" class:active={selected === index}>
                <button
                  type="button"
                  class="slide-item pick"
                  title={item.title}
                  onclick={() => select(index)}
                >
                  <span class="num">{index + 1}</span>
                  <span class="label">{item.title}</span>
                  {#if rendered}
                    <span
                      class="mark"
                      class:latest={current}
                      class:stale={!current}
                      title={current
                        ? inFullDeck
                          ? previewStale
                            ? 'Rendered in the current full deck; the per-slide preview is older'
                            : 'Rendered in the current full deck'
                          : 'Rendered and current'
                        : 'Rendered before the last deck change; render again to refresh'}
                    ></span>
                  {:else}
                    <span class="mark none" title="Not rendered yet"></span>
                  {/if}
                </button>
                <button
                  type="button"
                  class="source-btn"
                  title="Open this slide's qmd source"
                  aria-label={`Open ${item.title} qmd source`}
                  onclick={() => openSlideSource(item)}
                >&lt;/&gt;</button>
                <button
                  type="button"
                  class="include"
                  class:on={item.render}
                  disabled={building || fullBuilding || activeRun || renderingSlide}
                  role="switch"
                  aria-checked={item.render}
                  aria-label={item.render
                    ? `Exclude ${item.title} from Render-Full`
                    : `Include ${item.title} in Render-Full`}
                  title={item.render
                    ? 'Included in Render-Full — click to exclude'
                    : 'Excluded from Render-Full — click to include'}
                  onclick={() => void toggleRender(item)}
                >{item.render ? '✓' : ''}</button>
              </div>
            {/each}
          </div>
        {:else}
          <p class="side-state">
            No deck yet. Save <code>present.qmd</code> or press Build deck.
          </p>
        {/if}

        <footer class="side-foot">
          <button
            type="button"
            class="build"
            disabled={building || loading || activeRun}
            onclick={() => void buildDeck()}
          >{building ? 'Building…' : 'Build deck'}</button>
          <button
            type="button"
            class="console"
            title="Open the live build console"
            onclick={openConsole}
          >Console</button>
          {#if activeRun}
            <button
              type="button"
              class="stop"
              title="Stop the active run"
              onclick={() => void cancelRun()}
            >Stop</button>
          {/if}
          {#if dirty}<span class="stale">unsaved</span>{/if}
        </footer>
      </aside>

      <div class="preview-body">
        <PresentPreview
          {deck}
          {slide}
          {selected}
          {fullUrl}
          fullStale={full?.stale ?? false}
          {building}
          {fullBuilding}
          {dirty}
          {error}
          {fullError}
          {notice}
          {run}
          {slidePreview}
          {slidePreviewUrl}
          {renderingSlide}
          {slideRenderError}
          {exportingPdf}
          {pdfError}
          {detachError}
          {canRenderFull}
          {detached}
          onrebuild={() => void buildDeck()}
          onrenderfull={() => void renderFull()}
          onsliderender={() => void renderSlide()}
          ondetach={() => void detachPreview()}
          onreattach={() => void reattachPreview()}
          onfocusdetached={() => void focusDetached()}
          onexportpdf={(which) => void exportPdf(which)}
          onopenconsole={openConsole}
          oncancel={() => void cancelRun()}
        />
      </div>
    </div>
  </div>

  <PresentConsole
    bind:open={consoleOpen}
    {chapter}
    {run}
    {building}
    {fullBuilding}
    {dirty}
    hasDeck={Boolean(deck)}
    onbuild={() => void buildDeck()}
    onrenderfull={() => void renderFull()}
    oncancel={() => void cancelRun()}
    onsend={sendMessage}
  />
</div>

<style>
  .present {
    flex: 1;
    min-height: 0;
    display: flex;
    background: var(--bg);
  }

  .slides {
    width: 200px;
    flex: none;
    min-height: 0;
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--border);
    background: var(--panel);
  }

  .side-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.4rem;
    padding: 0.32rem 0.6rem;
    border-bottom: 1px solid var(--border);
    font-size: 0.68rem;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
    flex: none;
  }

  .count {
    font-variant-numeric: tabular-nums;
    font-weight: 500;
    letter-spacing: 0;
  }

  .slide-list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0.25rem;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .slide-item {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    width: 100%;
    min-width: 0;
    padding: 0.32rem 0.4rem;
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    color: var(--text);
    font: inherit;
    font-size: 0.74rem;
    text-align: left;
    cursor: pointer;
  }

  .slide-item:hover {
    background: var(--hover);
  }

  .slide-item.active {
    background: var(--selected);
    border-color: var(--border-strong);
  }

  .slide-row {
    display: flex;
    align-items: center;
    gap: 2px;
    border-radius: 5px;
  }

  .slide-row:hover {
    background: var(--hover);
  }

  .slide-row.active {
    background: var(--selected);
  }

  .slide-row .slide-item.pick {
    flex: 1;
    width: auto;
    min-width: 0;
    background: none;
    border-color: transparent;
  }

  .slide-row .slide-item.pick:hover {
    background: none;
  }

  .source-btn {
    flex: none;
    padding: 0.08rem 0.25rem;
    font: inherit;
    font-size: 0.58rem;
    color: var(--muted);
    background: none;
    border: 1px solid transparent;
    border-radius: 4px;
    cursor: pointer;
  }

  .source-btn:hover {
    color: var(--text);
    border-color: var(--border);
  }

  .include {
    flex: none;
    width: 1.15rem;
    height: 1.15rem;
    margin-right: 0.2rem;
    display: grid;
    place-items: center;
    padding: 0;
    font: inherit;
    font-size: 0.62rem;
    line-height: 1;
    color: transparent;
    background: none;
    border: 1px solid var(--border-strong);
    border-radius: 4px;
    cursor: pointer;
  }

  .include.on {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 45%, var(--border-strong));
    background: color-mix(in srgb, var(--ok) 10%, transparent);
  }

  .include:hover:not(:disabled) {
    border-color: var(--accent);
  }

  .include:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .slide-item.full {
    margin: 0.25rem 0.25rem 0;
    width: calc(100% - 0.5rem);
    color: var(--muted);
  }

  .glyph {
    color: var(--accent);
    font-size: 0.85em;
  }

  .num {
    flex: none;
    width: 1.2rem;
    font-family: var(--mono);
    font-size: 0.66rem;
    color: var(--muted);
    text-align: right;
  }

  .label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mark {
    flex: none;
    width: 0.42rem;
    height: 0.42rem;
    margin-left: auto;
    border-radius: 50%;
    background: var(--border-strong);
  }

  .mark.latest {
    background: var(--ok);
  }

  .mark.stale {
    background: var(--warn);
  }

  .mark.none {
    background: none;
    border: 1px solid var(--border-strong);
  }

  .subset {
    margin-left: auto;
    font-size: 0.62rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .side-note {
    margin: 0;
    padding: 0.35rem 0.6rem 0.4rem;
    border-bottom: 1px solid var(--border);
    font-size: 0.66rem;
    line-height: 1.35;
    color: var(--muted);
  }

  .side-state {
    margin: 0;
    padding: 0.7rem 0.6rem;
    font-size: 0.72rem;
    line-height: 1.45;
    color: var(--muted);
  }

  .side-state code {
    font-family: var(--mono);
    font-size: 0.9em;
  }

  .side-foot {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.35rem;
    padding: 0.4rem;
    border-top: 1px solid var(--border);
    flex: none;
  }

  .build {
    flex: 1;
    font: inherit;
    font-size: 0.7rem;
    color: var(--text);
    background: var(--panel-alt);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.2rem 0.5rem;
    cursor: pointer;
  }

  .build:hover:not(:disabled) {
    background: var(--hover);
  }

  .build:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .console,
  .stop {
    font: inherit;
    font-size: 0.66rem;
    border-radius: 5px;
    padding: 0.2rem 0.45rem;
    cursor: pointer;
  }

  .console {
    color: var(--muted);
    background: none;
    border: 1px solid var(--border-strong);
  }

  .console:hover {
    color: var(--text);
    background: var(--hover);
  }

  .stop {
    flex: 1 1 100%;
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 10%, var(--panel));
    border: 1px solid color-mix(in srgb, var(--danger) 40%, var(--border));
  }

  .stop:hover {
    background: color-mix(in srgb, var(--danger) 18%, var(--panel));
  }

  .stale {
    font-size: 0.62rem;
    color: var(--warn);
    white-space: nowrap;
  }

  .workspace {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: grid;
  }

  .pane {
    min-height: 0;
    min-width: 0;
  }

  .pane.editor {
    display: flex;
    flex-direction: column;
    background: var(--panel-alt);
    overflow: hidden;
  }

  .pane-tabs {
    flex: none;
    display: flex;
    align-items: center;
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

  .pane-body {
    flex: 1;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  .pane.preview {
    display: flex;
    flex-direction: row;
    overflow: hidden;
  }

  .preview-body {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .gutter {
    position: relative;
    min-height: 0;
    background: var(--panel);
    cursor: col-resize;
    touch-action: none;
  }

  .gutter::before {
    content: '';
    position: absolute;
    top: 0;
    bottom: 0;
    left: 50%;
    width: 1px;
    transform: translateX(-50%);
    background: var(--border);
  }

  .gutter:hover::before,
  .gutter:focus-visible::before {
    width: 2px;
    background: var(--accent);
  }

  .gutter:focus-visible {
    outline: none;
  }
</style>
