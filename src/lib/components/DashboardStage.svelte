<script lang="ts">
  import type { ChapterEntry } from '../api'
  import { study } from '../study.svelte'

  let { chapter }: { chapter: ChapterEntry } = $props()

  let reloadKey = $state(0)
  let url = $derived(
    study.previewBaseUrl === null
      ? null
      : `${study.previewBaseUrl}/dashboard/${encodeURIComponent(chapter.id)}`,
  )

  function reload(): void {
    reloadKey += 1
  }
</script>

<div class="dashboard">
  <header class="panel-head">
    <h3>Dashboard</h3>
    <span class="badge">dashboard.html</span>
    <span class="spacer"></span>
    <span class="meta">{chapter.id}</span>
    <button type="button" class="ghost" onclick={reload}>Reload</button>
  </header>

  {#if url}
    <div class="frame">
      {#key reloadKey}
        <iframe src={url} title="Chapter dashboard" sandbox="allow-scripts allow-same-origin allow-popups"></iframe>
      {/key}
    </div>
  {:else}
    <p class="empty">The preview server is not running, so the dashboard cannot load.</p>
  {/if}

  <footer class="foot">
    The dashboard is <code>dashboard.html</code> in the chapter root. Ask the
    agent in ScratchPad to build or change it.
  </footer>
</div>

<style>
  .dashboard {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg);
  }

  .panel-head {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.3rem 0.7rem;
    background: var(--panel-alt);
    border-bottom: 1px solid var(--border);
    flex: none;
  }

  .panel-head h3 {
    margin: 0;
    font-size: 0.72rem;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .badge {
    font-size: 0.66rem;
    color: var(--muted);
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    padding: 0 0.4rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .spacer {
    flex: 1;
  }

  .meta {
    font-size: 0.7rem;
    color: var(--muted);
    font-family: var(--mono);
  }

  .ghost {
    font: inherit;
    font-size: 0.72rem;
    color: var(--text);
    background: none;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.14rem 0.55rem;
    cursor: pointer;
  }

  .ghost:hover {
    background: var(--hover);
  }

  .frame {
    flex: 1;
    min-height: 0;
    padding: 0.6rem;
  }

  iframe {
    width: 100%;
    height: 100%;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: #fff;
  }

  .foot {
    flex: none;
    padding: 0.35rem 0.7rem;
    border-top: 1px solid var(--border);
    font-size: 0.68rem;
    color: var(--muted);
  }

  code {
    font-family: var(--mono);
    font-size: 0.9em;
  }

  .empty {
    margin: auto;
    padding: 2rem;
    font-size: 0.85rem;
    color: var(--muted);
  }
</style>
