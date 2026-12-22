<script lang="ts">
  import { agentRunView, presentRun } from '../api'
  import { activity } from '../activity.svelte'
  import { STAGE_LABELS, study, type Stage } from '../study.svelte'
  import { STAGE_PINNED, ui } from '../ui.svelte'

  let disabled = $derived(study.selected === null)
  let presentRunning = $state(false)
  let decisionsRunning = $state(false)

  let dragFrom = $state<number | null>(null)
  let dragOver = $state<number | null>(null)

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

  function running(stage: Stage): boolean {
    return (
      activity.isRunning(stage) ||
      (stage === 'present' && presentRunning) ||
      (stage === 'decisions' && decisionsRunning)
    )
  }

  function onDragStart(event: DragEvent, index: number): void {
    dragFrom = index
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'move'
      // Firefox refuses to start a drag without payload.
      event.dataTransfer.setData('text/plain', String(index))
    }
  }

  function onDragOver(event: DragEvent, index: number): void {
    if (dragFrom === null) return
    event.preventDefault()
    dragOver = index
  }

  function onDrop(event: DragEvent, index: number): void {
    event.preventDefault()
    if (dragFrom !== null) ui.moveStage(dragFrom, index)
    dragFrom = null
    dragOver = null
  }

  function onDragEnd(): void {
    dragFrom = null
    dragOver = null
  }

  /** Alt+←/→ moves the focused tab, so the order is not mouse-only. */
  function onKey(event: KeyboardEvent, index: number): void {
    if (!event.altKey) return
    if (event.key === 'ArrowLeft') {
      event.preventDefault()
      ui.moveStage(index, index - 1)
    } else if (event.key === 'ArrowRight') {
      event.preventDefault()
      ui.moveStage(index, index + 1)
    }
  }
</script>

<div class="tabs" role="tablist" aria-label="Chapter stage">
  {#each ui.stageOrder as stage, index (stage)}
    {@const isActive = study.stage === stage}
    {@const busy = running(stage)}
    <button
      type="button"
      role="tab"
      aria-selected={isActive}
      aria-label={busy
        ? `${STAGE_LABELS[stage]} — running`
        : `${STAGE_LABELS[stage]} (Alt+Left or Alt+Right to move)`}
      class:active={isActive}
      class:dragging={dragFrom === index}
      class:drop-target={dragOver === index && dragFrom !== index}
      {disabled}
      draggable={!disabled}
      data-stage={stage}
      ondragstart={(event) => onDragStart(event, index)}
      ondragover={(event) => onDragOver(event, index)}
      ondrop={(event) => onDrop(event, index)}
      ondragend={onDragEnd}
      onkeydown={(event) => onKey(event, index)}
      onclick={() => study.setStage(stage)}
    >
      {STAGE_LABELS[stage]}
      {#if busy}
        <span class="spinner" aria-hidden="true" title="A process is running"></span>
      {/if}
    </button>
  {/each}

  <span class="spacer" aria-hidden="true"></span>

  {#each STAGE_PINNED as stage, index (stage)}
    {@const isActive = study.stage === stage}
    {@const busy = running(stage)}
    <button
      type="button"
      role="tab"
      aria-selected={isActive}
      aria-label={busy ? `${STAGE_LABELS[stage]} — running` : STAGE_LABELS[stage]}
      class:active={isActive}
      class:pinned={true}
      class:pinned-first={index === 0}
      {disabled}
      data-stage={stage}
      onclick={() => study.setStage(stage)}
    >
      {STAGE_LABELS[stage]}
      {#if busy}
        <span class="spinner" aria-hidden="true" title="A process is running"></span>
      {/if}
    </button>
  {/each}
</div>

<style>
  .tabs {
    display: flex;
    align-items: stretch;
    flex-wrap: wrap;
    gap: 2px;
    padding: 0.35rem 0.5rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel-alt);
    overflow: visible;
  }

  .spacer {
    flex: 1 1 auto;
    min-width: 0.75rem;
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

  button[draggable='true'] {
    cursor: grab;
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

  button.pinned {
    border-color: var(--border);
  }

  button.pinned-first {
    margin-left: auto;
  }

  button.dragging {
    opacity: 0.45;
  }

  button.drop-target {
    border-color: var(--accent);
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
