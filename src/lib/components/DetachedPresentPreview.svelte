<script lang="ts">
  import { onMount } from 'svelte'
  import {
    isRealTauri,
    publishPresentRequest,
    subscribePresentState,
    type DetachedPresentState,
  } from '../presentDetach'

  let snapshot = $state<DetachedPresentState | null>(null)
  let frameEl = $state<HTMLDivElement>()
  let domFullscreen = $state(false)
  let maximized = $state(false)
  let nativeFullscreen = $state(false)

  let selectedIndex = $derived(
    snapshot && typeof snapshot.selected === 'number' ? snapshot.selected : -1,
  )
  let slideCount = $derived(snapshot?.slides.length ?? 0)
  let selectValue = $derived(
    snapshot ? (snapshot.selected === 'full' ? 'full' : String(snapshot.selected)) : '0',
  )
  let fullscreen = $derived(domFullscreen || maximized || nativeFullscreen)
  let position = $derived(
    snapshot?.selected === 'full'
      ? 'Full deck'
      : snapshot && typeof snapshot.selected === 'number' && slideCount > 0
        ? `Slide ${snapshot.selected + 1} of ${slideCount}`
        : 'No deck',
  )
  let iframeUrl = $derived(
    !snapshot
      ? null
      : snapshot.selected === 'full'
        ? snapshot.fullUrl && !snapshot.fullStale
          ? snapshot.fullUrl
          : null
        : snapshot.slidePreviewUrl,
  )
  let emptyMessage = $derived.by(() => {
    if (!snapshot) return 'Waiting for the main NumTacStudio Present panel…'
    if (!snapshot.hasDeck) {
      return 'No deck yet. Build the deck in the Present panel; it will appear here.'
    }
    if (snapshot.selected === 'full') {
      if (snapshot.fullUrl && snapshot.fullStale) {
        return 'The rendered full deck is stale. Press Render-Full in the main window.'
      }
      return 'Press Render-Full in the main window to render the full deck.'
    }
    if (snapshot.slideEmbedded) {
      return 'The last render embedded its resources and is too large. Render the slide again in the main window.'
    }
    return 'This slide has not been rendered yet. Press Render slide in the main window.'
  })

  function requestSelect(value: number | 'full'): void {
    void publishPresentRequest({ type: 'select', selected: value })
  }

  function selectFromInput(event: Event): void {
    const value = (event.currentTarget as HTMLSelectElement).value
    if (value === 'full') requestSelect('full')
    else requestSelect(Number(value))
  }

  function step(delta: number): void {
    if (typeof snapshot?.selected !== 'number') return
    const next = snapshot.selected + delta
    if (next >= 0 && next < slideCount) requestSelect(next)
  }

  async function exitFullscreen(): Promise<void> {
    if (nativeFullscreen) {
      nativeFullscreen = false
      if (isRealTauri()) {
        try {
          const { getCurrentWindow } = await import('@tauri-apps/api/window')
          await getCurrentWindow().setFullscreen(false)
        } catch {
          // Fall back to CSS below.
        }
      }
    }
    maximized = false
    domFullscreen = false
    if (document.fullscreenElement) {
      await document.exitFullscreen().catch(() => {})
    }
  }

  async function toggleFullscreen(): Promise<void> {
    if (fullscreen) {
      await exitFullscreen()
      return
    }
    if (isRealTauri()) {
      try {
        const { getCurrentWindow } = await import('@tauri-apps/api/window')
        await getCurrentWindow().setFullscreen(true)
        nativeFullscreen = true
        return
      } catch {
        // Fall through to the DOM fullscreen / CSS fallback.
      }
    }
    if (frameEl) {
      try {
        await frameEl.requestFullscreen()
        domFullscreen = document.fullscreenElement === frameEl
        if (domFullscreen) return
      } catch {
        // Some webviews refuse element fullscreen; fill the window instead.
      }
    }
    maximized = true
  }

  async function closeWindow(): Promise<void> {
    await publishPresentRequest({ type: 'closed' }).catch(() => {})
    if (isRealTauri()) {
      try {
        const { getCurrentWindow } = await import('@tauri-apps/api/window')
        await getCurrentWindow().close()
        return
      } catch {
        // Fall back to the web close below.
      }
    }
    window.close()
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape' && fullscreen) {
      event.preventDefault()
      void exitFullscreen()
      return
    }
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return
    const target = event.target as HTMLElement | null
    if (target && ['INPUT', 'SELECT', 'TEXTAREA'].includes(target.tagName)) return
    if (typeof snapshot?.selected !== 'number') return
    event.preventDefault()
    step(event.key === 'ArrowRight' ? 1 : -1)
  }

  onMount(() => {
    let disposed = false
    let hasState = false
    let offState: (() => void) | null = null
    const readyTimers: ReturnType<typeof setTimeout>[] = []

    const syncFullscreen = () => {
      domFullscreen = Boolean(frameEl && document.fullscreenElement === frameEl)
    }
    const onPageHide = () => {
      void publishPresentRequest({ type: 'closed' }).catch(() => {})
    }
    document.addEventListener('fullscreenchange', syncFullscreen)
    window.addEventListener('keydown', onKeydown)
    window.addEventListener('pagehide', onPageHide)

    void (async () => {
      const off = await subscribePresentState((next) => {
        if (disposed) return
        hasState = true
        snapshot = next
      })
      if (disposed) {
        off()
        return
      }
      offState = off
      await publishPresentRequest({ type: 'ready' }).catch(() => {})
      // If the main window was still wiring its listener, ask again.
      for (const delay of [400, 1200, 2500]) {
        readyTimers.push(
          setTimeout(() => {
            if (!disposed && !hasState) {
              void publishPresentRequest({ type: 'ready' }).catch(() => {})
            }
          }, delay),
        )
      }
    })()

    return () => {
      disposed = true
      for (const timer of readyTimers) clearTimeout(timer)
      document.removeEventListener('fullscreenchange', syncFullscreen)
      window.removeEventListener('keydown', onKeydown)
      window.removeEventListener('pagehide', onPageHide)
      offState?.()
      offState = null
    }
  })
</script>

<div class="detached-preview" class:maximized={maximized}>
  <header class="head">
    <div class="title">
      <span class="name">Present preview</span>
      <span class="position">{position}</span>
      {#if snapshot?.deckTitle}
        <span class="deck-title">{snapshot.deckTitle}</span>
      {/if}
      {#if snapshot?.busy}
        <span class="badge busy">{snapshot.busy}</span>
      {:else if snapshot?.dirty}
        <span class="badge stale">stale</span>
      {/if}
      {#if snapshot && snapshot.selected === 'full' && snapshot.fullStale}
        <span class="badge stale">full deck stale</span>
      {:else if snapshot && typeof snapshot.selected === 'number' && snapshot.slidePreviewStale}
        <span class="badge stale">render stale</span>
      {/if}
    </div>
    <span class="spacer"></span>
    <button
      type="button"
      class="ghost nav"
      disabled={selectedIndex <= 0}
      title="Previous slide"
      aria-label="Previous slide"
      onclick={() => step(-1)}
    >←</button>
    <select
      class="slide-select"
      value={selectValue}
      aria-label="Choose slide"
      disabled={!snapshot?.hasDeck}
      onchange={selectFromInput}
    >
      <option value="full">Full deck</option>
      {#each snapshot?.slides ?? [] as item, index (item.file)}
        <option value={String(index)}>{index + 1}. {item.title}</option>
      {/each}
    </select>
    <button
      type="button"
      class="ghost nav"
      disabled={selectedIndex < 0 || selectedIndex >= slideCount - 1}
      title="Next slide"
      aria-label="Next slide"
      onclick={() => step(1)}
    >→</button>
    <button
      type="button"
      class="ghost full-btn"
      disabled={!iframeUrl && !fullscreen}
      title={fullscreen ? 'Leave full screen' : 'Show this preview full screen'}
      onclick={() => void toggleFullscreen()}
    >{fullscreen ? 'Exit full screen' : 'Full screen'}</button>
    <button
      type="button"
      class="ghost close-btn"
      title="Close the detached window and show the preview in the main window"
      onclick={() => void closeWindow()}
    >Re-attach</button>
  </header>

  {#if iframeUrl}
    <div class="frame" bind:this={frameEl}>
      <iframe
        class="deck"
        src={iframeUrl}
        title="Detached Present preview"
        sandbox="allow-scripts allow-same-origin allow-popups allow-downloads"
      ></iframe>
    </div>
  {:else}
    <div class="empty">
      <h2>{snapshot?.selected === 'full' ? 'Full deck' : snapshot ? 'Slide preview' : 'Present preview'}</h2>
      <p>{emptyMessage}</p>
    </div>
  {/if}
</div>

<style>
  .detached-preview {
    width: 100vw;
    height: 100vh;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg);
    color: var(--text);
  }

  .detached-preview.maximized {
    position: fixed;
    inset: 0;
    z-index: 1000;
  }

  .head {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.35rem;
    padding: 0.35rem 0.6rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel-alt);
    flex: none;
  }

  .title {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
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
    font-size: 0.74rem;
    white-space: nowrap;
  }

  .deck-title {
    font-size: 0.72rem;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 24rem;
  }

  .badge {
    font-size: 0.62rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    border-radius: 999px;
    padding: 0 0.4rem;
    border: 1px solid var(--border-strong);
    color: var(--muted);
    white-space: nowrap;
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
    flex: 1 1 auto;
    min-width: 0.25rem;
  }

  .ghost {
    font: inherit;
    font-size: 0.72rem;
    color: var(--text);
    background: none;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.18rem 0.55rem;
    cursor: pointer;
    white-space: nowrap;
  }

  .ghost:hover:not(:disabled) {
    background: var(--hover);
  }

  .ghost:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .nav {
    padding: 0.18rem 0.42rem;
  }

  .slide-select {
    font: inherit;
    font-size: 0.72rem;
    color: var(--text);
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.16rem 0.35rem;
    max-width: min(22rem, 42vw);
    min-width: 4.5rem;
  }

  .frame {
    flex: 1;
    min-height: 0;
    display: flex;
    background: #fff;
  }

  .frame:fullscreen {
    width: 100vw;
    height: 100vh;
    background: #fff;
  }

  .deck {
    width: 100%;
    height: 100%;
    border: none;
    background: #fff;
    display: block;
  }

  .empty {
    margin: auto;
    max-width: 34rem;
    padding: 2rem;
    text-align: center;
    color: var(--muted);
  }

  .empty h2 {
    margin: 0 0 0.5rem;
    font-size: 1rem;
    font-weight: 600;
    color: var(--text);
  }

  .empty p {
    margin: 0;
    font-size: 0.84rem;
    line-height: 1.55;
  }

  @media (max-width: 720px) {
    .deck-title {
      max-width: 12rem;
    }

    .slide-select {
      max-width: 12rem;
    }
  }
</style>
