<script lang="ts">
  import { tick } from 'svelte'
  import type { AgentRunTurn, AgentRunView, ChapterEntry } from '../api'

  let {
    open = $bindable(false),
    chapter,
    run,
    starting,
    sending,
    oncancel,
    onsend,
  }: {
    open: boolean
    chapter: ChapterEntry
    run: AgentRunView | null
    starting: boolean
    sending: boolean
    oncancel: () => void
    onsend: (message: string) => Promise<void>
  } = $props()

  let message = $state('')
  let showThinking = $state(true)
  let showOutput = $state(true)
  let showStderr = $state(false)
  // Each scroll area follows the bottom independently: scrolling the
  // conversation up must not be undone by a new event in the activity log.
  // The flags are captured before the DOM grows, so the decision uses the
  // position the scientist actually chose, not the post-append one.
  let followActivity = true
  let followThread = true
  let followReasoning = true
  let forceThread = false
  let activityEl = $state<HTMLDivElement>()
  let threadEl = $state<HTMLDivElement>()
  let reasoningEl = $state<HTMLPreElement>()
  let composer = $state<HTMLTextAreaElement>()

  let status = $derived(run?.status ?? 'idle')
  let running = $derived(status === 'running')
  let events = $derived(run?.events ?? [])
  let turns = $derived(run?.turns ?? [])
  let queue = $derived(run?.queue ?? [])
  let brief = $derived(run?.brief ?? [])
  let reasoning = $derived(run?.reasoning ?? '')
  let output = $derived(run?.text ?? '')
  let stderr = $derived(run?.stderr ?? '')
  let tools = $derived(run?.toolCalls ?? [])
  let canCancel = $derived(run?.canCancel ?? false)
  let hasSession = $derived(run?.sessionId != null)
  let phase = $derived(run?.phase || (starting ? 'Starting…' : 'Idle'))
  let elapsed = $derived(run?.elapsedMs ?? 0)
  let queueDone = $derived(run?.queueDone ?? 0)
  let queueTotal = $derived(run?.queueTotal ?? 0)

  $effect(() => {
    if (!open) return
    void tick().then(() => composer?.focus())
  })

  function atBottom(el: HTMLElement | undefined): boolean {
    if (!el) return true
    return el.scrollHeight - el.scrollTop - el.clientHeight < 32
  }

  // Before the new events, turns or reasoning enter the DOM, record whether
  // each pane is following the bottom. After the update, scroll only those.
  // A pane the scientist scrolled up is left exactly where it is.
  $effect.pre(() => {
    void events.length
    void reasoning.length
    void output.length
    void turns.length
    void showThinking
    followActivity = atBottom(activityEl)
    followThread = forceThread || atBottom(threadEl)
    followReasoning = atBottom(reasoningEl)
    forceThread = false
  })

  $effect(() => {
    void events.length
    void reasoning.length
    void output.length
    void turns.length
    void showThinking
    if (followActivity && activityEl) {
      activityEl.scrollTop = activityEl.scrollHeight
    }
    if (followThread && threadEl) {
      threadEl.scrollTop = threadEl.scrollHeight
    }
    if (followReasoning && reasoningEl) {
      reasoningEl.scrollTop = reasoningEl.scrollHeight
    }
  })

  function close(): void {
    open = false
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape' && open) close()
  }

  async function send(): Promise<void> {
    const text = message.trim()
    if (!text || running || sending || !hasSession) return
    forceThread = true
    try {
      await onsend(text)
      message = ''
    } catch {
      // The parent shows the real error; keep the text so it can be retried.
    }
  }

  function formatDuration(ms: number): string {
    if (ms < 1000) return '0.0s'
    if (ms < 60_000) return `${(ms / 1000).toFixed(1)}s`
    return `${Math.floor(ms / 60_000)}m ${Math.round((ms % 60_000) / 1000)}s`
  }

  function formatClock(atMs: number): string {
    if (!atMs) return ''
    const date = new Date(atMs)
    return date.toLocaleTimeString([], {
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    })
  }

  function roleLabel(turn: AgentRunTurn): string {
    if (turn.role === 'user') return 'You'
    if (turn.role === 'assistant') return 'Agent'
    return 'System'
  }

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} kB`
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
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
    <div
      class="panel"
      role="dialog"
      aria-modal="true"
      aria-label="Build agent console"
    >
      <header class="head">
        <div class="title">
          <h2>Build agent</h2>
          <span class="sub">{chapter.id} · {phase}</span>
        </div>
        <span class="status" class:running class:done={status === 'done'} class:failed={status === 'failed'} class:cancelled={status === 'cancelled'}>
          {status}
        </span>
        <span class="elapsed">{formatDuration(elapsed)}</span>
        {#if canCancel}
          <button type="button" class="danger" onclick={oncancel}>Stop</button>
        {/if}
        <button type="button" class="icon" title="Close (Esc)" onclick={close}>✕</button>
      </header>

      <div class="body">
        <aside class="brief">
          <section class="field">
            <div class="field-head">
              <span class="label">Execute queue</span>
              <span class="meta">
                {#if queueTotal > 0}{queueDone}/{queueTotal} {status === 'failed' ? 'attempted' : 'done'}{:else}no run yet{/if}
              </span>
            </div>
            {#if queue.length === 0}
              <p class="hint">
                Press <strong>Execute</strong> in Decisions to run every signed,
                unexecuted build decision. The model writes only inside
                <code>code/</code>, <code>data/</code>, <code>plots/</code> and
                <code>dashboard.html</code>.
              </p>
            {:else}
              <ul class="queue">
                {#each queue as item (item.id)}
                  <li class:running={item.status === 'running'} class:done={item.status === 'done'} class:failed={item.status === 'failed'}>
                    <span class="dot" class:running={item.status === 'running'} class:done={item.status === 'done'} class:failed={item.status === 'failed'}></span>
                    <code>{item.id}</code>
                    <span class="task" title={item.task}>{item.task}</span>
                    <span class="pill" class:ok={item.status === 'done'} class:bad={item.status === 'failed'}>{item.status}</span>
                  </li>
                {/each}
              </ul>
            {/if}
          </section>

          <section class="field">
            <div class="field-head">
              <span class="label">Brief</span>
              <span class="meta">{brief.length} documents</span>
            </div>
            {#if brief.length === 0}
              <p class="hint">
                The build brief is assembled when Execute starts.
              </p>
            {:else}
              <ul class="brief-list">
                {#each brief as item (item.file)}
                  <li>
                    <code>{item.file}</code>
                    <span class="bytes">{formatBytes(item.bytes)}</span>
                  </li>
                {/each}
              </ul>
              <p class="hint">
                These documents are embedded in the prompt, capped.
                <code>dashboard.html</code> is served separately and the
                <code>decisions.qmd</code> audit log is left out.
              </p>
            {/if}
          </section>

          <section class="field">
            <div class="field-head">
              <span class="label">Session</span>
              <span class="meta">
                {run?.model ?? 'default'}
                {#if run?.cost != null}· ${run.cost.toFixed(4)}{/if}
              </span>
            </div>
            <p class="session">
              {run?.sessionId ?? 'no session yet'}
            </p>
            {#if run?.currentDecision}
              <p class="hint">
                Current: <code>{run.currentDecision}</code>
              </p>
            {/if}
            {#if run?.timeoutMs}
              <p class="hint">Time limit: {formatDuration(run.timeoutMs)}</p>
            {:else}
              <p class="hint">No default time limit; press Stop to end the run.</p>
            {/if}
          </section>

          <section class="field grow">
            <label class="label" for="agent-message">Ask or refine</label>
            <textarea
              id="agent-message"
              bind:this={composer}
              bind:value={message}
              placeholder={hasSession
                ? 'e.g. The script used the wrong column. Fix it and rerun the plot, then tell me what changed.'
                : 'Run Execute first, then ask the build agent to refine or explain the result.'}
              spellcheck="false"
              disabled={running || starting || sending || !hasSession}
              onkeydown={(event) => {
                if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
                  event.preventDefault()
                  void send()
                }
              }}
            ></textarea>
            <div class="send-row">
              <span class="meta">
                {#if running}
                  {phase} · {formatDuration(elapsed)}
                {:else if sending}
                  Sending…
                {:else}
                  Follow-ups continue the same build session
                {/if}
              </span>
              <button
                type="button"
                class="primary"
                disabled={running || starting || sending || !hasSession || !message.trim()}
                onclick={send}
              >
                {sending ? 'Sending…' : 'Send'}
              </button>
            </div>
          </section>

          <section class="thread">
            <div class="field-head">
              <span class="label">Conversation</span>
              <span class="meta">{turns.length}</span>
            </div>
            <div class="thread-list" bind:this={threadEl}>
              {#each turns as turn, index (index)}
                <div class="turn {turn.role} {turn.kind}">
                  <span class="who">{roleLabel(turn)}</span>
                  <p>{turn.text}</p>
                </div>
              {/each}
              {#if turns.length === 0}
                <p class="hint">
                  Nothing yet. Execute the signed decisions, then ask a follow-up
                  or a question here.
                </p>
              {/if}
            </div>
          </section>

        </aside>

        <section class="activity">
          <div class="activity-head">
            <span class="label">Activity</span>
            <span class="meta">{events.length} events · {tools.length} tools</span>
            <span class="spacer"></span>
            <button
              type="button"
              class="tiny"
              class:active={showThinking}
              onclick={() => (showThinking = !showThinking)}
            >Thinking</button>
            <button
              type="button"
              class="tiny"
              class:active={showOutput}
              onclick={() => (showOutput = !showOutput)}
            >Output</button>
            {#if stderr}
              <button
                type="button"
                class="tiny"
                class:active={showStderr}
                onclick={() => (showStderr = !showStderr)}
              >stderr</button>
            {/if}
          </div>

          {#if reasoning}
            <div class="thinking" class:collapsed={!showThinking}>
              <div class="block-head">
                <span>Thinking</span>
                <span class="meta">{reasoning.length} chars</span>
              </div>
              {#if showThinking}
                <pre bind:this={reasoningEl} class="reasoning">{reasoning}</pre>
              {/if}
            </div>
          {/if}

          <div class="log" bind:this={activityEl}>
            {#if events.length === 0 && !running}
              <p class="hint">No activity yet.</p>
            {/if}
            {#each events as event (event.seq)}
              <div class="event {event.kind}">
                <span class="time">{formatClock(event.atMs)}</span>
                <span class="kind">{event.kind}</span>
                <span class="event-label">{event.label}</span>
                {#if event.detail}<span class="detail">{event.detail}</span>{/if}
              </div>
            {/each}
            {#if running}
              <div class="event live">
                <span class="spinner" aria-hidden="true"></span>
                <span>Working…</span>
              </div>
            {/if}
          </div>

          {#if tools.length > 0}
            <div class="tools">
              <div class="block-head">
                <span>Tool calls</span>
                <span class="meta">{tools.length}</span>
              </div>
              <div class="tool-list">
                {#each tools as tool, index (index)}
                  <div class="tool">
                    <span class="tool-name">{tool.tool}</span>
                    <span class="pill" class:ok={tool.status === 'completed'} class:bad={tool.status === 'failed' || tool.status === 'error'}>{tool.status}</span>
                    <span class="tool-input" title={tool.input}>{tool.input || '—'}</span>
                    <span class="tool-output" title={tool.output}>{tool.output || '—'}</span>
                  </div>
                {/each}
              </div>
            </div>
          {/if}

          {#if showOutput && output}
            <div class="output">
              <div class="block-head">
                <span>Model output</span>
                <span class="meta">{output.length} chars</span>
              </div>
              <pre>{output}</pre>
            </div>
          {/if}

          {#if showStderr && stderr}
            <div class="output stderr">
              <div class="block-head">
                <span>stderr</span>
                <span class="meta">{stderr.length} chars</span>
              </div>
              <pre>{stderr}</pre>
            </div>
          {/if}

          {#if status === 'cancelled'}
            <div class="banner warn" role="status">Run cancelled. Run again or send a new instruction when ready.</div>
          {/if}
          {#if run?.error}
            <div class="banner error" role="alert">{run.error}</div>
          {/if}
          {#if run?.warning}
            <div class="banner warn" role="status">{run.warning}</div>
          {/if}
        </section>
      </div>

      <footer class="foot">
        <span class="meta">
          {run?.sessionId ? `session ${run.sessionId}` : 'no session yet'}
        </span>
        <span class="spacer"></span>
        {#if canCancel}
          <button type="button" class="danger" onclick={oncancel}>Stop run</button>
        {/if}
        <button type="button" class="ghost" onclick={close}>Close</button>
      </footer>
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
    width: min(80rem, 100%);
    height: min(50rem, 100%);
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
    gap: 0.55rem;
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

  .status {
    margin-left: auto;
    font-size: 0.64rem;
    font-weight: 600;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--muted);
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    padding: 0.08rem 0.45rem;
  }

  .status.running {
    color: var(--accent);
    border-color: color-mix(in srgb, var(--accent) 45%, var(--border-strong));
  }

  .status.done {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 45%, var(--border-strong));
  }

  .status.failed {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 45%, var(--border-strong));
  }

  .status.cancelled {
    color: var(--warn);
    border-color: color-mix(in srgb, var(--warn) 45%, var(--border-strong));
  }

  .elapsed {
    font-size: 0.7rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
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
    grid-template-columns: 28rem 1fr;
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
    min-height: 9rem;
  }

  .field-head,
  .activity-head,
  .block-head {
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

  .hint {
    margin: 0;
    font-size: 0.72rem;
    line-height: 1.5;
    color: var(--muted);
  }

  .hint code,
  .session {
    font-family: var(--mono);
    font-size: 0.68rem;
  }

  .session {
    margin: 0;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .queue {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.1rem;
  }

  .queue li {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    padding: 0.18rem 0.3rem;
    border-radius: 4px;
    border: 1px solid transparent;
    font-size: 0.72rem;
  }

  .queue li.running {
    background: color-mix(in srgb, var(--accent) 8%, var(--panel));
    border-color: color-mix(in srgb, var(--accent) 24%, var(--border));
  }

  .queue li.done {
    opacity: 0.78;
  }

  .queue code {
    font-family: var(--mono);
    font-size: 0.66rem;
    color: var(--muted);
    flex: none;
  }

  .queue .task {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .brief-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.05rem;
  }

  .brief-list li {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 0.5rem;
    padding: 0.1rem 0.3rem;
    border-radius: 4px;
    font-size: 0.7rem;
  }

  .brief-list li:hover {
    background: var(--hover);
  }

  .brief-list code {
    font-family: var(--mono);
    font-size: 0.66rem;
  }

  .brief-list .bytes {
    color: var(--muted);
    font-size: 0.64rem;
    font-variant-numeric: tabular-nums;
  }

  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--border-strong);
    flex: none;
  }

  .dot.running {
    background: var(--accent);
  }

  .dot.done {
    background: var(--ok);
  }

  .dot.failed {
    background: var(--danger);
  }

  .pill {
    flex: none;
    font-size: 0.6rem;
    text-align: center;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    color: var(--muted);
    padding: 0 0.3rem;
  }

  .pill.ok {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 45%, var(--border));
  }

  .pill.bad {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 45%, var(--border));
  }

  textarea {
    flex: 1;
    min-height: 7rem;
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

  .send-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.6rem;
  }

  .primary {
    font: inherit;
    font-size: 0.76rem;
    font-weight: 500;
    color: #fff;
    background: var(--accent);
    border: 1px solid var(--accent);
    border-radius: 6px;
    padding: 0.24rem 0.75rem;
    cursor: pointer;
  }

  .primary:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .ghost,
  .danger {
    font: inherit;
    font-size: 0.72rem;
    border-radius: 5px;
    padding: 0.2rem 0.6rem;
    cursor: pointer;
  }

  .ghost {
    color: var(--text);
    background: none;
    border: 1px solid var(--border-strong);
  }

  .ghost:hover:not(:disabled) {
    background: var(--hover);
  }

  .danger {
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 10%, var(--panel));
    border: 1px solid color-mix(in srgb, var(--danger) 40%, var(--border));
  }

  .danger:hover {
    background: color-mix(in srgb, var(--danger) 18%, var(--panel));
  }

  .ghost:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .thread {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    flex: 0 1 15rem;
    min-height: 7rem;
  }

  .thread-list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    padding: 0.25rem;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 6px;
  }

  .turn {
    display: flex;
    flex-direction: column;
    gap: 0.1rem;
    padding: 0.3rem 0.4rem;
    border-radius: 5px;
    border: 1px solid transparent;
  }

  .turn.user {
    background: color-mix(in srgb, var(--accent) 8%, var(--panel));
    border-color: color-mix(in srgb, var(--accent) 20%, var(--border));
  }

  .turn.assistant {
    background: var(--panel-alt);
    border-color: var(--border);
  }

  .turn.system {
    color: var(--muted);
    font-size: 0.72rem;
  }

  .turn.error p {
    color: var(--danger);
  }

  .who {
    font-size: 0.62rem;
    font-weight: 600;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .turn p {
    margin: 0;
    font-size: 0.74rem;
    line-height: 1.45;
    white-space: pre-wrap;
  }

  .actions {
    display: flex;
    gap: 0.4rem;
    flex: none;
  }

  .activity {
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
    min-height: 0;
    padding: 0.7rem 0.8rem;
    overflow: hidden;
  }

  .activity-head {
    flex: none;
  }

  .spacer {
    flex: 1;
  }

  .tiny {
    font: inherit;
    font-size: 0.66rem;
    color: var(--muted);
    background: none;
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 0.1rem 0.4rem;
    cursor: pointer;
  }

  .tiny.active {
    color: var(--text);
    background: var(--hover);
    border-color: var(--border-strong);
  }

  .thinking {
    flex: 0 1 14rem;
    min-height: 3rem;
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
  }

  .thinking.collapsed {
    flex: none;
  }

  .block-head {
    font-size: 0.68rem;
    font-weight: 600;
    color: var(--muted);
  }

  .reasoning {
    flex: 1;
    min-height: 0;
    margin: 0;
    overflow: auto;
    font-family: var(--mono);
    font-size: 0.7rem;
    line-height: 1.5;
    white-space: pre-wrap;
    color: var(--text);
    background: color-mix(in srgb, var(--accent) 5%, var(--bg));
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 0.4rem 0.5rem;
  }

  .log {
    flex: 1;
    min-height: 4rem;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 0.25rem;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 6px;
  }

  .event {
    display: flex;
    align-items: baseline;
    gap: 0.4rem;
    padding: 0.16rem 0.3rem;
    border-radius: 4px;
    font-size: 0.72rem;
  }

  .event:hover {
    background: var(--hover);
  }

  .event .time {
    flex: none;
    font-family: var(--mono);
    font-size: 0.62rem;
    color: var(--muted);
  }

  .event .kind {
    flex: none;
    min-width: 4.6rem;
    font-size: 0.6rem;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .event-label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .event .detail {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
    font-family: var(--mono);
    font-size: 0.66rem;
  }

  .event.error .event-label,
  .event.error .detail,
  .event.stderr .event-label,
  .event.stderr .detail {
    color: var(--danger);
  }

  .event.tool .event-label {
    color: var(--accent);
  }

  .event.reasoning .event-label {
    color: var(--ok);
  }

  .event.live {
    color: var(--muted);
    align-items: center;
  }

  .spinner {
    width: 10px;
    height: 10px;
    border: 1.5px solid var(--border-strong);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
    flex: none;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  .tools {
    flex: 0 1 9rem;
    min-height: 3rem;
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
  }

  .tool-list {
    flex: 1;
    min-height: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 1px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
  }

  .tool {
    display: grid;
    grid-template-columns: 5rem 5rem minmax(0, 1fr) minmax(0, 1.2fr);
    gap: 0.4rem;
    align-items: baseline;
    padding: 0.18rem 0.35rem;
    font-size: 0.7rem;
  }

  .tool:hover {
    background: var(--hover);
  }

  .tool-name {
    font-family: var(--mono);
    font-size: 0.68rem;
    color: var(--accent);
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .tool-input,
  .tool-output {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--mono);
    font-size: 0.66rem;
    color: var(--muted);
  }

  .output {
    flex: 0 1 10rem;
    min-height: 3rem;
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
  }

  .output.stderr {
    flex: 0 1 7rem;
  }

  .output pre {
    flex: 1;
    min-height: 0;
    margin: 0;
    overflow: auto;
    font-family: var(--mono);
    font-size: 0.7rem;
    line-height: 1.5;
    white-space: pre-wrap;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 0.4rem 0.5rem;
  }

  .output.stderr pre {
    color: var(--warn);
  }

  .banner {
    flex: none;
    padding: 0.35rem 0.55rem;
    border-radius: 6px;
    font-size: 0.74rem;
  }

  .banner.error {
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 10%, var(--panel));
    border: 1px solid color-mix(in srgb, var(--danger) 30%, var(--border));
  }

  .banner.warn {
    color: var(--warn);
    background: color-mix(in srgb, var(--warn) 10%, var(--panel));
    border: 1px solid color-mix(in srgb, var(--warn) 30%, var(--border));
  }

  .foot {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.4rem 0.9rem;
    border-top: 1px solid var(--border);
    background: var(--panel-alt);
    flex: none;
  }
</style>
