<script lang="ts">
  import type { ChapterEntry } from '../api'
  import { shortcutText } from '../keybindings.svelte'
  import { study } from '../study.svelte'
  import { ui } from '../ui.svelte'

  let chapters = $derived(study.index?.chapters ?? [])

  function badge(chapter: ChapterEntry): string {
    return chapter.status.state === 'valid' ? 'valid' : 'invalid'
  }
</script>

<nav id="chapter-list" class="chapters" aria-label="Chapters">
  <header class="pane-head">
    <span>Chapters</span>
    <div class="head-right">
      {#if study.index}
        <span class="count">{chapters.length}</span>
      {/if}
      <button
        type="button"
        class="collapse"
        title={`Hide the chapter list (${shortcutText('toggle-sidebar')})`}
        aria-label="Hide the chapter list"
        aria-expanded="true"
        aria-controls="chapter-list"
        onclick={() => ui.setSidebarOpen(false)}
      >«</button>
    </div>
  </header>

  {#if !study.index}
    <p class="hint">No study open.</p>
  {:else if chapters.length === 0}
    <p class="hint">No chapter folders found in this study root.</p>
  {:else}
    <ul>
      {#each chapters as chapter (chapter.id)}
        <li>
          <button
            type="button"
            class="row"
            class:active={study.selectedId === chapter.id}
            class:invalid={chapter.status.state === 'invalid'}
            onclick={() => study.select(chapter.id)}
            title={chapter.path}
          >
            <span class="dot" aria-hidden="true"></span>
            <span class="ordinal">{String(chapter.ordinal).padStart(2, '0')}</span>
            <span class="label">{chapter.title ?? chapter.id}</span>
            <span class="sr-only">{badge(chapter)}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</nav>

<style>
  .chapters {
    display: flex;
    flex-direction: column;
    min-height: 0;
    height: 100%;
  }

  .pane-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0.75rem 0.9rem 0.5rem;
    font-size: 0.7rem;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .head-right {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }

  .count {
    font-variant-numeric: tabular-nums;
    font-weight: 500;
    letter-spacing: 0;
  }

  .collapse {
    font: inherit;
    font-size: 0.78rem;
    line-height: 1;
    color: var(--muted);
    background: none;
    border: 1px solid transparent;
    border-radius: 5px;
    padding: 0.12rem 0.3rem;
    cursor: pointer;
  }

  .collapse:hover {
    color: var(--text);
    background: var(--hover);
    border-color: var(--border);
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0 0.4rem 0.6rem;
    overflow-y: auto;
    min-height: 0;
  }

  .row {
    display: grid;
    grid-template-columns: 8px 2ch 1fr;
    align-items: center;
    gap: 0.55rem;
    width: 100%;
    padding: 0.42rem 0.5rem;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--text);
    font: inherit;
    font-size: 0.86rem;
    text-align: left;
    cursor: pointer;
  }

  .row:hover {
    background: var(--hover);
  }

  .row.active {
    background: var(--selected);
    border-color: var(--border-strong);
  }

  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--ok);
  }

  .row.invalid .dot {
    background: var(--danger);
  }

  .ordinal {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    font-size: 0.78rem;
  }

  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .hint {
    margin: 0;
    padding: 0.25rem 0.9rem;
    color: var(--muted);
    font-size: 0.82rem;
    line-height: 1.45;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
    white-space: nowrap;
  }
</style>
