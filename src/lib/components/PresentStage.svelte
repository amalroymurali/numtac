<script lang="ts">
  import { untrack } from 'svelte'
  import {
    buildPresent,
    cancelPresentRun,
    loadPresent,
    presentChat,
    presentRun,
    renderPresentFull,
    renderPresentSlide,
    type ChapterEntry,
    type PresentDeck,
    type PresentFullView,
    type PresentRunView,
    type PresentSlidePreview,
  } from '../api'
  import { docs } from '../docs.svelte'
  import { startColumnDrag } from '../drag'
  import { describeError, errorCode } from '../errors'
  import { study } from '../study.svelte'
  import { ui } from '../ui.svelte'
  import PresentConsole from './PresentConsole.svelte'
  import PresentPreview from './PresentPreview.svelte'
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
  let slidePreview = $state<PresentSlidePreview | null>(null)
  let slidePreviewLoading = $state(false)
  let slidePreviewError = $state<string | null>(null)
  let previewSeq = 0
  let buildSeq = 0
  let loadSeq = 0
  let lastSaveEpoch = -1
  let splitEl = $state<HTMLDivElement>()

  let activeRun = $derived(run?.status === 'running')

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
  let slidePreviewUrl = $derived(
    slidePreview && study.previewBaseUrl !== null
      ? `${study.previewBaseUrl}${slidePreview.url}`
      : null,
  )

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

  // The selected slide is a real Quarto render, using the generated master's
  // frontmatter. Debounce rapid clicks; the backend serialises and caches.
  $effect(() => {
    const target = chapter
    const index = typeof selected === 'number' ? selected : null
    if (index === null || !deck) {
      slidePreview = null
      slidePreviewLoading = false
      slidePreviewError = null
      return
    }

    const seq = ++previewSeq
    slidePreviewLoading = true
    slidePreviewError = null
    let timer: ReturnType<typeof setTimeout> | undefined
    timer = setTimeout(() => {
      void (async () => {
        try {
          const result = await renderPresentSlide(target.path, index)
          if (seq !== previewSeq || chapter.path !== target.path) return
          slidePreview = result
        } catch (cause) {
          if (seq === previewSeq && chapter.path === target.path) {
            slidePreview = null
            slidePreviewError = describeError(cause)
          }
        } finally {
          if (seq === previewSeq) slidePreviewLoading = false
        }
      })()
    }, 120)

    return () => {
      if (timer) clearTimeout(timer)
    }
  })

  async function load(target: ChapterEntry): Promise<void> {
    const seq = ++loadSeq
    lastSaveEpoch = -1
    loading = true
    consoleOpen = false
    previewSeq += 1
    slidePreview = null
    slidePreviewLoading = false
    slidePreviewError = null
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

  async function buildDeck(open = true): Promise<void> {
    if (open) consoleOpen = true
    if (building || fullBuilding || loading || activeRun) {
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

  async function renderFull(): Promise<void> {
    consoleOpen = true
    if (fullBuilding || building || activeRun || !deck) return

    const target = chapter
    fullBuilding = true
    fullError = null
    notice = null

    try {
      const result = await renderPresentFull(target.path)
      if (chapter.path !== target.path) return
      full = { url: result.url, builtAtMs: result.builtAtMs }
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
    if (sending || building || fullBuilding || activeRun) return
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
      <ProseStage {chapter} stage="present" />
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
            {#if full}<span class="ready" title="A Reveal.js render exists">●</span>{/if}
          </button>
          <div class="slide-list">
            {#each deck.slides as item, index (item.file)}
              <button
                type="button"
                class="slide-item"
                class:active={selected === index}
                title={item.title}
                onclick={() => select(index)}
              >
                <span class="num">{index + 1}</span>
                <span class="label">{item.title}</span>
              </button>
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
          chapterId={chapter.id}
          {building}
          {fullBuilding}
          {dirty}
          {error}
          {fullError}
          {notice}
          {run}
          {slidePreviewUrl}
          {slidePreviewLoading}
          {slidePreviewError}
          onrebuild={() => void buildDeck()}
          onrenderfull={() => void renderFull()}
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

  .ready {
    margin-left: auto;
    color: var(--ok);
    font-size: 0.55rem;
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
