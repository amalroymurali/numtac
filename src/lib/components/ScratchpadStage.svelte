<script lang="ts">
  import type { ChapterEntry } from '../api'
  import ChatPanel from './ChatPanel.svelte'
  import ProseStage from './ProseStage.svelte'

  let { chapter }: { chapter: ChapterEntry } = $props()

  let tab = $state<'notes' | 'chat'>('notes')
</script>

<div class="scratchpad">
  <div class="mode-tabs" role="tablist" aria-label="ScratchPad mode">
    <button
      type="button"
      role="tab"
      aria-selected={tab === 'notes'}
      class:active={tab === 'notes'}
      onclick={() => (tab = 'notes')}
    >Notes</button>
    <button
      type="button"
      role="tab"
      aria-selected={tab === 'chat'}
      class:active={tab === 'chat'}
      onclick={() => (tab = 'chat')}
    ><span class="spark" aria-hidden="true">✦</span> Chat</button>
  </div>

  {#if tab === 'notes'}
    <ProseStage {chapter} stage="scratchpad" />
  {:else}
    <ChatPanel {chapter} />
  {/if}
</div>

<style>
  .scratchpad {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .mode-tabs {
    display: flex;
    gap: 1px;
    padding: 0.22rem 0.55rem 0;
    background: var(--panel-alt);
    border-bottom: 1px solid var(--border);
    flex: none;
  }

  .mode-tabs button {
    appearance: none;
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    font: inherit;
    font-size: 0.72rem;
    color: var(--muted);
    background: none;
    border: 1px solid transparent;
    border-bottom: none;
    border-radius: 5px 5px 0 0;
    padding: 0.28rem 0.75rem;
    cursor: pointer;
  }

  .mode-tabs button:hover {
    color: var(--text);
    background: var(--hover);
  }

  .mode-tabs button.active {
    color: var(--text);
    background: var(--panel);
    border-color: var(--border);
    margin-bottom: -1px;
  }

  .spark {
    color: var(--accent);
    font-size: 0.8em;
  }
</style>
