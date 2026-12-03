<script lang="ts">
  import { STAGES, STAGE_LABELS, study, type Stage } from '../study.svelte'

  let disabled = $derived(study.selected === null)
</script>

<div class="tabs" role="tablist" aria-label="Chapter stage">
  {#each STAGES as stage (stage)}
    {@const isActive = study.stage === stage}
    <button
      type="button"
      role="tab"
      aria-selected={isActive}
      class:active={isActive}
      {disabled}
      onclick={() => study.setStage(stage as Stage)}
    >
      {STAGE_LABELS[stage]}
    </button>
  {/each}
</div>

<style>
  .tabs {
    display: flex;
    align-items: stretch;
    gap: 2px;
    padding: 0.35rem 0.5rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel-alt);
    overflow-x: auto;
  }

  button {
    appearance: none;
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 0.82rem;
    font-weight: 500;
    padding: 0.3rem 0.85rem;
    cursor: pointer;
    white-space: nowrap;
  }

  button:hover:not(:disabled) {
    background: var(--hover);
    color: var(--text);
  }

  button.active {
    background: var(--selected);
    border-color: var(--border-strong);
    color: var(--text);
  }

  button:disabled {
    opacity: 0.45;
    cursor: default;
  }
</style>
