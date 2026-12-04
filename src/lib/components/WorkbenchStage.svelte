<script lang="ts">
  import { tick, untrack } from 'svelte'
  import {
    appendWorkbenchEntry,
    listDecisions,
    type ChapterEntry,
    type Decision,
  } from '../api'
  import { docs } from '../docs.svelte'
  import { describeError } from '../errors'
  import QmdPreview from './QmdPreview.svelte'

  let { chapter }: { chapter: ChapterEntry } = $props()

  let decisions = $state<Decision[]>([])
  let decisionsError = $state<string | null>(null)
  let note = $state('')
  let appending = $state(false)
  let appendError = $state<string | null>(null)
  let logBody = $state<HTMLDivElement>()

  let entry = $derived(docs.peek(chapter.id, 'workbench'))

  async function refresh(): Promise<void> {
    try {
      decisions = await listDecisions(chapter.path)
      decisionsError = null
    } catch (cause) {
      decisions = []
      decisionsError = describeError(cause)
    }
  }

  $effect(() => {
    const target = chapter
    untrack(() => {
      void docs.load(target, 'workbench')
      void refresh()
    })
  })

  async function append(): Promise<void> {
    const body = note.trim()
    if (!body || appending) return

    appending = true
    appendError = null
    try {
      await appendWorkbenchEntry(chapter.path, body)
      note = ''
      await docs.load(chapter, 'workbench', { force: true })
      await refresh()
      // Show the entry that was just appended.
      await tick()
      logBody?.querySelector('.preview-scroll')?.scrollTo({ top: 1e9 })
    } catch (cause) {
      appendError = describeError(cause)
    } finally {
      appending = false
    }
  }

  function short(value: string | null, length = 10): string {
    if (!value) return '—'
    return value.length > length ? `${value.slice(0, length)}…` : value
  }
</script>

<div class="workbench">
  <section class="decisions">
    <header class="panel-head">
      <h3>Decisions</h3>
      <span class="count">{decisions.length}</span>
      <span class="spacer"></span>
      <span class="hint">Signing arrives in phase 4</span>
    </header>

    {#if decisionsError}
      <p class="empty error">{decisionsError}</p>
    {:else if decisions.length === 0}
      <p class="empty">
        No decision blocks yet. They are parsed from <code>workbench.qmd</code>.
      </p>
    {:else}
      <div class="table-wrap">
        <table>
          <thead>
            <tr>
              <th>ID</th>
              <th>Timestamp</th>
              <th>Action</th>
              <th>Status</th>
              <th>Signature</th>
              <th>Actions</th>
            </tr>
          </thead>
          <tbody>
            {#each decisions as decision (decision.line)}
              <tr>
                <td class="mono">{short(decision.id)}</td>
                <td class="mono">{decision.timestamp ?? '—'}</td>
                <td class="action">{decision.action ?? decision.heading}</td>
                <td>
                  <span class="status" class:signed={decision.status === 'SIGNED'}>
                    {decision.status}
                  </span>
                </td>
                <td class="mono">{short(decision.signature)}</td>
                <td class="actions">
                  {#each ['Sign', 'Reject', 'Defer', 'Postpone'] as action (action)}
                    <button
                      type="button"
                      disabled
                      title="Decision actions arrive in phase 4"
                    >{action}</button>
                  {/each}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </section>

  <section class="log">
    <header class="panel-head">
      <h3>Log</h3>
      <span class="badge">append-only</span>
      <span class="spacer"></span>
      {#if entry?.file}
        <span class="meta">{entry.file.bytes} B</span>
      {/if}
    </header>

    <div class="log-body" bind:this={logBody}>
      {#if entry?.status === 'ready' && entry.file}
        <QmdPreview text={entry.file.text} chapterId={chapter.id} />
      {:else if entry?.status === 'error'}
        <p class="empty error">{entry.error}</p>
      {:else}
        <p class="empty">Loading workbench.qmd…</p>
      {/if}
    </div>
  </section>

  <section class="append">
    <header class="panel-head">
      <h3>Append a note</h3>
      <span class="hint">only the end of the log can grow</span>
    </header>
    <div class="append-body">
      <textarea
        bind:value={note}
        placeholder="New free-text entry, appended verbatim by the backend…"
        spellcheck="false"
      ></textarea>
      <div class="append-actions">
        {#if appendError}
          <span class="error-text">{appendError}</span>
        {/if}
        <button
          type="button"
          class="primary"
          disabled={!note.trim() || appending}
          onclick={append}
        >
          {appending ? 'Appending…' : 'Append'}
        </button>
      </div>
    </div>
  </section>
</div>

<style>
  .workbench {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .decisions {
    flex: 0 1 auto;
    max-height: 42%;
    min-height: 0;
    display: flex;
    flex-direction: column;
    border-bottom: 1px solid var(--border);
  }

  .log {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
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

  .count,
  .badge {
    font-size: 0.66rem;
    color: var(--muted);
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    padding: 0 0.4rem;
    font-variant-numeric: tabular-nums;
  }

  .badge {
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .hint {
    font-size: 0.7rem;
    color: var(--muted);
  }

  .spacer {
    flex: 1;
  }

  .meta {
    font-size: 0.7rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .table-wrap {
    overflow: auto;
    min-height: 0;
  }

  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.76rem;
  }

  th,
  td {
    text-align: left;
    padding: 0.32rem 0.7rem;
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
  }

  th {
    position: sticky;
    top: 0;
    background: var(--panel);
    font-weight: 600;
    font-size: 0.7rem;
    color: var(--muted);
  }

  td.action {
    white-space: normal;
    min-width: 14rem;
  }

  .mono {
    font-family: var(--mono);
    font-size: 0.72rem;
    color: var(--muted);
  }

  .status {
    font-size: 0.68rem;
    letter-spacing: 0.04em;
    padding: 0.05rem 0.4rem;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    color: var(--muted);
  }

  .status.signed {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 45%, var(--border));
    background: color-mix(in srgb, var(--ok) 10%, transparent);
  }

  .actions {
    display: flex;
    gap: 0.25rem;
  }

  .actions button {
    font: inherit;
    font-size: 0.68rem;
    padding: 0.1rem 0.4rem;
    border-radius: 4px;
    border: 1px solid var(--border);
    background: var(--panel);
    color: var(--muted);
    cursor: default;
    opacity: 0.55;
  }

  .log-body {
    flex: 1;
    min-height: 0;
  }

  .append {
    flex: none;
    border-top: 1px solid var(--border);
    background: var(--panel);
  }

  .append-body {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    padding: 0.45rem 0.7rem 0.6rem;
  }

  textarea {
    font-family: var(--mono);
    font-size: 0.78rem;
    line-height: 1.5;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    padding: 0.4rem 0.55rem;
    resize: vertical;
    min-height: 3.2rem;
    max-height: 8rem;
  }

  textarea:focus {
    outline: 2px solid var(--accent);
    outline-offset: 0;
  }

  .append-actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 0.6rem;
  }

  .append-actions .primary {
    font: inherit;
    font-size: 0.76rem;
    font-weight: 500;
    color: #fff;
    background: var(--accent);
    border: 1px solid var(--accent);
    border-radius: 5px;
    padding: 0.22rem 0.7rem;
    cursor: pointer;
  }

  .append-actions .primary:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .error-text {
    font-size: 0.74rem;
    color: var(--danger);
  }

  .empty {
    margin: 0;
    padding: 0.8rem 0.7rem;
    font-size: 0.8rem;
    color: var(--muted);
  }

  .empty.error {
    color: var(--danger);
  }

  code {
    font-family: var(--mono);
    font-size: 0.9em;
  }
</style>
