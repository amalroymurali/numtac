<script lang="ts">
  import { untrack } from 'svelte'
  import type { ChapterEntry, FigureCheck } from '../api'
  import { docs } from '../docs.svelte'

  let { chapter }: { chapter: ChapterEntry } = $props()

  let entry = $derived(docs.peek(chapter.id, 'results'))
  let report = $derived(entry?.provenance ?? null)
  let checking = $state(false)

  // Per-figure choice for the "name this dump" helper, keyed by figure line.
  let chosen = $state<Record<number, string>>({})

  // Fetch once per chapter, as soon as the document is loaded. `requestedFor`
  // is deliberately not reactive: it must not re-trigger the effect.
  let requestedFor = ''

  $effect(() => {
    const target = chapter
    const current = docs.peek(target.id, 'results')
    if (current?.provenance) return
    if (requestedFor === target.id) return
    if (!current || current.status !== 'ready') return

    requestedFor = target.id
    untrack(() => {
      void docs.refreshProvenance(target.id, 'results')
    })
  })

  async function recheck(): Promise<void> {
    checking = true
    try {
      await docs.refreshProvenance(chapter.id, 'results')
    } finally {
      checking = false
    }
  }

  function applyFix(figure: FigureCheck): void {
    const file = chosen[figure.line]
    const current = docs.peek(chapter.id, 'results')
    if (!file || !current) return

    const addition = ` (data: \`${file}\`)`
    const next =
      current.buffer.slice(0, figure.captionSpan.start) +
      figure.caption +
      addition +
      current.buffer.slice(figure.captionSpan.end)

    docs.applyEdit(chapter.id, 'results', next)
  }

  function short(text: string, max = 150): string {
    return text.length > max ? `${text.slice(0, max)}…` : text
  }
</script>

<div class="provenance">
  <header class="panel-head">
    <h3>Provenance</h3>
    {#if report}
      <span class="pill ok">{report.okCount} ok</span>
      {#if report.problemCount > 0}
        <span class="pill bad">{report.problemCount} problem{report.problemCount === 1 ? '' : 's'}</span>
      {/if}
    {/if}
    <span class="spacer"></span>
    {#if entry?.dirty}
      <span class="hint">edited since the last check</span>
    {/if}
    <button type="button" class="ghost" disabled={checking} onclick={recheck}>
      {checking ? 'Checking…' : 'Re-check'}
    </button>
  </header>

  <div class="body">
    {#if !report}
      <p class="note">Checking figures…</p>
    {:else if report.figures.length === 0}
      <p class="note">
        No figures found in <code>results.qmd</code>. Use
        <code>![caption](plots/file.html)</code> and name the data dump in the
        caption.
      </p>
    {:else}
      <ul class="figures">
        {#each report.figures as figure (figure.captionSpan.start)}
          <li class:bad={!figure.ok}>
            <div class="row">
              <span class="dot" aria-hidden="true"></span>
              <span class="id">{figure.id ?? `line ${figure.line}`}</span>
              <span class="caption" title={figure.caption}>{short(figure.caption)}</span>
            </div>

            <div class="links">
              <span class="link" class:missing={!figure.plotFile}>
                <span class="key">plot</span>
                <code>{figure.plotFile ?? figure.plotRaw ?? '—'}</code>
              </span>
              <span class="link" class:missing={!figure.dataFile}>
                <span class="key">data</span>
                <code>{figure.dataFile ?? figure.dataRaw ?? 'not named'}</code>
              </span>
            </div>

            {#if figure.problems.length > 0}
              <ul class="problems">
                {#each figure.problems as problem (problem)}
                  <li>{problem}</li>
                {/each}
              </ul>
            {/if}

            {#if !figure.dataRaw && report.dataFiles.length > 0 && !entry?.dirty}
              <div class="fix">
                <span class="key">fix</span>
                <select bind:value={chosen[figure.line]}>
                  <option value="">choose a data file…</option>
                  {#each report.dataFiles as file (file)}
                    <option value={file}>{file}</option>
                  {/each}
                </select>
                <button
                  type="button"
                  disabled={!chosen[figure.line]}
                  onclick={() => applyFix(figure)}
                >Name this dump</button>
              </div>
            {/if}
          </li>
        {/each}
      </ul>

      {#if report.unreferencedPlots.length > 0}
        <section class="unreferenced">
          <h4>Plots not referenced by any figure</h4>
          <ul>
            {#each report.unreferencedPlots as plot (plot)}
              <li><code>{plot}</code></li>
            {/each}
          </ul>
        </section>
      {/if}
    {/if}
  </div>
</div>

<style>
  .provenance {
    height: 100%;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .panel-head {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    padding: 0.3rem 0.7rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel-alt);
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

  .spacer {
    flex: 1;
  }

  .hint {
    font-size: 0.7rem;
    color: var(--warn);
  }

  .pill {
    font-size: 0.66rem;
    padding: 0 0.4rem;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .pill.ok {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 45%, var(--border));
  }

  .pill.bad {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 45%, var(--border));
  }

  .ghost {
    font: inherit;
    font-size: 0.72rem;
    color: var(--text);
    background: none;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.12rem 0.5rem;
    cursor: pointer;
  }

  .ghost:hover:not(:disabled) {
    background: var(--hover);
  }

  .ghost:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0.5rem 0.7rem 2rem;
  }

  .note {
    margin: 0;
    padding: 0.4rem 0;
    font-size: 0.8rem;
    line-height: 1.5;
    color: var(--muted);
  }

  .figures {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  .figures > li {
    border: 1px solid var(--border);
    border-left: 3px solid var(--ok);
    border-radius: 6px;
    padding: 0.45rem 0.6rem;
    background: var(--panel);
  }

  .figures > li.bad {
    border-left-color: var(--danger);
  }

  .row {
    display: flex;
    align-items: baseline;
    gap: 0.45rem;
  }

  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--ok);
    flex: none;
    align-self: center;
  }

  li.bad .dot {
    background: var(--danger);
  }

  .id {
    font-family: var(--mono);
    font-size: 0.7rem;
    color: var(--muted);
    flex: none;
  }

  .caption {
    font-size: 0.78rem;
    line-height: 1.4;
    color: var(--text);
  }

  .links {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem 0.9rem;
    margin-top: 0.3rem;
  }

  .link {
    display: inline-flex;
    align-items: baseline;
    gap: 0.35rem;
    font-size: 0.72rem;
    color: var(--muted);
  }

  .key {
    font-size: 0.62rem;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .link code {
    font-family: var(--mono);
    font-size: 0.72rem;
    color: var(--text);
  }

  .link.missing code {
    color: var(--danger);
  }

  .problems {
    margin: 0.35rem 0 0;
    padding-left: 1rem;
    font-size: 0.72rem;
    line-height: 1.5;
    color: var(--danger);
  }

  .fix {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    margin-top: 0.4rem;
  }

  .fix select {
    font: inherit;
    font-size: 0.72rem;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.1rem 0.3rem;
    max-width: 16rem;
  }

  .fix button {
    font: inherit;
    font-size: 0.72rem;
    color: var(--text);
    background: var(--panel-alt);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.12rem 0.5rem;
    cursor: pointer;
  }

  .fix button:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .unreferenced {
    margin-top: 0.9rem;
  }

  .unreferenced h4 {
    margin: 0 0 0.3rem;
    font-size: 0.7rem;
    font-weight: 600;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .unreferenced ul {
    margin: 0;
    padding-left: 1rem;
    font-size: 0.72rem;
    color: var(--muted);
  }

  code {
    font-family: var(--mono);
  }
</style>
