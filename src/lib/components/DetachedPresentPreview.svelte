<script lang="ts">
  import { onMount } from 'svelte'
  import type { PresentSlide } from '../api'
  import {
    isRealTauri,
    publishPresentRequest,
    subscribePresentState,
    type DetachedPresentState,
    type PresentPreviewRequest,
  } from '../presentDetach'
  import PresentConsole from './PresentConsole.svelte'
  import PresentPreview from './PresentPreview.svelte'
  import PresentSlides from './PresentSlides.svelte'

  let snapshot = $state<DetachedPresentState | null>(null)
  let consoleOpen = $state(false)
  let lastChapterId: string | null = null
  let handledConsoleRequest = false
  let lastConsoleSent: boolean | null = null

  let deck = $derived(snapshot?.deck ?? null)
  let selected = $derived<number | 'full'>(snapshot?.selected ?? 0)
  let selectedIndex = $derived(typeof selected === 'number' ? selected : -1)
  let slide = $derived(
    selectedIndex >= 0 ? (deck?.slides[selectedIndex] ?? null) : null,
  )
  let slidePreview = $derived(slide?.preview ?? null)
  let run = $derived(snapshot?.run ?? null)
  let activeRun = $derived(run?.status === 'running')
  let loading = $derived(snapshot?.loading ?? true)
  let chapterId = $derived(snapshot?.chapterId ?? '')
  let consoleChapter = $derived({ id: chapterId })

  function send(request: PresentPreviewRequest): void {
    void publishPresentRequest(request).catch(() => {})
  }

  function selectFromTree(value: number | 'full'): void {
    send({ type: 'select', selected: value })
  }

  function toggleRender(item: PresentSlide): void {
    send({ type: 'toggleRender', file: item.file })
  }

  function openSource(item: PresentSlide): void {
    send({ type: 'openSource', file: item.file })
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

  async function sendChat(message: string): Promise<void> {
    await publishPresentRequest({ type: 'chat', message }).catch(() => {})
  }

  $effect(() => {
    const id = snapshot?.chapterId ?? null
    if (id === null) return
    if (lastChapterId === null) {
      lastChapterId = id
      return
    }
    if (lastChapterId !== id) {
      lastChapterId = id
      consoleOpen = false
    }
  })

  $effect(() => {
    const requested = snapshot?.consoleRequested ?? false
    if (requested && !handledConsoleRequest) {
      handledConsoleRequest = true
      consoleOpen = true
      send({ type: 'consoleAck' })
    } else if (!requested) {
      handledConsoleRequest = false
    }
  })

  $effect(() => {
    if (snapshot === null) return
    const open = consoleOpen
    if (lastConsoleSent === open) return
    lastConsoleSent = open
    send({ type: 'console', open })
  })

  onMount(() => {
    let disposed = false
    let hasState = false
    let offState: (() => void) | null = null
    const readyTimers: ReturnType<typeof setTimeout>[] = []

    const onPageHide = () => {
      void publishPresentRequest({ type: 'closed' }).catch(() => {})
    }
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
      window.removeEventListener('pagehide', onPageHide)
      offState?.()
      offState = null
    }
  })
</script>

<div class="detached-root">
  <div class="detached-workspace">
    <PresentSlides
      {deck}
      {selected}
      fullExists={snapshot?.fullExists ?? false}
      fullStale={snapshot?.fullStale ?? false}
      enabledCount={snapshot?.enabledCount ?? 0}
      {loading}
      building={snapshot?.building ?? false}
      fullBuilding={snapshot?.fullBuilding ?? false}
      renderingSlide={snapshot?.renderingSlide ?? false}
      {activeRun}
      dirty={snapshot?.dirty ?? false}
      onselect={selectFromTree}
      ontoggle={toggleRender}
      onopensource={openSource}
      onbuild={() => send({ type: 'build' })}
      onopenconsole={() => (consoleOpen = true)}
      oncancel={() => send({ type: 'cancelRun' })}
    />

    <div class="preview-pane">
      <PresentPreview
        {deck}
        {slide}
        {selected}
        fullUrl={snapshot?.fullUrl ?? null}
        fullStale={snapshot?.fullStale ?? false}
        building={snapshot?.building ?? false}
        fullBuilding={snapshot?.fullBuilding ?? false}
        dirty={snapshot?.dirty ?? false}
        error={snapshot?.error ?? null}
        fullError={snapshot?.fullError ?? null}
        notice={snapshot?.notice ?? null}
        {run}
        {slidePreview}
        slidePreviewUrl={snapshot?.slidePreviewUrl ?? null}
        renderingSlide={snapshot?.renderingSlide ?? false}
        slideRenderError={snapshot?.slideRenderError ?? null}
        exportingPdf={snapshot?.exportingPdf ?? null}
        pdfError={snapshot?.pdfError ?? null}
        canRenderFull={snapshot?.canRenderFull ?? false}
        onrebuild={() => send({ type: 'rebuild' })}
        onrenderfull={() => send({ type: 'renderFull' })}
        onsliderender={() => send({ type: 'renderSlide' })}
        onexportpdf={(which) => send({ type: 'exportPdf', which })}
        onopenconsole={() => (consoleOpen = true)}
        oncancel={() => send({ type: 'cancelRun' })}
        onclose={() => void closeWindow()}
      />
    </div>
  </div>

  <PresentConsole
    bind:open={consoleOpen}
    chapter={consoleChapter}
    {run}
    building={snapshot?.building ?? false}
    fullBuilding={snapshot?.fullBuilding ?? false}
    dirty={snapshot?.dirty ?? false}
    hasDeck={Boolean(deck)}
    onbuild={() => send({ type: 'build' })}
    onrenderfull={() => send({ type: 'renderFull' })}
    oncancel={() => send({ type: 'cancelRun' })}
    onsend={sendChat}
  />
</div>

<style>
  .detached-root {
    width: 100vw;
    height: 100vh;
    overflow: hidden;
    background: var(--bg);
    color: var(--text);
  }

  .detached-workspace {
    width: 100%;
    height: 100%;
    min-height: 0;
    display: flex;
  }

  .preview-pane {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
</style>
