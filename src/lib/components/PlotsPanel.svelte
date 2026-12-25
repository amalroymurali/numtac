<script lang="ts">
  import { listPlots, revealPlot, type PlotEntry } from '../api'
  import { describeError } from '../errors'
  import { study } from '../study.svelte'

  let { chapterId, chapterPath }: { chapterId: string; chapterPath: string } = $props()

  let entries = $state<PlotEntry[]>([])
  let error = $state<string | null>(null)
  let loading = $state(false)
  let selected = $state<string | null>(null)
  let actionError = $state<string | null>(null)
  let notice = $state<string | null>(null)
  let revealing = $state(false)

  // Non-reactive mirror of `selected`, so the loading effect does not depend on
  // the value it may itself set.
  let current: string | null = null

  $effect(() => {
    const path = chapterPath
    let cancelled = false

    loading = true
    error = null

    listPlots(path)
      .then((list) => {
        if (cancelled) return
        entries = list
        if (!current || !list.some((entry) => entry.name === current)) {
          current = list[0]?.name ?? null
          selected = current
        }
        loading = false
      })
      .catch((cause) => {
        if (cancelled) return
        entries = []
        error = describeError(cause)
        loading = false
      })

    return () => {
      cancelled = true
    }
  })

  let url = $derived.by(() => {
    const base = study.previewBaseUrl
    const name = selected
    // An empty base is valid: it means "same origin" (browser harness only).
    if (base === null || !name) return null
    const encoded = name.split('/').map(encodeURIComponent).join('/')
    return `${base}/plots/${encodeURIComponent(chapterId)}/${encoded}`
  })

  function choose(name: string) {
    current = name
    selected = name
    actionError = null
    notice = null
  }

  async function revealSelected(): Promise<void> {
    const name = selected
    if (!name || revealing) return
    revealing = true
    actionError = null
    notice = null
    try {
      await revealPlot(chapterPath, name)
      notice = `Revealed plots/${name} in the file manager`
    } catch (cause) {
      actionError = describeError(cause)
    } finally {
      revealing = false
    }
  }
</script>

<div class="plots">
  {#if error}
    <p class="note error">{error}</p>
  {:else if loading && entries.length === 0}
    <p class="note">Scanning plots/…</p>
  {:else if entries.length === 0}
    <p class="note">No files in <code>plots/</code> yet.</p>
  {:else}
    <ul class="list">
      {#each entries as entry (entry.name)}
        <li>
          <button
            type="button"
            class:active={selected === entry.name}
            onclick={() => choose(entry.name)}
            title={entry.name}
          >
            {entry.name}
          </button>
        </li>
      {/each}
    </ul>

    <div class="viewer">
      <div class="viewer-bar">
        <span class="viewer-name" title={selected ?? ''}>{selected}</span>
        <button
          type="button"
          class="reveal"
          disabled={!selected || revealing}
          title="Reveal this plot in the file manager"
          aria-label="Reveal plot in the file manager"
          onclick={() => void revealSelected()}
        >📁 Reveal in file manager</button
        >
      </div>
      {#if actionError}
        <p class="note error" role="alert">{actionError}</p>
      {:else if notice}
        <p class="note ok" role="status">{notice}</p>
      {/if}
      <div class="frame">
        {#if url}
          <iframe
            src={url}
            title={selected ?? 'plot'}
            sandbox="allow-scripts allow-popups allow-downloads"
            referrerpolicy="no-referrer"
          ></iframe>
        {:else}
          <p class="note">Preview server unavailable.</p>
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .plots {
    height: 100%;
    min-height: 0;
    display: grid;
    grid-template-columns: 13rem 1fr;
  }

  .list {
    list-style: none;
    margin: 0;
    padding: 0.4rem;
    border-right: 1px solid var(--border);
    overflow-y: auto;
    min-height: 0;
  }

  .list button {
    width: 100%;
    text-align: left;
    font: inherit;
    font-size: 0.78rem;
    font-family: var(--mono);
    color: var(--text);
    background: none;
    border: 1px solid transparent;
    border-radius: 5px;
    padding: 0.3rem 0.45rem;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .list button:hover {
    background: var(--hover);
  }

  .list button.active {
    background: var(--selected);
    border-color: var(--border-strong);
  }

  .viewer {
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .viewer-bar {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    padding: 0.3rem 0.45rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel-alt);
  }

  .viewer-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--mono);
    font-size: 0.72rem;
    color: var(--muted);
  }

  .reveal {
    flex: none;
    font: inherit;
    font-size: 0.72rem;
    color: var(--text);
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.18rem 0.45rem;
    cursor: pointer;
    white-space: nowrap;
  }

  .reveal:hover:not(:disabled) {
    background: var(--hover);
  }

  .reveal:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .frame {
    flex: 1;
    min-height: 0;
    background: #fff;
  }

  .frame iframe {
    width: 100%;
    height: 100%;
    border: none;
    display: block;
  }

  .note {
    margin: 0;
    padding: 1rem;
    font-size: 0.82rem;
    color: var(--muted);
  }

  .note.error {
    color: var(--danger);
  }

  .note.ok {
    color: var(--muted);
  }

  code {
    font-family: var(--mono);
    font-size: 0.9em;
  }
</style>
