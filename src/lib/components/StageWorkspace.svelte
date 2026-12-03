<script lang="ts">
  import { untrack } from 'svelte'
  import type { ChapterEntry } from '../api'
  import { docs } from '../docs.svelte'
  import type { Stage } from '../stages'
  import PreviewPane from './PreviewPane.svelte'
  import QmdEditor from './QmdEditor.svelte'

  let { chapter, stage }: { chapter: ChapterEntry; stage: Stage } = $props()

  let entry = $derived(docs.peek(chapter.id, stage))

  $effect(() => {
    const target = chapter
    const currentStage = stage
    // Loading reads and writes the docs cache; keep that out of the effect's
    // dependency set so it cannot re-trigger itself.
    untrack(() => {
      void docs.load(target, currentStage)
    })
  })

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} kB`
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  }
</script>

<div class="workspace">
  <div class="docbar">
    <span class="file">{stage}.qmd</span>
    {#if entry?.file}
      <span class="meta">{formatBytes(entry.file.bytes)}</span>
    {/if}
    <span class="spacer"></span>
    <span class="badge">source · read-only</span>
  </div>

  {#if !entry || entry.status === 'loading'}
    <div class="state">Loading {stage}.qmd…</div>
  {:else if entry.status === 'error'}
    <div class="state error">{entry.error}</div>
  {:else if entry.file}
    <div class="split">
      <div class="pane editor">
        <QmdEditor text={entry.file.text} docKey={entry.key} />
      </div>
      <div class="pane preview">
        <PreviewPane {chapter} {stage} text={entry.file.text} />
      </div>
    </div>
  {/if}
</div>

<style>
  .workspace {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .docbar {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    padding: 0.22rem 0.7rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel);
    font-size: 0.72rem;
    color: var(--muted);
    flex: none;
  }

  .file {
    font-family: var(--mono);
    color: var(--text);
  }

  .meta {
    font-variant-numeric: tabular-nums;
  }

  .spacer {
    flex: 1;
  }

  .badge {
    font-size: 0.66rem;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }

  .split {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 1fr 1fr;
  }

  .pane {
    min-height: 0;
    min-width: 0;
  }

  .pane.editor {
    border-right: 1px solid var(--border);
    background: var(--panel-alt);
    overflow: hidden;
  }

  .pane.preview {
    display: flex;
    flex-direction: column;
  }

  .state {
    margin: auto;
    padding: 2rem;
    font-size: 0.85rem;
    color: var(--muted);
  }

  .state.error {
    color: var(--danger);
  }
</style>
