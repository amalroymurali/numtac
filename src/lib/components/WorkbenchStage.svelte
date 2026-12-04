<script lang="ts">
  import { tick, untrack } from 'svelte'
  import {
    appendWorkbenchEntry,
    decide,
    listDecisions,
    runDecision,
    submitJob,
    type ChapterEntry,
    type Decision,
  } from '../api'
  import { docs } from '../docs.svelte'
  import { describeError } from '../errors'
  import QmdPreview from './QmdPreview.svelte'

  let { chapter }: { chapter: ChapterEntry } = $props()

  const ACTIONS: Array<{ label: string; status: string }> = [
    { label: 'Sign', status: 'SIGNED' },
    { label: 'Reject', status: 'REJECTED' },
    { label: 'Defer', status: 'DEFERRED' },
    { label: 'Postpone', status: 'POSTPONED' },
  ]

  let decisions = $state<Decision[]>([])
  let decisionsError = $state<string | null>(null)
  let note = $state('')
  let appending = $state(false)
  let appendError = $state<string | null>(null)
  let selectedId = $state<string | null>(null)
  let busy = $state<string | null>(null)
  let actionError = $state<string | null>(null)
  let notice = $state<string | null>(null)
  let logBody = $state<HTMLDivElement>()

  let entry = $derived(docs.peek(chapter.id, 'workbench'))
  let selected = $derived(decisions.find((decision) => decision.id === selectedId) ?? null)
  let canRun = $derived(
    selected !== null && selected.status === 'SIGNED' && selected.verified,
  )

  let runHint = $derived.by(() => {
    if (!selected) return 'Select a decision first'
    if (selected.status !== 'SIGNED') return `Decision is ${selected.status}`
    if (!selected.verified) return 'The signature does not verify'
    return selected.action ?? selected.id
  })

  async function refresh(): Promise<void> {
    try {
      decisions = await listDecisions(chapter.path)
      decisionsError = null
      if (selectedId && !decisions.some((decision) => decision.id === selectedId)) {
        selectedId = null
      }
    } catch (cause) {
      decisions = []
      decisionsError = describeError(cause)
    }
  }

  let logFingerprint = $derived(entry?.file?.fingerprint ?? '')

  $effect(() => {
    const target = chapter
    untrack(() => {
      void docs.load(target, 'workbench')
    })
  })

  // The backend is the only writer of workbench.qmd (decisions, runs, agent
  // blocks), so a new fingerprint means the decisions table may be stale.
  $effect(() => {
    logFingerprint
    untrack(() => {
      void refresh()
      void tick().then(scrollToEnd)
    })
  })

  function scrollToEnd(): void {
    // The preview re-renders on a debounce; scroll once the content has grown.
    setTimeout(() => {
      logBody?.querySelector('.preview-scroll')?.scrollTo({ top: 1e9 })
    }, 300)
  }

  async function reloadLog(): Promise<void> {
    await docs.load(chapter, 'workbench', { force: true })
    await refresh()
    await tick()
    scrollToEnd()
  }

  async function act(decision: Decision, status: string): Promise<void> {
    if (!decision.id || busy) return

    busy = decision.id
    actionError = null
    notice = null
    try {
      await decide(chapter.path, decision.id, status)
      selectedId = decision.id
      await reloadLog()
      notice = `${decision.id} → ${status}`
    } catch (cause) {
      actionError = describeError(cause)
    } finally {
      busy = null
    }
  }

  async function run(): Promise<void> {
    if (!selected?.id || busy) return

    busy = selected.id
    actionError = null
    notice = null
    try {
      const record = await runDecision(chapter.path, selected.id)
      await reloadLog()
      const outcome = record.timedOut ? 'timed out' : `exit ${record.exitCode ?? 'none'}`
      notice = `Ran ${record.command} — ${outcome} in ${record.durationMs} ms`
    } catch (cause) {
      actionError = describeError(cause)
    } finally {
      busy = null
    }
  }

  async function submit(): Promise<void> {
    if (!selected?.id || busy) return

    busy = selected.id
    actionError = null
    notice = null
    try {
      const submission = await submitJob(chapter.path, selected.id)
      await reloadLog()
      notice = `Submitted to ${submission.host} — job ${submission.jobId}`
    } catch (cause) {
      actionError = describeError(cause)
    } finally {
      busy = null
    }
  }

  async function append(): Promise<void> {
    const body = note.trim()
    if (!body || appending) return

    appending = true
    appendError = null
    try {
      await appendWorkbenchEntry(chapter.path, body)
      note = ''
      await reloadLog()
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
      <span class="hint">{runHint}</span>
      <button
        type="button"
        class="run"
        disabled={!canRun || busy !== null}
        title={runHint}
        onclick={run}
      >RUN</button>
      <button
        type="button"
        class="ghost"
        disabled={!canRun || busy !== null}
        title="Submit this decision's script over SSH"
        onclick={submit}
      >Submit</button>
    </header>

    {#if actionError}
      <div class="banner error" role="alert">{actionError}</div>
    {:else if notice}
      <div class="banner ok" role="status">{notice}</div>
    {/if}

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
            {#each decisions as decision (decision.id ?? decision.line)}
              <tr class:selected={selectedId === decision.id}>
                <td class="mono">
                  <button
                    type="button"
                    class="pick"
                    class:active={selectedId === decision.id}
                    title={decision.id ?? 'no id'}
                    onclick={() => (selectedId = decision.id)}
                  >{short(decision.id)}</button>
                </td>
                <td class="mono">{decision.timestamp ?? '—'}</td>
                <td class="action">{decision.action ?? decision.heading}</td>
                <td>
                  <span class="status" class:signed={decision.status === 'SIGNED'}>
                    {decision.status}
                  </span>
                  {#if decision.verified}
                    <span class="tick" title="signature verified">✓</span>
                  {/if}
                  {#if decision.historyCount > 1}
                    <span class="history" title="append-only transitions">{decision.historyCount}</span>
                  {/if}
                </td>
                <td class="mono">{short(decision.signature)}</td>
                <td class="actions">
                  {#each ACTIONS as action (action.status)}
                    <button
                      type="button"
                      disabled={busy === decision.id}
                      title="{action.label} {decision.id ?? ''}"
                      onclick={() => act(decision, action.status)}
                    >{action.label}</button>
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
    max-height: 46%;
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

  .run {
    font: inherit;
    font-size: 0.72rem;
    font-weight: 700;
    letter-spacing: 0.06em;
    color: #fff;
    background: var(--ok);
    border: 1px solid var(--ok);
    border-radius: 5px;
    padding: 0.16rem 0.7rem;
    cursor: pointer;
  }

  .run:disabled {
    background: var(--panel);
    border-color: var(--border-strong);
    color: var(--muted);
    cursor: default;
    font-weight: 600;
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

  .ghost:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .banner {
    padding: 0.32rem 0.7rem;
    font-size: 0.74rem;
    border-bottom: 1px solid var(--border);
  }

  .banner.ok {
    color: var(--ok);
    background: color-mix(in srgb, var(--ok) 10%, var(--panel));
  }

  .banner.error {
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 10%, var(--panel));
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

  tr.selected td {
    background: var(--selected);
  }

  td.action {
    white-space: normal;
    min-width: 13rem;
  }

  .mono {
    font-family: var(--mono);
    font-size: 0.72rem;
    color: var(--muted);
  }

  .pick {
    font: inherit;
    font-family: var(--mono);
    font-size: 0.72rem;
    color: var(--muted);
    background: none;
    border: 1px solid transparent;
    border-radius: 4px;
    padding: 0.05rem 0.3rem;
    cursor: pointer;
  }

  .pick:hover {
    background: var(--hover);
  }

  .pick.active {
    color: var(--text);
    border-color: var(--border-strong);
    background: var(--panel);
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

  .tick {
    color: var(--ok);
    font-size: 0.7rem;
    margin-left: 0.2rem;
  }

  .history {
    font-size: 0.62rem;
    color: var(--muted);
    border: 1px solid var(--border);
    border-radius: 999px;
    padding: 0 0.28rem;
    margin-left: 0.25rem;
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
    border: 1px solid var(--border-strong);
    background: var(--panel);
    color: var(--text);
    cursor: pointer;
  }

  .actions button:hover:not(:disabled) {
    background: var(--hover);
  }

  .actions button:disabled {
    opacity: 0.45;
    cursor: default;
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
