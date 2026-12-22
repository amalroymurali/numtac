<script lang="ts">
  import type {
    PresentDeck,
    PresentRunView,
    PresentSlide,
    PresentSlideView,
  } from '../api'

  let {
    deck,
    slide,
    selected,
    fullUrl,
    fullStale,
    building,
    fullBuilding,
    dirty,
    error,
    fullError,
    notice,
    run,
    slidePreview,
    slidePreviewUrl,
    renderingSlide,
    slideRenderError,
    exportingPdf,
    pdfError,
    detachError,
    canRenderFull,
    detached,
    onrebuild,
    onrenderfull,
    onsliderender,
    ondetach,
    onreattach,
    onfocusdetached,
    onexportpdf,
    onopenconsole,
    oncancel,
  }: {
    deck: PresentDeck | null
    slide: PresentSlide | null
    selected: number | 'full'
    fullUrl: string | null
    fullStale: boolean
    building: boolean
    fullBuilding: boolean
    dirty: boolean
    error: string | null
    fullError: string | null
    notice: string | null
    run: PresentRunView | null
    slidePreview: PresentSlideView | null
    slidePreviewUrl: string | null
    renderingSlide: boolean
    slideRenderError: string | null
    exportingPdf: string | null
    pdfError: string | null
    detachError: string | null
    canRenderFull: boolean
    detached: boolean
    onrebuild: () => void
    onrenderfull: () => void
    onsliderender: () => void
    ondetach: () => void
    onreattach: () => void
    onfocusdetached: () => void
    onexportpdf: (which: 'full' | number) => void
    onopenconsole: () => void
    oncancel: () => void
  } = $props()

  let showSource = $state(false)
  let running = $derived(run?.status === 'running')
  let previewEl = $state<HTMLDivElement>()
  let isFullscreen = $state(false)
  let maximized = $state(false)

  let canFullscreen = $derived(
    !showSource && Boolean(fullUrl || slidePreviewUrl),
  )
  let fullscreen = $derived(isFullscreen || maximized)

  // The Full deck row is the presentation surface. An individual slide always
  // opens its isolated preview, so Render slide stays available even after a
  // Render-Full; the deck is never used to hide the per-slide render.
  let showingFull = $derived(
    !showSource && selected === 'full' && fullUrl !== null && !fullStale,
  )

  $effect(() => {
    const sync = () => {
      isFullscreen =
        previewEl !== undefined && document.fullscreenElement === previewEl
    }
    document.addEventListener('fullscreenchange', sync)
    return () => document.removeEventListener('fullscreenchange', sync)
  })

  function focusDeck(): void {
    const frame = previewEl?.querySelector('iframe')
    frame?.focus()
  }

  async function toggleFullscreen(): Promise<void> {
    if (fullscreen) {
      maximized = false
      isFullscreen = false
      if (document.fullscreenElement) {
        await document.exitFullscreen().catch(() => {})
      }
      return
    }
    if (!previewEl) return
    try {
      await previewEl.requestFullscreen()
      focusDeck()
    } catch {
      // Some webviews refuse element fullscreen; fill the window instead.
      maximized = true
      focusDeck()
    }
  }

  let position = $derived(
    selected === 'full'
      ? 'Full deck'
      : deck && typeof selected === 'number'
        ? `Slide ${selected + 1} of ${deck.slides.length}`
        : 'No deck',
  )

  let source = $derived(
    selected === 'full' ? (deck?.master ?? '') : (slide?.qmd ?? ''),
  )

  function formatDuration(ms: number): string {
    if (ms < 1000) return '0.0s'
    if (ms < 60_000) return `${(ms / 1000).toFixed(1)}s`
    return `${Math.floor(ms / 60_000)}m ${Math.round((ms % 60_000) / 1000)}s`
  }
</script>

<svelte:window
  onkeydown={(event) => {
    if (event.key === 'Escape' && maximized) maximized = false
  }}
/>

<div class="preview" class:maximized bind:this={previewEl}>
  <header class="head">
    <div class="title">
      <span class="name">Present preview</span>
      <span class="position">{position}</span>
      {#if building}
        <span class="badge busy">building…</span>
      {:else if fullBuilding}
        <span class="badge busy">rendering…</span>
      {:else if dirty}
        <span class="badge stale">stale</span>
      {/if}
      {#if selected === 'full' && fullStale}
        <span class="badge stale">full deck stale</span>
      {:else if typeof selected === 'number' && !showingFull && slidePreview?.stale}
        <span class="badge stale">render stale</span>
      {/if}
    </div>
    <span class="spacer"></span>
    <button
      type="button"
      class="ghost"
      title="Open the live build console"
      onclick={onopenconsole}
    >Console</button>
    <button
      type="button"
      class="ghost"
      class:active={showSource}
      disabled={!deck}
      title="Show the generated Quarto source"
      onclick={() => (showSource = !showSource)}
    >Source</button>
    {#if typeof selected === 'number' && !showingFull}
      <button
        type="button"
        class="ghost"
        disabled={!slide || renderingSlide || building || fullBuilding || running}
        title="Render this slide with Quarto"
        onclick={onsliderender}
      >{renderingSlide ? 'Rendering…' : 'Render slide'}</button>
    {/if}
    {#if detached}
      <button
        type="button"
        class="ghost"
        title="Bring the preview back into this window"
        onclick={onreattach}
      >Re-attach</button>
    {:else}
      <button
        type="button"
        class="ghost"
        title="Open the preview in its own window on another display"
        onclick={ondetach}
      >Detach</button>
      <button
        type="button"
        class="ghost"
        disabled={!canFullscreen}
        title={fullscreen
          ? 'Leave full screen (Esc)'
          : 'Show the preview full screen for presenting'}
        onclick={() => void toggleFullscreen()}
      >{fullscreen ? 'Exit full screen' : 'Full screen'}</button>
    {/if}
    <button
      type="button"
      class="ghost"
      disabled={building || fullBuilding || running}
      title="Ask the model to rebuild the presentation qmd from present.qmd"
      onclick={onrebuild}
    >Rebuild</button>
    <button
      type="button"
      class="primary"
      disabled={!deck || building || fullBuilding || running || !canRenderFull}
      title={canRenderFull
        ? 'Check the master with the model, then render the enabled slides'
        : 'Enable at least one slide in the list first'}
      onclick={onrenderfull}
    >{fullBuilding ? 'Rendering…' : 'Render-Full'}</button>
    {#if selected === 'full'}
      <button
        type="button"
        class="ghost"
        disabled={!fullUrl || fullStale || fullBuilding || building || running || exportingPdf !== null}
        title="Render the full deck to PDF and open it"
        onclick={() => onexportpdf('full')}
      >{exportingPdf === 'full' ? 'PDF…' : 'PDF full'}</button>
    {:else}
      <button
        type="button"
        class="ghost"
        disabled={!slidePreviewUrl || (slidePreview?.stale ?? false) || renderingSlide || building || fullBuilding || running || exportingPdf !== null}
        title="Render this slide to PDF and open it"
        onclick={() => typeof selected === 'number' && onexportpdf(selected)}
      >{exportingPdf === slide?.file ? 'PDF…' : 'PDF slide'}</button>
    {/if}
  </header>

  {#if run?.status === 'running'}
    <div class="run-strip">
      <span class="spinner" aria-hidden="true"></span>
      <span class="run-phase">{run.phase || 'Working…'}</span>
      <span class="run-time">{formatDuration(run.elapsedMs)}</span>
      <span class="spacer"></span>
      <button type="button" class="tiny" onclick={onopenconsole}>Console</button>
      {#if run.canCancel}
        <button type="button" class="tiny danger" onclick={oncancel}>Stop</button>
      {/if}
    </div>
  {/if}

  {#if notice}
    <div class="banner ok" role="status">{notice}</div>
  {/if}
  {#if error}
    <div class="banner error" role="alert">{error}</div>
  {/if}
  {#if fullError}
    <div class="banner error" role="alert">{fullError}</div>
  {/if}
  {#if pdfError}
    <div class="banner error" role="alert">{pdfError}</div>
  {/if}
  {#if detachError}
    <div class="banner error" role="alert">{detachError}</div>
  {/if}

  <div class="body">
    {#if showSource}
      <pre class="source">{source || 'No generated source yet.'}</pre>
    {:else if detached}
      <div class="empty detached">
        <h3>Preview is in another window</h3>
        <p>
          Move that window to another display, or bring the preview back into
          this window.
        </p>
        <div class="detached-actions">
          <button type="button" class="primary" onclick={onfocusdetached}>
            Show window
          </button>
          <button type="button" class="ghost" onclick={onreattach}>
            Bring back
          </button>
        </div>
      </div>
    {:else if showingFull}
      <iframe
        class="deck"
        src={fullUrl ?? ''}
        title="Present full deck"
        sandbox="allow-scripts allow-same-origin allow-popups allow-downloads"
      ></iframe>
    {:else if selected === 'full'}
      <div class="empty">
        <h3>Full deck</h3>
        <p>
          {deck
            ? fullStale
              ? 'The rendered full deck is stale, so it is not loaded. Press Render-Full to rebuild it without embedding every plot.'
              : canRenderFull
                ? 'The slide files are ready. Press Render-Full to check the master and render the enabled slides.'
                : 'Enable at least one slide in the list, then press Render-Full.'
            : 'Build the deck from present.qmd first.'}
        </p>
        {#if deck}
          <button
            type="button"
            class="primary"
            disabled={fullBuilding || running || !canRenderFull}
            onclick={onrenderfull}
          >
            {fullBuilding ? 'Rendering…' : 'Render-Full'}
          </button>
        {/if}
      </div>
    {:else if slide}
      <div class="slide-preview">
        {#if slidePreviewUrl}
          <iframe
            class="deck"
            src={slidePreviewUrl}
            title="Quarto slide preview"
            sandbox="allow-scripts allow-same-origin allow-popups allow-downloads"
          ></iframe>
          {#if slideRenderError}
            <div class="banner error" role="alert">{slideRenderError}</div>
          {/if}
        {:else if renderingSlide}
          <div class="slide-state">
            <span class="spinner" aria-hidden="true"></span>
            <p>Rendering the slide with Quarto…</p>
          </div>
        {:else}
          <div class="slide-state">
            <p>
              {slidePreview?.embedded
                ? 'The last render embedded its resources and is too large to open. Render it again to refresh.'
                : 'This slide has not been rendered yet.'}
            </p>
            {#if slideRenderError}
              <p class="error-text">{slideRenderError}</p>
            {/if}
            <button
              type="button"
              class="primary"
              disabled={building || fullBuilding || running}
              onclick={onsliderender}
            >Render slide</button>
            <p class="hint">
              Selecting a slide never runs Quarto; render it when you are ready.
            </p>
          </div>
        {/if}
      </div>
    {:else}
      <div class="empty">
        <h3>No slides yet</h3>
        <p>
          Write the presentation in <code>present.qmd</code> on the left. Save it
          (⌘S) or press Rebuild and the model will create
          <code>present-master.qmd</code> plus one file per slide.
        </p>
      </div>
    {/if}
  </div>
</div>

<style>
  .preview {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg);
    overflow: hidden;
  }

  .preview:fullscreen,
  .preview.maximized {
    width: 100vw;
    height: 100vh;
    background: #000;
  }

  .preview.maximized {
    position: fixed;
    inset: 0;
    z-index: 1000;
  }

  .head {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.35rem;
    padding: 0.28rem 0.55rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel-alt);
    flex: none;
  }

  .title {
    display: flex;
    align-items: baseline;
    gap: 0.45rem;
    min-width: 0;
  }

  .name {
    font-size: 0.7rem;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .position {
    font-size: 0.7rem;
    color: var(--muted);
    white-space: nowrap;
  }

  .badge {
    font-size: 0.62rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    border-radius: 999px;
    padding: 0 0.4rem;
    border: 1px solid var(--border-strong);
    color: var(--muted);
  }

  .badge.busy {
    color: var(--accent);
    border-color: color-mix(in srgb, var(--accent) 45%, var(--border-strong));
  }

  .badge.stale {
    color: var(--warn);
    border-color: color-mix(in srgb, var(--warn) 45%, var(--border-strong));
  }

  .spacer {
    flex: 1;
  }

  .run-strip {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    padding: 0.25rem 0.55rem;
    border-bottom: 1px solid var(--border);
    background: color-mix(in srgb, var(--accent) 6%, var(--panel));
    font-size: 0.7rem;
    color: var(--muted);
    flex: none;
  }

  .run-phase {
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .run-time {
    font-variant-numeric: tabular-nums;
  }

  .spinner {
    width: 10px;
    height: 10px;
    border: 1.5px solid var(--border-strong);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
    flex: none;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  .tiny {
    font: inherit;
    font-size: 0.64rem;
    color: var(--muted);
    background: none;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.08rem 0.35rem;
    cursor: pointer;
  }

  .tiny:hover {
    color: var(--text);
    background: var(--hover);
  }

  .tiny.danger {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 40%, var(--border));
  }

  .ghost,
  .primary {
    font: inherit;
    font-size: 0.7rem;
    border-radius: 5px;
    padding: 0.16rem 0.55rem;
    cursor: pointer;
  }

  .ghost {
    color: var(--text);
    background: none;
    border: 1px solid var(--border-strong);
  }

  .ghost:hover:not(:disabled),
  .ghost.active {
    background: var(--hover);
  }

  .primary {
    color: #fff;
    background: var(--accent);
    border: 1px solid var(--accent);
    font-weight: 500;
  }

  .ghost:disabled,
  .primary:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .slide-preview {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg);
  }

  .slide-state {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 0.6rem;
    padding: 1.5rem;
    overflow: auto;
    text-align: center;
    color: var(--muted);
    font-size: 0.82rem;
  }

  .slide-state p {
    margin: 0;
    max-width: 40rem;
    line-height: 1.5;
  }

  .slide-state .hint {
    font-size: 0.74rem;
  }

  .slide-state :global(.frame) {
    width: 100%;
  }

  .deck {
    width: 100%;
    height: 100%;
    border: none;
    background: #fff;
    display: block;
  }

  .source {
    flex: 1;
    min-height: 0;
    margin: 0;
    padding: 0.8rem 1rem;
    overflow: auto;
    font-family: var(--mono);
    font-size: 0.72rem;
    line-height: 1.5;
    color: var(--text);
    background: var(--bg);
    white-space: pre-wrap;
  }

  .empty {
    margin: auto;
    max-width: 30rem;
    padding: 1.5rem;
    text-align: center;
    color: var(--muted);
  }

  .empty h3 {
    margin: 0 0 0.5rem;
    font-size: 0.95rem;
    font-weight: 600;
    color: var(--text);
  }

  .empty p {
    margin: 0 0 0.9rem;
    font-size: 0.8rem;
    line-height: 1.55;
  }

  .empty code {
    font-family: var(--mono);
    font-size: 0.9em;
  }

  .detached-actions {
    display: flex;
    justify-content: center;
    flex-wrap: wrap;
    gap: 0.45rem;
  }

  .detached-actions .primary,
  .detached-actions .ghost {
    font-size: 0.74rem;
    padding: 0.3rem 0.7rem;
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
