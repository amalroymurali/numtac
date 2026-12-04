<script lang="ts">
  import { onMount } from 'svelte'
  import { initialStudy } from './lib/api'
  import AgentPanel from './lib/components/AgentPanel.svelte'
  import ChapterList from './lib/components/ChapterList.svelte'
  import StagePane from './lib/components/StagePane.svelte'
  import StageTabs from './lib/components/StageTabs.svelte'
  import { docs } from './lib/docs.svelte'
  import { study } from './lib/study.svelte'

  async function onKeydown(event: KeyboardEvent) {
    if (!event.metaKey) return
    const key = event.key.toLowerCase()

    if (key === 'o') {
      event.preventDefault()
      await study.chooseRoot()
      return
    }

    if (key === 's') {
      const chapter = study.selected
      if (!chapter) return
      event.preventDefault()
      await docs.save(chapter.id, study.stage)
      return
    }

    if (key === 'r' && study.index) {
      event.preventDefault()
      if (docs.hasDirty()) {
        study.error = 'Save or reload the edited document before rescanning the study.'
        return
      }
      await study.reload()
    }
  }

  let studyName = $derived(study.index?.name ?? 'No study open')
  let agentOpen = $state(false)

  // `NumTacStudio.app --args <study-root>` opens a study without the picker.
  onMount(() => {
    void (async () => {
      try {
        const root = await initialStudy()
        if (root) await study.load(root)
      } catch {
        // Running in a plain browser (demo harness): no backend, nothing to do.
      }
    })()
  })

  /** Middle-truncates long paths so both the root and the leaf stay visible. */
  function shortPath(path: string, max = 72): string {
    if (path.length <= max) return path
    const head = Math.ceil((max - 1) / 2)
    const tail = Math.floor((max - 1) / 2)
    return `${path.slice(0, head)}…${path.slice(-tail)}`
  }
</script>

<svelte:window onkeydown={onKeydown} />

<div class="app">
  <header class="titlebar" data-tauri-drag-region="deep">
    <div class="brand">
      <span class="mark" aria-hidden="true"></span>
      <span class="product">NumTacStudio</span>
      <span class="sep">/</span>
      <span class="study" title={study.index?.root ?? ''}>{studyName}</span>
    </div>

    <div class="actions">
      <button
        type="button"
        class="ghost agent"
        disabled={!study.selected || study.busy}
        title="Send the six chapter documents to a coding agent"
        onclick={() => (agentOpen = true)}
      >
        <span class="spark" aria-hidden="true">✦</span> Agent…
      </button>
      <button type="button" class="ghost" disabled={!study.index || study.busy} onclick={() => study.reload()}>
        Rescan
      </button>
      <button type="button" class="primary" disabled={study.busy} onclick={() => study.chooseRoot()}>
        {study.busy ? 'Scanning…' : 'Open Study…'}
      </button>
    </div>
  </header>

  {#if study.error}
    <div class="banner" role="alert">
      <span>{study.error}</span>
      <button type="button" class="ghost small" onclick={() => (study.error = null)}>Dismiss</button>
    </div>
  {/if}

  {#if study.index && study.index.warnings.length > 0}
    <div class="banner warn" role="status">
      <span>{study.index.warnings.join(' · ')}</span>
    </div>
  {/if}

  <div class="body">
    <aside class="left">
      <ChapterList />
    </aside>
    <main class="center">
      <StageTabs />
      <StagePane />
    </main>
  </div>

  <footer class="statusbar">
    {#if study.index}
      <span class="path" title={study.index.root}>{shortPath(study.index.root)}</span>
      <span class="spacer"></span>
      <span>{study.validCount} valid</span>
      {#if study.invalidCount > 0}
        <span class="bad">{study.invalidCount} invalid</span>
      {/if}
    {:else}
      <span class="muted">Phase 0 — skeleton, chapter discovery and closed-schema validation.</span>
    {/if}
  </footer>

  <AgentPanel bind:open={agentOpen} />
</div>

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: 100vh;
    overflow: hidden;
  }

  .titlebar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.55rem 0.85rem 0.55rem 5.2rem; /* room for macOS traffic lights */
    border-bottom: 1px solid var(--border);
    background: var(--panel);
    -webkit-user-select: none;
    user-select: none;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-width: 0;
    font-size: 0.85rem;
  }

  .mark {
    width: 14px;
    height: 14px;
    border-radius: 4px;
    background: linear-gradient(160deg, var(--accent), var(--accent-2));
    flex: none;
  }

  .product {
    font-weight: 600;
    letter-spacing: 0.01em;
  }

  .sep {
    color: var(--muted);
  }

  .study {
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .actions {
    display: flex;
    gap: 0.4rem;
    flex: none;
  }

  button {
    font: inherit;
    font-size: 0.8rem;
    border-radius: 6px;
    padding: 0.3rem 0.7rem;
    cursor: pointer;
    border: 1px solid var(--border-strong);
    background: var(--panel);
    color: var(--text);
  }

  button:hover:not(:disabled) {
    background: var(--hover);
  }

  button:disabled {
    opacity: 0.45;
    cursor: default;
  }

  button.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: #fff;
    font-weight: 500;
  }

  button.primary:hover:not(:disabled) {
    filter: brightness(1.06);
  }

  button.ghost {
    background: transparent;
  }

  button.agent {
    border-color: color-mix(in srgb, var(--accent) 45%, var(--border-strong));
  }

  .spark {
    color: var(--accent);
    font-size: 0.85em;
    margin-right: 0.15rem;
  }

  button.small {
    padding: 0.15rem 0.5rem;
    font-size: 0.75rem;
  }

  .banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.45rem 0.9rem;
    font-size: 0.8rem;
    background: color-mix(in srgb, var(--danger) 12%, var(--panel));
    border-bottom: 1px solid color-mix(in srgb, var(--danger) 35%, var(--border));
    color: var(--text);
  }

  .banner.warn {
    background: color-mix(in srgb, var(--warn) 14%, var(--panel));
    border-bottom-color: color-mix(in srgb, var(--warn) 40%, var(--border));
  }

  .body {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 15rem 1fr;
  }

  .left {
    min-height: 0;
    border-right: 1px solid var(--border);
    background: var(--panel-alt);
    overflow: hidden;
  }

  .center {
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg);
  }

  .statusbar {
    display: flex;
    align-items: center;
    gap: 0.85rem;
    padding: 0.3rem 0.9rem;
    border-top: 1px solid var(--border);
    background: var(--panel);
    font-size: 0.72rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 60%;
  }

  .spacer {
    flex: 1;
  }

  .bad {
    color: var(--danger);
    font-weight: 600;
  }

  .muted {
    color: var(--muted);
  }
</style>
