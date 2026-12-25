<script lang="ts">
  import { plotDimensions, revealPlot } from '../api'
  import { applyPlotDestination } from '../plotArtifact'
  import { describeError } from '../errors'
  import { renderQmd } from '../markdown/render'
  import { applyPlotFit, preparePlotFit, resetPlotFit } from '../plotFit'
  import { study } from '../study.svelte'

  let {
    text,
    chapterId,
    chapterPath,
  }: { text: string; chapterId: string; chapterPath?: string } = $props()

  let html = $state('')
  let failure = $state<string | null>(null)
  let revealError = $state<string | null>(null)
  let bodyEl = $state<HTMLElement>()

  function plotUrl(relative: string): string | null {
    const base = study.previewBaseUrl
    if (base === null || !relative.startsWith('plots/')) return null
    const rest = relative.slice('plots/'.length)
    const encoded = rest.split('/').map(encodeURIComponent).join('/')
    return `${base}/plots/${encodeURIComponent(chapterId)}/${encoded}`
  }
  let activeWrap: HTMLElement | null = null
  let isFullscreen = $state(false)
  let maximized = $state(false)

  // Debounced: the preview is a pure function of the buffer.
  $effect(() => {
    const source = text
    void study.previewBaseUrl
    void chapterId

    const timer = setTimeout(() => {
      try {
        html = renderQmd(source, {
          resolvePlot: (relative) => plotUrl(relative),
        })
        failure = null
      } catch (cause) {
        failure = cause instanceof Error ? cause.message : String(cause)
      }
    }, 120)
    return () => clearTimeout(timer)
  })

  function setButtonState(button: HTMLButtonElement, full: boolean): void {
    button.title = full ? 'Exit full screen (Esc)' : 'Full screen plot'
    button.setAttribute('aria-label', full ? 'Exit full screen plot' : 'Full screen plot')
    button.textContent = full ? '✕' : '⛶'
  }

  function fitWrap(wrap: HTMLElement): void {
    const frame = wrap.querySelector<HTMLIFrameElement>('iframe.plot-embed')
    if (frame) applyPlotFit(wrap, frame, true)
  }

  function resetWrap(wrap: HTMLElement): void {
    wrap.classList.remove('maximized')
    const frame = wrap.querySelector<HTMLIFrameElement>('iframe.plot-embed')
    if (frame) resetPlotFit(frame)
    const button = wrap.querySelector<HTMLButtonElement>('.plot-fullscreen')
    if (button) setButtonState(button, false)
  }

  async function exitPlotFullscreen(): Promise<void> {
    if (document.fullscreenElement) {
      await document.exitFullscreen().catch(() => {})
    }
    if (activeWrap) resetWrap(activeWrap)
    activeWrap = null
    maximized = false
    isFullscreen = false
  }

  async function togglePlotFullscreen(wrap: HTMLElement): Promise<void> {
    const button = wrap.querySelector<HTMLButtonElement>('.plot-fullscreen')
    if (activeWrap === wrap && (maximized || isFullscreen)) {
      await exitPlotFullscreen()
      return
    }
    if (activeWrap && activeWrap !== wrap) await exitPlotFullscreen()
    const frame = wrap.querySelector<HTMLIFrameElement>('iframe.plot-embed')
    if (frame) preparePlotFit(frame)
    activeWrap = wrap
    try {
      await wrap.requestFullscreen()
      isFullscreen = document.fullscreenElement === wrap
      fitWrap(wrap)
      if (button) setButtonState(button, true)
    } catch {
      // Some webviews refuse element fullscreen; fill the window instead.
      maximized = true
      wrap.classList.add('maximized')
      fitWrap(wrap)
      if (button) setButtonState(button, true)
    }
  }

  $effect(() => {
    const sync = () => {
      isFullscreen = Boolean(activeWrap && document.fullscreenElement === activeWrap)
      if (activeWrap && document.fullscreenElement === activeWrap) {
        fitWrap(activeWrap)
      } else if (!document.fullscreenElement && activeWrap && !maximized) {
        resetWrap(activeWrap)
        activeWrap = null
      }
    }
    const resize = () => {
      if (activeWrap && (document.fullscreenElement === activeWrap || maximized)) fitWrap(activeWrap)
    }
    document.addEventListener('fullscreenchange', sync)
    window.addEventListener('resize', resize)
    return () => {
      document.removeEventListener('fullscreenchange', sync)
      window.removeEventListener('resize', resize)
    }
  })

  async function revealSource(source: string): Promise<void> {
    if (!chapterPath) return
    revealError = null
    try {
      await revealPlot(chapterPath, source.replace(/^\.?\/?plots\//, ''))
    } catch (cause) {
      revealError = describeError(cause)
    }
  }

  // Wrap every rendered HTML plot with full-screen and file-manager buttons.
  $effect(() => {
    void html
    const root = bodyEl
    if (!root) return
    for (const frame of root.querySelectorAll<HTMLIFrameElement>('iframe.plot-embed')) {
      if (frame.dataset.numtacWrapped === '1') continue
      frame.dataset.numtacWrapped = '1'
      const wrap = document.createElement('div')
      wrap.className = 'plot-frame'
      frame.replaceWith(wrap)
      wrap.appendChild(frame)
      const button = document.createElement('button')
      button.type = 'button'
      button.className = 'plot-fullscreen'
      button.textContent = '⛶'
      setButtonState(button, false)
      button.addEventListener('click', (event) => {
        event.preventDefault()
        event.stopPropagation()
        void togglePlotFullscreen(wrap)
      })
      wrap.appendChild(button)
      if (chapterPath) {
        const source = frame.dataset.plotSource ?? ''
        if (!frame.dataset.plotWidth || !frame.dataset.plotHeight) {
          const cleaned = source.replace(/^\.?\/?plots\//, '').split(/[?#]/)[0]
          void plotDimensions(chapterPath, cleaned)
            .then((size) => {
              if (!size || !frame.isConnected) return
              if (!frame.dataset.plotWidth) frame.dataset.plotWidth = String(size.width)
              if (!frame.dataset.plotHeight) frame.dataset.plotHeight = String(size.height)
            })
            .catch(() => {})
        }
        void applyPlotDestination({
          frame,
          chapterPath,
          source,
          destination: 'screen',
          publicationUrl: frame.getAttribute('src') ?? '',
          urlFor: plotUrl,
        })
        const reveal = document.createElement('button')
        reveal.type = 'button'
        reveal.className = 'plot-reveal'
        reveal.textContent = '📁'
        reveal.title = 'Reveal plot in the file manager'
        reveal.setAttribute('aria-label', 'Reveal plot in the file manager')
        reveal.addEventListener('mousedown', (event) => {
          event.preventDefault()
          event.stopPropagation()
          void revealSource(source)
        })
        wrap.appendChild(reveal)
      }
    }
  })
</script>

<svelte:window
  onkeydown={(event) => {
    if (event.key === 'Escape' && maximized) void exitPlotFullscreen()
  }}
/>

<div class="preview-scroll">
  {#if failure}
    <p class="failure">Preview failed: {failure}</p>
  {/if}
  {#if revealError}
    <p class="failure" role="alert">{revealError}</p>
  {/if}
  <article class="qmd-body" bind:this={bodyEl}>{@html html}</article>
</div>

<style>
  .preview-scroll {
    height: 100%;
    min-height: 0;
    overflow-y: auto;
    padding: 1.1rem 1.6rem 4rem;
    background: var(--bg);
  }

  .qmd-body {
    max-width: var(--preview-width);
    margin: 0 auto;
    font-size: var(--doc-font);
    line-height: 1.65;
  }

  .qmd-body :global(h1),
  .qmd-body :global(h2),
  .qmd-body :global(h3),
  .qmd-body :global(h4) {
    line-height: 1.25;
    margin: 1.6em 0 0.5em;
    font-weight: 600;
  }

  .qmd-body :global(h1) {
    font-size: 1.7em;
    margin-top: 0.2em;
  }

  .qmd-body :global(h2) {
    font-size: 1.35em;
    padding-bottom: 0.25em;
    border-bottom: 1px solid var(--border);
  }

  .qmd-body :global(h3) {
    font-size: 1.12em;
  }

  .qmd-body :global(h4) {
    font-size: 1.04em;
    color: var(--muted);
  }

  .qmd-body :global(p) {
    margin: 0.7em 0;
  }

  .qmd-body :global(ul),
  .qmd-body :global(ol) {
    margin: 0.6em 0;
    padding-left: 1.4em;
  }

  .qmd-body :global(li) {
    margin: 0.25em 0;
  }

  .qmd-body :global(li > p) {
    margin: 0.2em 0;
  }

  .qmd-body :global(a) {
    color: var(--accent);
    text-decoration: none;
  }

  .qmd-body :global(a:hover) {
    text-decoration: underline;
  }

  .qmd-body :global(strong) {
    font-weight: 600;
  }

  .qmd-body :global(hr) {
    border: none;
    border-top: 1px solid var(--border);
    margin: 1.6em 0;
  }

  .qmd-body :global(blockquote) {
    margin: 0.9em 0;
    padding: 0.1em 0 0.1em 1em;
    border-left: 3px solid var(--border-strong);
    color: var(--muted);
  }

  .qmd-body :global(code) {
    font-family: var(--mono);
    font-size: 0.84em;
    padding: 0.1em 0.32em;
    border-radius: 3px;
    background: var(--code-bg);
  }

  .qmd-body :global(pre) {
    margin: 0.9em 0;
    padding: 0.75rem 0.9rem;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--panel-alt);
    overflow-x: auto;
  }

  .qmd-body :global(pre code) {
    padding: 0;
    background: none;
    font-size: 0.82em;
  }

  .qmd-body :global(table) {
    border-collapse: collapse;
    margin: 0.9em 0;
    font-size: 0.85em;
    width: 100%;
  }

  .qmd-body :global(th),
  .qmd-body :global(td) {
    border: 1px solid var(--border);
    padding: 0.35rem 0.6rem;
    text-align: left;
  }

  .qmd-body :global(th) {
    background: var(--panel-alt);
    font-weight: 600;
  }

  .qmd-body :global(.plot-frame) {
    position: relative;
    width: 100%;
    height: 380px;
    margin: 1em 0;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: #fff;
    overflow: hidden;
  }

  .qmd-body :global(.plot-frame:fullscreen),
  .qmd-body :global(.plot-frame.maximized) {
    position: relative;
    width: 100vw;
    height: 100vh;
    margin: 0;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: #fff;
    overflow: hidden;
  }

  .qmd-body :global(.plot-frame.maximized) {
    position: fixed;
    inset: 0;
    z-index: 1000;
  }

  .qmd-body :global(.plot-embed) {
    display: block;
    width: 100%;
    height: 100%;
    margin: 0;
    border: 0;
    border-radius: 0;
    background: #fff;
  }

  .qmd-body :global(.plot-frame:fullscreen .plot-embed),
  .qmd-body :global(.plot-frame.maximized .plot-embed) {
    max-width: none !important;
    max-height: none !important;
    border: none !important;
    border-radius: 0;
    background: #fff;
  }

  .qmd-body :global(.plot-frame:fullscreen .plot-fullscreen),
  .qmd-body :global(.plot-frame.maximized .plot-fullscreen),
  .qmd-body :global(.plot-frame:fullscreen .plot-reveal),
  .qmd-body :global(.plot-frame.maximized .plot-reveal) {
    display: none;
  }

  .qmd-body :global(.plot-fullscreen),
  .qmd-body :global(.plot-reveal) {
    position: absolute;
    top: 0.45rem;
    right: 0.45rem;
    z-index: 2;
    width: 1.9rem;
    height: 1.9rem;
    display: grid;
    place-items: center;
    font-size: 0.95rem;
    line-height: 1;
    color: var(--text);
    background: color-mix(in srgb, var(--panel) 88%, transparent);
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    box-shadow: 0 2px 8px rgb(0 0 0 / 18%);
    cursor: pointer;
    opacity: 0.35;
  }

  .qmd-body :global(.plot-reveal) {
    right: 2.8rem;
    font-size: 0.78rem;
  }

  .qmd-body :global(.plot-frame:hover .plot-fullscreen),
  .qmd-body :global(.plot-fullscreen:hover),
  .qmd-body :global(.plot-fullscreen:focus-visible),
  .qmd-body :global(.plot-frame:hover .plot-reveal),
  .qmd-body :global(.plot-reveal:hover),
  .qmd-body :global(.plot-reveal:focus-visible) {
    opacity: 1;
  }

  .qmd-body :global(img) {
    max-width: 100%;
    height: auto;
    border-radius: 6px;
  }

  /* ── maths ───────────────────────────────────────────────── */

  .qmd-body :global(.math-block) {
    margin: 1em 0;
    overflow-x: auto;
    overflow-y: hidden;
    padding: 0.2rem 0;
  }

  .qmd-body :global(.katex) {
    font-size: 1.02em;
  }

  .qmd-body :global(.katex-display) {
    margin: 0;
  }

  /* ── Quarto callouts ─────────────────────────────────────── */

  .qmd-body :global(.callout) {
    --callout: var(--accent);
    margin: 1em 0;
    border: 1px solid color-mix(in srgb, var(--callout) 35%, var(--border));
    border-left: 3px solid var(--callout);
    border-radius: 7px;
    background: color-mix(in srgb, var(--callout) 6%, var(--panel));
    overflow: hidden;
  }

  .qmd-body :global(.callout-warning),
  .qmd-body :global(.callout-caution) {
    --callout: var(--warn);
  }

  .qmd-body :global(.callout-important) {
    --callout: var(--danger);
  }

  .qmd-body :global(.callout-tip) {
    --callout: var(--ok);
  }

  .qmd-body :global(.callout-head) {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    padding: 0.5rem 0.85rem 0.15rem;
    font-size: 0.92em;
    font-weight: 600;
    color: var(--callout);
  }

  .qmd-body :global(.callout-mark) {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--callout);
  }

  .qmd-body :global(.callout-body) {
    padding: 0.1rem 0.85rem 0.55rem;
  }

  .qmd-body :global(.callout-body > :first-child) {
    margin-top: 0.2em;
  }

  .failure {
    max-width: 46rem;
    margin: 0 auto 1rem;
    padding: 0.5rem 0.75rem;
    border-radius: 6px;
    font-size: 0.82rem;
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 12%, var(--panel));
  }
</style>
