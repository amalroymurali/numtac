<script lang="ts">
  import { tick, untrack } from 'svelte'
  import { activity } from '../activity.svelte'
  import { dispatchAgent, type AgentRun } from '../api'
  import { docs } from '../docs.svelte'
  import { describeError } from '../errors'
  import { STAGES, STAGE_LABELS } from '../stages'
  import { study } from '../study.svelte'

  let { open = $bindable(false) }: { open: boolean } = $props()

  const AGENTS = [
    { id: 'opencode', label: 'opencode' },
    { id: 'claude', label: 'claude' },
  ]

  let task = $state('')
  let agent = $state('opencode')
  let model = $state('')
  let running = $state(false)
  let error = $state<string | null>(null)
  let result = $state<AgentRun | null>(null)
  let elapsed = $state(0)
  let textarea = $state<HTMLTextAreaElement>()

  $effect(() => {
    if (!running) return
    return activity.begin('decisions')
  })

  let chapter = $derived(study.selected)

  let attachments = $derived(
    STAGES.map((stage) => {
      const entry = chapter ? docs.peek(chapter.id, stage) : undefined
      return {
        stage,
        label: STAGE_LABELS[stage],
        bytes: entry?.file?.bytes ?? null,
        ready: entry?.status === 'ready',
      }
    }),
  )

  let totalBytes = $derived(
    attachments.reduce((sum, item) => sum + (item.bytes ?? 0), 0),
  )

  $effect(() => {
    if (!open) return
    const target = chapter
    untrack(() => {
      if (!target) return
      // The brief embeds every prose document, so make sure each one is loaded
      // before the user presses the button (the sizes shown come from here).
      for (const stage of STAGES) void docs.load(target, stage)
      void tick().then(() => textarea?.focus())
    })
  })

  $effect(() => {
    if (!running) return
    const started = Date.now()
    const timer = setInterval(() => {
      elapsed = Math.floor((Date.now() - started) / 1000)
    }, 250)
    return () => clearInterval(timer)
  })

  function close(): void {
    open = false
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape' && open) close()
  }

  async function send(): Promise<void> {
    if (!chapter || running) return

    const text = task.trim()
    if (!text) {
      error = 'Write a task for the agent first.'
      return
    }

    running = true
    error = null
    result = null
    elapsed = 0
    try {
      const dispatch = await dispatchAgent(
        chapter.path,
        text,
        agent,
        model.trim() || undefined,
      )
      result = dispatch.run
      task = ''
      // The signed decision and the run block both landed in decisions.qmd.
      await docs.load(chapter, 'decisions', { force: true })
    } catch (cause) {
      error = describeError(cause)
      await docs.load(chapter, 'decisions', { force: true })
    } finally {
      running = false
      // The build agent may have appended a progress snippet to the ScratchPad.
      if (chapter) void docs.refresh(chapter, 'scratchpad')
    }
  }

  function showDecisions(): void {
    study.setStage('decisions')
    close()
  }

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} kB`
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  }

  function duration(ms: number): string {
    if (ms < 1000) return `${ms} ms`
    if (ms < 60_000) return `${(ms / 1000).toFixed(1)} s`
    return `${Math.floor(ms / 60_000)}m ${Math.round((ms % 60_000) / 1000)}s`
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#if open}
  <div
    class="backdrop"
    role="presentation"
    onclick={(event) => {
      if (event.target === event.currentTarget) close()
    }}
  >
    <div class="panel" role="dialog" aria-modal="true" aria-label="Run the build agent under a signed decision">
      <header class="head">
        <div class="title">
          <h2>Build agent</h2>
          <span class="sub">
            writes inside code/, data/, plots/ · launched from Decisions · every tool call is logged
          </span>
        </div>
        <button type="button" class="icon" title="Close (Esc)" onclick={close}>✕</button>
      </header>

      {#if !chapter}
        <div class="state">
          <p>Select a chapter first.</p>
        </div>
      {:else}
        <div class="body">
          <div class="brief">
            <div class="field">
              <div class="field-head">
                <span class="label">Brief</span>
                <span class="meta">{formatBytes(totalBytes)}</span>
              </div>
              <ul class="files">
                {#each attachments as item (item.stage)}
                  <li class:missing={!item.ready}>
                    <span class="dot" class:ok={item.ready}></span>
                    <code>{item.stage}.qmd</code>
                    <span class="name">{item.label}</span>
                    <span class="bytes">{item.bytes === null ? '…' : formatBytes(item.bytes)}</span>
                  </li>
                {/each}
              </ul>
            </div>

            <div class="field grow">
              <label class="label" for="agent-task">Task</label>
              <textarea
                id="agent-task"
                bind:this={textarea}
                bind:value={task}
                placeholder="e.g. Read results.qmd and draft a results section that compares the Re_tau = 180 profile with Moser et al. (1999). Keep the existing figure captions and cite the dump files."
                spellcheck="false"
                disabled={running}
              ></textarea>
            </div>

            <div class="row">
              <label class="label" for="agent-kind">Agent</label>
              <select id="agent-kind" bind:value={agent} disabled={running}>
                {#each AGENTS as option (option.id)}
                  <option value={option.id}>{option.label}</option>
                {/each}
              </select>

              <label class="label" for="agent-model">Model</label>
              <input
                id="agent-model"
                bind:value={model}
                placeholder="default"
                spellcheck="false"
                disabled={running}
              />
            </div>

            <p class="foot">
              Sending signs a decision and appends it to <code>decisions.qmd</code> first, so the
              run is always authorised by a block you can audit.
            </p>

            <div class="send-row">
              <span class="meta">
                {#if running}
                  working · {elapsed}s
                {:else}
                  {chapter.id}
                {/if}
              </span>
              <button
                type="button"
                class="primary"
                disabled={running || !task.trim()}
                onclick={send}
              >
                {running ? 'Agent is working…' : 'Sign & send'}
              </button>
            </div>
          </div>

          <div class="activity">
            <div class="field-head">
              <span class="label">Activity</span>
              {#if result}
                <span class="meta">
                  {result.agent}{result.model ? ` · ${result.model}` : ''} ·
                  {duration(result.durationMs)}
                  {#if result.cost !== null}· ${result.cost.toFixed(4)}{/if}
                </span>
              {/if}
            </div>

            {#if error}
              <div class="banner error" role="alert">{error}</div>
            {/if}

            {#if running}
              <div class="waiting">
                <span class="spinner" aria-hidden="true"></span>
                <p>The agent is reading the brief and working in the chapter.</p>
                <p class="hint">
                  Tool calls appear here when it finishes; they are appended to the log as they
                  happen on disk.
                </p>
              </div>
            {:else if result}
              <div class="result">
                <div class="outcome" class:bad={result.exitCode !== 0 || result.timedOut}>
                  {#if result.timedOut}
                    Timed out after {duration(result.durationMs)}
                  {:else if result.exitCode === 0}
                    Finished cleanly in {duration(result.durationMs)}
                  {:else}
                    Exited with {result.exitCode ?? 'no code'} after {duration(result.durationMs)}
                  {/if}
                  <span class="calls">{result.toolCalls.length} tool call{result.toolCalls.length === 1 ? '' : 's'}</span>
                </div>

                {#if result.toolCalls.length > 0}
                  <div class="calls-wrap">
                    <table>
                      <thead>
                        <tr>
                          <th>Tool</th>
                          <th>Status</th>
                          <th>Input</th>
                          <th>Output</th>
                        </tr>
                      </thead>
                      <tbody>
                        {#each result.toolCalls as call, index (index)}
                          <tr>
                            <td class="mono">{call.tool}</td>
                            <td>
                              <span class="pill" class:ok={call.status === 'completed'}>{call.status}</span>
                            </td>
                            <td class="mono clip" title={call.input}>{call.input || '—'}</td>
                            <td class="mono clip" title={call.output}>{call.output || '—'}</td>
                          </tr>
                        {/each}
                      </tbody>
                    </table>
                  </div>
                {/if}

                {#if result.output.trim()}
                  <pre class="output">{result.output.trim()}</pre>
                {/if}

                {#if result.stderr.trim()}
                  <pre class="output stderr">{result.stderr.trim()}</pre>
                {/if}

                <div class="result-actions">
                  <button type="button" class="ghost" onclick={showDecisions}>
                    Open decisions log
                  </button>
                </div>
              </div>
            {:else}
              <div class="waiting idle">
                <p>Nothing sent yet.</p>
                <p class="hint">
                  The agent receives the chapter documents as a single brief and the chapter as its
                  working directory. It can read and write <code>code/</code>, <code>data/</code>,
                  <code>plots/</code> and <code>dashboard.html</code>; it is told never to touch
                  <code>decisions.qmd</code> or the other stage files.
                </p>
              </div>
            {/if}
          </div>
        </div>
      {/if}
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 40;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 3.2rem 2rem 2rem;
    background: rgb(8 10 12 / 55%);
    backdrop-filter: blur(3px);
  }

  .panel {
    width: min(74rem, 100%);
    height: min(46rem, 100%);
    display: flex;
    flex-direction: column;
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    box-shadow: 0 24px 80px rgb(0 0 0 / 45%);
    overflow: hidden;
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.6rem 0.9rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel-alt);
    flex: none;
  }

  .title {
    display: flex;
    align-items: baseline;
    gap: 0.7rem;
    min-width: 0;
  }

  h2 {
    margin: 0;
    font-size: 0.95rem;
    font-weight: 600;
  }

  .sub {
    font-size: 0.72rem;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .icon {
    font: inherit;
    font-size: 0.8rem;
    color: var(--muted);
    background: none;
    border: 1px solid transparent;
    border-radius: 5px;
    padding: 0.1rem 0.4rem;
    cursor: pointer;
  }

  .icon:hover {
    background: var(--hover);
    color: var(--text);
  }

  .body {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 24rem 1fr;
  }

  .brief {
    display: flex;
    flex-direction: column;
    gap: 0.65rem;
    min-height: 0;
    padding: 0.7rem 0.8rem;
    border-right: 1px solid var(--border);
    overflow: auto;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    min-height: 0;
  }

  .field.grow {
    flex: 1;
  }

  .field-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }

  .label {
    font-size: 0.68rem;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .meta {
    font-size: 0.7rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .files {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.1rem;
  }

  .files li {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    font-size: 0.74rem;
    padding: 0.12rem 0.25rem;
    border-radius: 4px;
  }

  .files li:hover {
    background: var(--hover);
  }

  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--border-strong);
    flex: none;
  }

  .dot.ok {
    background: var(--ok);
  }

  .files code {
    font-family: var(--mono);
    font-size: 0.72rem;
  }

  .files .name {
    color: var(--muted);
    flex: 1;
  }

  .files .bytes {
    color: var(--muted);
    font-size: 0.68rem;
    font-variant-numeric: tabular-nums;
  }

  .files li.missing {
    opacity: 0.5;
  }

  textarea {
    flex: 1;
    min-height: 8rem;
    font-family: var(--mono);
    font-size: 0.76rem;
    line-height: 1.55;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    padding: 0.45rem 0.55rem;
    resize: none;
  }

  textarea:focus {
    outline: 2px solid var(--accent);
    outline-offset: 0;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }

  select,
  input {
    font: inherit;
    font-size: 0.74rem;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.2rem 0.4rem;
    min-width: 0;
  }

  input {
    flex: 1;
  }

  .foot {
    margin: 0;
    font-size: 0.7rem;
    line-height: 1.45;
    color: var(--muted);
  }

  .send-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.6rem;
    padding-top: 0.1rem;
  }

  .primary {
    font: inherit;
    font-size: 0.78rem;
    font-weight: 500;
    color: #fff;
    background: var(--accent);
    border: 1px solid var(--accent);
    border-radius: 6px;
    padding: 0.28rem 0.8rem;
    cursor: pointer;
  }

  .primary:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .ghost {
    font: inherit;
    font-size: 0.74rem;
    color: var(--text);
    background: none;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.2rem 0.6rem;
    cursor: pointer;
  }

  .activity {
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding: 0.7rem 0.8rem;
    gap: 0.5rem;
    overflow: hidden;
  }

  .banner {
    padding: 0.4rem 0.6rem;
    border-radius: 6px;
    font-size: 0.76rem;
    flex: none;
  }

  .banner.error {
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 10%, var(--panel));
    border: 1px solid color-mix(in srgb, var(--danger) 30%, var(--border));
  }

  .waiting {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 0.5rem;
    text-align: center;
    color: var(--muted);
    font-size: 0.8rem;
  }

  .waiting p {
    margin: 0;
    max-width: 34rem;
  }

  .waiting .hint {
    font-size: 0.72rem;
    line-height: 1.5;
    color: var(--muted);
    opacity: 0.85;
  }

  .spinner {
    width: 20px;
    height: 20px;
    border: 2px solid var(--border-strong);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  .result {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  .outcome {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.6rem;
    font-size: 0.76rem;
    color: var(--ok);
    flex: none;
  }

  .outcome.bad {
    color: var(--warn);
  }

  .calls {
    font-size: 0.7rem;
    color: var(--muted);
  }

  .calls-wrap {
    flex: 0 1 40%;
    min-height: 0;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: 6px;
  }

  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.72rem;
  }

  th,
  td {
    text-align: left;
    padding: 0.24rem 0.45rem;
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
  }

  th {
    position: sticky;
    top: 0;
    background: var(--panel-alt);
    font-size: 0.66rem;
    font-weight: 600;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  tr:last-child td {
    border-bottom: none;
  }

  .mono {
    font-family: var(--mono);
    font-size: 0.7rem;
  }

  .clip {
    max-width: 16rem;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .pill {
    font-size: 0.64rem;
    letter-spacing: 0.03em;
    padding: 0.02rem 0.35rem;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    color: var(--muted);
  }

  .pill.ok {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 45%, var(--border));
  }

  .output {
    flex: 1;
    min-height: 3rem;
    margin: 0;
    overflow: auto;
    font-family: var(--mono);
    font-size: 0.72rem;
    line-height: 1.55;
    white-space: pre-wrap;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 0.45rem 0.55rem;
  }

  .output.stderr {
    flex: 0 1 auto;
    max-height: 8rem;
    color: var(--warn);
  }

  .result-actions {
    display: flex;
    justify-content: flex-end;
    flex: none;
  }

  .state {
    margin: auto;
    padding: 2rem;
    color: var(--muted);
    font-size: 0.85rem;
  }
</style>
