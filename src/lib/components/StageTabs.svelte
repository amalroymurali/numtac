<script lang="ts">
  import { agentRunView, presentRun } from '../api'
  import { activity } from '../activity.svelte'
  import { STAGES, STAGE_LABELS, study, type Stage } from '../study.svelte'

  let disabled = $derived(study.selected === null)
  let presentRunning = $state(false)
  let decisionsRunning = $state(false)

  // Keep the tab spinner honest when the scientist switches away from the
  // running panel: the stage component unmounts, but the backend run keeps
  // going. This poll is cheap — both commands read in-memory state.
  $effect(() => {
    const chapter = study.selected
    if (!chapter) {
      presentRunning = false
      decisionsRunning = false
      return
    }
    let stopped = false
    const poll = async () => {
      try {
        const [present, agent] = await Promise.all([
          presentRun(chapter.path),
          agentRunView(chapter.path),
        ])
        if (stopped) return
        presentRunning = present.status === 'running'
        decisionsRunning = agent.status === 'running'
      } catch {
        // Best effort; the stage's own poll reports the real error.
      }
    }
    void poll()
    const timer = setInterval(poll, 1000)
    return () => {
      stopped = true
      clearInterval(timer)
    }
  })
</script>

<div class="tabs" role="tablist" aria-label="Chapter stage">
  {#each STAGES as stage (stage)}
    {@const isActive = study.stage === stage}
    {@const running = activity.isRunning(stage as Stage) ||
      (stage === 'present' && presentRunning) ||
      (stage === 'decisions' && decisionsRunning)}
    <button
      type="button"
      role="tab"
      aria-selected={isActive}
      aria-label={running ? `${STAGE_LABELS[stage]} — running` : STAGE_LABELS[stage]}
      class:active={isActive}
      {disabled}
      onclick={() => study.setStage(stage as Stage)}
    >
      {STAGE_LABELS[stage]}
      {#if running}
        <span class="spinner" aria-hidden="true" title="A process is running"></span>
      {/if}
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
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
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

  .spinner {
    width: 10px;
    height: 10px;
    border: 1.5px solid color-mix(in srgb, currentColor 30%, transparent);
    border-top-color: currentColor;
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
    flex: none;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
