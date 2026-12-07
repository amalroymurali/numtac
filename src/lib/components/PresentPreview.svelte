<script lang="ts">
  import type { PresentDeck, PresentSlide } from '../api'
  import SlideCanvas from './SlideCanvas.svelte'

  let {
    deck,
    slide,
    selected,
    fullUrl,
    chapterId,
    building,
    fullBuilding,
    dirty,
    error,
    fullError,
    notice,
    onrebuild,
    onrenderfull,
  }: {
    deck: PresentDeck | null
    slide: PresentSlide | null
    selected: number | 'full'
    fullUrl: string | null
    chapterId: string
    building: boolean
    fullBuilding: boolean
    dirty: boolean
    error: string | null
    fullError: string | null
    notice: string | null
    onrebuild: () => void
    onrenderfull: () => void
  } = $props()

  let showSource = $state(false)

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
</script>

<div class="preview">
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
    </div>
    <span class="spacer"></span>
    <button
      type="button"
      class="ghost"
      class:active={showSource}
      disabled={!deck}
      title="Show the generated Quarto source"
      onclick={() => (showSource = !showSource)}
    >Source</button>
    <button
      type="button"
      class="ghost"
      disabled={building || fullBuilding}
      title="Ask the model to rebuild the slide files from present.qmd"
      onclick={onrebuild}
    >Rebuild</button>
    <button
      type="button"
      class="primary"
      disabled={!deck || building || fullBuilding}
      title="Check the master with the model, then render the real Reveal.js deck"
      onclick={onrenderfull}
    >{fullBuilding ? 'Rendering…' : 'Render-Full'}</button>
  </header>

  {#if notice}
    <div class="banner ok" role="status">{notice}</div>
  {/if}
  {#if error}
    <div class="banner error" role="alert">{error}</div>
  {/if}
  {#if fullError}
    <div class="banner error" role="alert">{fullError}</div>
  {/if}

  <div class="body">
    {#if showSource}
      <pre class="source">{source || 'No generated source yet.'}</pre>
    {:else if selected === 'full'}
      {#if fullUrl}
        <iframe
          class="deck"
          src={fullUrl}
          title="Present full deck"
          sandbox="allow-scripts allow-same-origin allow-popups allow-downloads"
        ></iframe>
      {:else}
        <div class="empty">
          <h3>Full deck</h3>
          <p>
            {deck
              ? 'The slide files are ready. Press Render-Full to check the master and render the actual Reveal.js deck.'
              : 'Build the deck from present.qmd first.'}
          </p>
          {#if deck}
            <button type="button" class="primary" disabled={fullBuilding} onclick={onrenderfull}>
              {fullBuilding ? 'Rendering…' : 'Render-Full'}
            </button>
          {/if}
        </div>
      {/if}
    {:else if slide}
      <SlideCanvas text={slide.qmd} {chapterId} />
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
