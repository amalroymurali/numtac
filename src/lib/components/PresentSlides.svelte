<script lang="ts">
  import type { PresentDeck, PresentSlide } from '../api'

  let {
    deck,
    selected,
    fullExists,
    fullStale,
    enabledCount,
    loading,
    building,
    fullBuilding,
    renderingSlide,
    activeRun,
    dirty,
    onselect,
    ontoggle,
    onopensource,
    onbuild,
    onopenconsole,
    oncancel,
  }: {
    deck: PresentDeck | null
    selected: number | 'full'
    fullExists: boolean
    fullStale: boolean
    enabledCount: number
    loading: boolean
    building: boolean
    fullBuilding: boolean
    renderingSlide: boolean
    activeRun: boolean
    dirty: boolean
    onselect: (value: number | 'full') => void
    ontoggle: (item: PresentSlide) => void
    onopensource: (item: PresentSlide) => void
    onbuild: () => void
    onopenconsole: () => void
    oncancel: () => void
  } = $props()

  let fullFresh = $derived(fullExists && !fullStale)
</script>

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
      onclick={() => onselect('full')}
    >
      <span class="glyph" aria-hidden="true">▣</span>
      <span class="label">Full deck</span>
      {#if enabledCount !== deck.slides.length}
        <span
          class="subset"
          title="{enabledCount} of {deck.slides.length} slides enabled for Render-Full"
        >{enabledCount}/{deck.slides.length}</span>
      {/if}
      {#if fullExists}
        <span
          class="mark"
          class:latest={!fullStale}
          class:stale={fullStale}
          title={fullStale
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
            onclick={() => onselect(index)}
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
            onclick={() => onopensource(item)}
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
            onclick={() => ontoggle(item)}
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
      onclick={onbuild}
    >{building ? 'Building…' : 'Build deck'}</button>
    <button
      type="button"
      class="console"
      title="Open the live build console"
      onclick={onopenconsole}
    >Console</button>
    {#if activeRun}
      <button
        type="button"
        class="stop"
        title="Stop the active run"
        onclick={oncancel}
      >Stop</button>
    {/if}
    {#if dirty}<span class="stale">unsaved</span>{/if}
  </footer>
</aside>

<style>
  .slides {
    width: clamp(176px, 20vw, 250px);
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
</style>
