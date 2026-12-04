<script lang="ts">
  import type { ExecutionEntry } from '../api'
  import { renderQmd } from '../markdown/render'
  import { study } from '../study.svelte'

  let { entries, chapterId }: { entries: ExecutionEntry[]; chapterId: string } = $props()

  function html(text: string): string {
    const base = study.previewBaseUrl
    const id = chapterId
    return renderQmd(text, {
      resolvePlot: (relative) => {
        if (base === null || !relative.startsWith('plots/')) return null
        const rest = relative.slice('plots/'.length)
        const encoded = rest.split('/').map(encodeURIComponent).join('/')
        return `${base}/plots/${encodeURIComponent(id)}/${encoded}`
      },
    })
  }

  function formatDuration(ms: number | null): string {
    if (ms === null) return '—'
    if (ms < 1000) return `${ms} ms`
    if (ms < 60_000) return `${(ms / 1000).toFixed(1)} s`
    return `${Math.floor(ms / 60_000)}m ${Math.round((ms % 60_000) / 1000)}s`
  }

  function formatTime(value: string): string {
    const date = new Date(value)
    return Number.isNaN(date.getTime())
      ? value
      : date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
  }
</script>

{#if entries.length === 0}
  <p class="empty">
    No post-execute entries yet. A build decision gets one when the signed queue
    is executed.
  </p>
{:else}
  <ol class="exec-list">
    {#each entries as entry (entry.line)}
      <li class="exec">
        <header class="exec-head">
          <span class="kind">{entry.kind}</span>
          <span class="status" class:ok={entry.status === 'ok'}>{entry.status}</span>
          <span class="time">{formatTime(entry.timestamp)}</span>
          {#if entry.agent}
            <span class="meta">{entry.agent}{#if entry.model} · {entry.model}{/if}</span>
          {/if}
          <span class="meta">{formatDuration(entry.durationMs)}</span>
          {#if entry.cost !== null}
            <span class="meta">${entry.cost.toFixed(4)}</span>
          {/if}
          <span class="spacer"></span>
          <span class="line">line {entry.line}</span>
        </header>

        {#if entry.task}
          <p class="task">{entry.task}</p>
        {/if}
        {#if entry.command}
          <p class="command"><code>{entry.command}</code></p>
        {/if}

        {#if entry.toolCalls.length > 0}
          <details class="tools">
            <summary>
              {entry.toolCalls.length} tool call{entry.toolCalls.length === 1 ? '' : 's'}
            </summary>
            <ul>
              {#each entry.toolCalls as call, index (call.tool + index)}
                <li>
                  <div class="tool-head">
                    <code>{call.tool}</code>
                    <span class="tool-status">{call.status}</span>
                  </div>
                  <div class="io">
                    {call.input}{#if call.output}<span class="arrow"> → </span>{call.output}{/if}
                  </div>
                </li>
              {/each}
            </ul>
          </details>
        {/if}

        {#if entry.output}
          <div class="output">{@html html(entry.output)}</div>
        {:else}
          <p class="no-output">No text output recorded.</p>
        {/if}

        {#if entry.stderr}
          <pre class="stderr">{entry.stderr}</pre>
        {/if}
      </li>
    {/each}
  </ol>
{/if}

<style>
  .empty {
    margin: 0;
    padding: 0.7rem;
    font-size: 0.78rem;
    color: var(--muted);
  }

  .exec-list {
    list-style: none;
    margin: 0;
    padding: 0.55rem 0.7rem 0.8rem;
    display: flex;
    flex-direction: column;
    gap: 0.55rem;
  }

  .exec {
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--panel);
    padding: 0.45rem 0.6rem;
  }

  .exec-head {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 0.4rem;
    font-size: 0.7rem;
    color: var(--muted);
  }

  .kind {
    font-family: var(--mono);
    font-size: 0.66rem;
    color: var(--text);
    text-transform: lowercase;
  }

  .status {
    font-size: 0.64rem;
    letter-spacing: 0.04em;
    padding: 0 0.35rem;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    color: var(--muted);
  }

  .status.ok {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 45%, var(--border));
    background: color-mix(in srgb, var(--ok) 10%, transparent);
  }

  .time {
    font-family: var(--mono);
    font-size: 0.66rem;
  }

  .meta {
    font-size: 0.66rem;
  }

  .spacer {
    flex: 1;
  }

  .line {
    font-family: var(--mono);
    font-size: 0.62rem;
    color: var(--muted);
  }

  .task {
    margin: 0.35rem 0 0;
    font-size: 0.76rem;
    line-height: 1.5;
    color: var(--text);
  }

  .command {
    margin: 0.35rem 0 0;
    font-size: 0.72rem;
  }

  .command code {
    font-family: var(--mono);
    color: var(--text);
    background: var(--code-bg);
    border-radius: 3px;
    padding: 0.05em 0.25em;
  }

  .tools {
    margin-top: 0.4rem;
    font-size: 0.7rem;
    color: var(--muted);
  }

  .tools summary {
    cursor: pointer;
    width: fit-content;
  }

  .tools ul {
    list-style: none;
    margin: 0.3rem 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.22rem;
    max-height: 12rem;
    overflow-y: auto;
  }

  .tools li {
    padding: 0.25rem 0.4rem;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg);
  }

  .tool-head {
    display: flex;
    align-items: baseline;
    gap: 0.35rem;
  }

  .tool-head code {
    font-family: var(--mono);
    color: var(--text);
    font-size: 0.68rem;
  }

  .tool-status {
    font-size: 0.6rem;
    color: var(--muted);
    border: 1px solid var(--border);
    border-radius: 999px;
    padding: 0 0.28rem;
  }

  .io {
    margin-top: 0.1rem;
    font-family: var(--mono);
    font-size: 0.64rem;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }

  .arrow {
    color: var(--muted);
  }

  .output {
    margin-top: 0.45rem;
    max-height: 20rem;
    overflow: auto;
    padding: 0.45rem 0.55rem;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--bg);
    font-size: 0.78rem;
    line-height: 1.55;
  }

  .output :global(p) {
    margin: 0.3em 0;
  }

  .output :global(p:first-child) {
    margin-top: 0;
  }

  .output :global(p:last-child) {
    margin-bottom: 0;
  }

  .output :global(pre) {
    overflow-x: auto;
    padding: 0.45rem;
    border-radius: 4px;
    background: var(--code-bg);
    font-size: 0.74rem;
  }

  .output :global(code) {
    font-family: var(--mono);
    font-size: 0.88em;
    background: var(--code-bg);
    border-radius: 3px;
    padding: 0.05em 0.22em;
  }

  .output :global(pre code) {
    background: none;
    padding: 0;
  }

  .output :global(table) {
    border-collapse: collapse;
    margin: 0.4em 0;
    font-size: 0.9em;
  }

  .output :global(th),
  .output :global(td) {
    border: 1px solid var(--border-strong);
    padding: 0.2em 0.45em;
  }

  .no-output {
    margin: 0.35rem 0 0;
    font-size: 0.7rem;
    color: var(--muted);
  }

  .stderr {
    margin: 0.45rem 0 0;
    max-height: 10rem;
    overflow: auto;
    padding: 0.4rem 0.5rem;
    border: 1px solid color-mix(in srgb, var(--danger) 30%, var(--border));
    border-radius: 4px;
    background: color-mix(in srgb, var(--danger) 6%, var(--bg));
    font-family: var(--mono);
    font-size: 0.68rem;
    color: var(--danger);
  }
</style>
