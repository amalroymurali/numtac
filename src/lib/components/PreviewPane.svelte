<script lang="ts">
  import type { ChapterEntry } from '../api'
  import type { Stage } from '../stages'
  import { study } from '../study.svelte'
  import PlotsPanel from './PlotsPanel.svelte'
  import ProvenancePanel from './ProvenancePanel.svelte'
  import QmdPreview from './QmdPreview.svelte'

  let { chapter, stage, text }: { chapter: ChapterEntry; stage: Stage; text: string } =
    $props()

  let hasPlots = $derived(stage === 'results' || stage === 'present')
  let hasProvenance = $derived(stage === 'results')
  let activeTab = $derived(
    hasPlots || hasProvenance ? study.rightPane : 'preview',
  )
</script>

<div class="pane">
  <header class="pane-head">
    <div class="tabs" role="tablist" aria-label="Right pane">
      <button
        type="button"
        role="tab"
        aria-selected={activeTab === 'preview'}
        class:active={activeTab === 'preview'}
        onclick={() => study.setRightPane('preview')}>Preview</button
      >
      {#if hasPlots}
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === 'plots'}
          class:active={activeTab === 'plots'}
          onclick={() => study.setRightPane('plots')}>Plots</button
        >
      {/if}
      {#if hasProvenance}
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === 'provenance'}
          class:active={activeTab === 'provenance'}
          onclick={() => study.setRightPane('provenance')}>Provenance</button
        >
      {/if}
    </div>
    <span class="badge">read-only</span>
  </header>

  <div class="body">
    {#if activeTab === 'plots'}
      <PlotsPanel chapterId={chapter.id} chapterPath={chapter.path} />
    {:else if activeTab === 'provenance'}
      <ProvenancePanel {chapter} />
    {:else}
      <QmdPreview {text} chapterId={chapter.id} chapterPath={chapter.path} />
    {/if}
  </div>
</div>

<style>
  .pane {
    height: 100%;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .pane-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    padding: 0.25rem 0.55rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel-alt);
    flex: none;
  }

  .tabs {
    display: flex;
    gap: 2px;
  }

  .tabs button {
    font: inherit;
    font-size: 0.74rem;
    color: var(--muted);
    background: none;
    border: 1px solid transparent;
    border-radius: 5px;
    padding: 0.16rem 0.55rem;
    cursor: pointer;
  }

  .tabs button:hover {
    background: var(--hover);
    color: var(--text);
  }

  .tabs button.active {
    background: var(--selected);
    border-color: var(--border-strong);
    color: var(--text);
  }

  .badge {
    font-size: 0.66rem;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .body {
    flex: 1;
    min-height: 0;
  }
</style>
