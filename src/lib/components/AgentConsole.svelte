<script lang="ts">
  import { tick } from 'svelte'
  import type { AgentRunTurn, AgentRunView, AgentTimelineItem, ChapterEntry } from '../api'
  import { IS_MAC } from '../keybindings.svelte'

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
  // v1 could show the raw stderr; the stream keeps the markers, and this keeps
  // the full text one click away.
  let showStderr = $state(false)
  let openTools = $state<Record<string, boolean>>({})
  let follow = true
  let streamEl = $state<HTMLDivElement>()
  let composer = $state<HTMLTextAreaElement>()

  let status = $derived(run?.status ?? 'idle')
  let running = $derived(status === 'running')
  let turns = $derived(run?.turns ?? [])
  let timeline = $derived(run?.timeline ?? [])
  let queue = $derived(run?.queue ?? [])
  let brief = $derived(run?.brief ?? [])
  let stderr = $derived(run?.stderr ?? '')
  let canCancel = $derived(run?.canCancel ?? false)
  let hasSession = $derived(run?.sessionId != null)
  let phase = $derived(run?.phase || (starting ? 'Starting…' : 'Idle'))
  let elapsed = $derived(run?.elapsedMs ?? 0)
  let queueDone = $derived(run?.queueDone ?? 0)
  let queueTotal = $derived(run?.queueTotal ?? 0)

  interface StreamRow {
    key: string
    kind: string
    atMs: number
    turn?: AgentRunTurn
    item?: AgentTimelineItem
  }

  // One stream, like the OpenCode web UI: what the scientist typed, then the
  // agent's thinking, tool calls and writing in the order they happened.
  let stream = $derived.by(() => {
    const rows: StreamRow[] = []
    for (const turn of turns) {
      if (turn.role !== 'user') continue
      rows.push({ key: `user-${turn.atMs}-${rows.length}`, kind: 'user', atMs: turn.atMs, turn })
    }
    for (const item of timeline) {
      rows.push({ key: `item-${item.atMs}-${rows.length}`, kind: item.kind, atMs: item.atMs, item })
    }
    return rows.sort((left, right) => left.atMs - right.atMs)
  })

  $effect(() => {
    if (!open) return
    void tick().then(() => composer?.focus())
  })

  function atBottom(el: HTMLElement | undefined): boolean {
    if (!el) return true
    return el.scrollHeight - el.scrollTop - el.clientHeight < 40
  }

  // Record the position before the DOM grows; after it grows, scroll only a
  // stream the scientist has not scrolled up.
  $effect.pre(() => {
    void stream.length
    follow = atBottom(streamEl)
  })

  $effect(() => {
    void stream.length
    if (follow && streamEl) streamEl.scrollTop = streamEl.scrollHeight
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
    follow = true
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

  /** A decision time, short enough for one line: `14:28` today, `11 Dec 14:28` before. */
  function formatDecisionTime(stamp: string | null): string {
    if (!stamp) return '—'
    const date = new Date(stamp)
    if (Number.isNaN(date.getTime())) return stamp
    const time = date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
    const today = new Date()
    if (date.toDateString() === today.toDateString()) return time
    const day = date.toLocaleDateString([], { day: '2-digit', month: 'short' })
    return `${day} ${time}`
  }

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} kB`
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  }

  function toolState(status: string | undefined): 'ok' | 'bad' | 'run' {
    if (status === 'completed') return 'ok'
    if (status === 'error' || status === 'failed') return 'bad'
    return 'run'
  }

  function toggleTool(key: string): void {
    openTools = { ...openTools, [key]: !openTools[key] }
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
    <div class="panel" role="dialog" aria-modal="true" aria-label="Build agent console">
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
        <aside class="side">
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
                unexecuted build decision.
              </p>
            {:else}
              <ul class="queue">
                {#each queue as item (item.id)}
                  <li class:running={item.status === 'running'} class:done={item.status === 'done'} class:failed={item.status === 'failed'}>
                    <span class="dot" class:running={item.status === 'running'} class:done={item.status === 'done'} class:failed={item.status === 'failed'}></span>
                    <span class="when">{formatDecisionTime(item.timestamp)}</span>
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
              <p class="hint">The build brief is assembled when Execute starts.</p>
            {:else}
              <ul class="brief-list">
                {#each brief as item (item.file)}
                  <li>
                    <code>{item.file}</code>
                    <span class="bytes">
                      {formatBytes(item.bytes)}{#if item.total > item.bytes}<span class="of">
                          of {formatBytes(item.total)}</span>{/if}
                    </span>
                  </li>
                {/each}
              </ul>
              <p class="hint">
                Sizes are what is embedded in the prompt; a capped document shows
                <em>embedded of full</em>. <code>decisions.qmd</code> is the full
                current decision table (all signed decisions, latest block per id);
                <code>dashboard.html</code> is served separately.
              </p>
            {/if}
          </section>

          <footer class="side-foot">
            <span class="meta">{run?.model ?? 'default model'}</span>
            {#if run?.cost != null}
              <span class="meta">${run.cost.toFixed(4)}</span>
            {/if}
            <span class="meta">
              {#if run?.timeoutMs}
                limit {formatDuration(run.timeoutMs)}
              {:else}
                No default time limit
              {/if}
            </span>
          </footer>
        </aside>

        <section class="stream-pane">
          <div class="stream" bind:this={streamEl}>
            {#if stream.length === 0 && !running}
              <p class="hint empty">
                Nothing yet. Execute the signed decisions, then ask a follow-up
                here.
              </p>
            {/if}

            {#each stream as row (row.key)}
              {#if row.kind === 'user' && row.turn}
                <div class="turn user">
                  <span class="who">You</span>
                  <p>{row.turn.text}</p>
                </div>
              {:else if row.kind === 'reasoning' && row.item}
                <div class="thinking">
                  <button
                    type="button"
                    class="block-head"
                    aria-expanded={showThinking}
                    onclick={() => (showThinking = !showThinking)}
                  >
                    <span class="block-title">Thinking</span>
                    <span class="block-meta">{showThinking ? 'hide' : `${row.item.text.length} chars`}</span>
                  </button>
                  {#if showThinking}
                    <pre class="reasoning">{row.item.text}</pre>
                  {/if}
                </div>
              {:else if row.kind === 'text' && row.item}
                <div class="stream-text">
                  <pre>{row.item.text}</pre>
                </div>
              {:else if row.kind === 'tool' && row.item?.tool}
                {@const tool = row.item.tool}
                <div class="tool">
                  <button
                    type="button"
                    class="tool-head"
                    aria-expanded={Boolean(openTools[row.key])}
                    title="Show the tool output"
                    onclick={() => toggleTool(row.key)}
                  >
                    <span class="tool-name">{tool.tool}</span>
                    <span class="pill" class:ok={toolState(tool.status) === 'ok'} class:bad={toolState(tool.status) === 'bad'}>{tool.status}</span>
                    <span class="tool-input">{tool.input || '—'}</span>
                    <span class="tool-caret">{openTools[row.key] ? '▾' : '▸'}</span>
                  </button>
                  {#if openTools[row.key]}
                    <pre class="tool-body">{tool.output || 'no output'}</pre>
                  {/if}
                </div>
              {:else if row.item}
                <div class="event mark kind-{row.kind}">
                  <span class="event-label">{row.item.text}</span>
                </div>
              {/if}
            {/each}

            {#if stderr}
              <div class="thinking">
                <button
                  type="button"
                  class="block-head"
                  aria-expanded={showStderr}
                  onclick={() => (showStderr = !showStderr)}
                >
                  <span class="block-title">stderr</span>
                  <span class="block-meta">{showStderr ? 'hide' : `${stderr.length} chars`}</span>
                </button>
                {#if showStderr}
                  <pre class="reasoning">{stderr}</pre>
                {/if}
              </div>
            {/if}

            {#if running}
              <div class="working">
                <span class="spinner" aria-hidden="true"></span>
                <span>{phase}…</span>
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
          </div>

          <div class="composer">
            <textarea
              id="agent-message"
              bind:this={composer}
              bind:value={message}
              placeholder={hasSession
                ? `Ask a follow-up, or tell the agent what to fix. ${IS_MAC ? '⌘⏎' : 'Ctrl+Enter'} sends.`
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
            <button
              type="button"
              class="primary"
              disabled={running || starting || sending || !hasSession || !message.trim()}
              onclick={send}
            >{sending ? 'Sending…' : 'Send'}</button>
          </div>
        </section>
      </div>

      <footer class="foot">
        <span class="meta">
          {#if stderr && status === 'failed'}stderr captured · {/if}
          {#if queueTotal > 0}{queueDone}/{queueTotal} decisions{/if}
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
    width: min(84rem, 100%);
    height: min(52rem, 100%);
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
    grid-template-columns: 22rem 1fr;
  }

  /* ---------- left: queue + brief ---------- */

  .side {
    display: flex;
    flex-direction: column;
    gap: 0.9rem;
    min-height: 0;
    overflow-y: auto;
    padding: 0.8rem;
    border-right: 1px solid var(--border);
    background: var(--panel-alt);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    min-width: 0;
  }

  .field-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 0.5rem;
  }

  .label {
    font-size: 0.66rem;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .meta {
    font-size: 0.68rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .hint {
    margin: 0;
    font-size: 0.72rem;
    line-height: 1.45;
    color: var(--muted);
  }

  .hint code {
    font-size: 0.7rem;
  }

  .queue {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
  }

  .queue li {
    display: grid;
    grid-template-columns: auto auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.4rem;
    padding: 0.25rem 0.35rem;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--panel);
    font-size: 0.72rem;
  }

  .queue li.running {
    border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
  }

  .queue li.done {
    opacity: 0.75;
  }

  .queue .when {
    font-variant-numeric: tabular-nums;
    color: var(--muted);
    white-space: nowrap;
  }

  .queue .task {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .dot {
    width: 0.4rem;
    height: 0.4rem;
    border-radius: 50%;
    background: var(--border-strong);
  }

  .dot.running {
    background: var(--accent);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 20%, transparent);
  }

  .dot.done {
    background: var(--ok);
  }

  .dot.failed {
    background: var(--danger);
  }

  .pill {
    font-size: 0.62rem;
    letter-spacing: 0.03em;
    text-transform: uppercase;
    color: var(--muted);
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    padding: 0 0.32rem;
    white-space: nowrap;
  }

  .pill.ok {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 45%, var(--border-strong));
  }

  .pill.bad {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 45%, var(--border-strong));
  }

  .brief-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.1rem;
  }

  .brief-list li {
    display: flex;
    justify-content: space-between;
    gap: 0.5rem;
    font-size: 0.72rem;
  }

  .brief-list .of {
    color: var(--muted);
    font-size: 0.68rem;
    margin-left: 0.25rem;
  }

  .brief-list code {
    font-family: var(--mono);
    font-size: 0.7rem;
    color: var(--text);
  }

  .bytes {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .side-foot {
    margin-top: auto;
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 0.5rem;
    padding-top: 0.5rem;
    border-top: 1px solid var(--border);
  }

  /* ---------- right: one flowing stream ---------- */

  .stream-pane {
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
  }

  .stream {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0.8rem 1rem;
    display: flex;
    flex-direction: column;
    gap: 0.55rem;
  }

  .hint.empty {
    padding: 1rem 0;
  }

  .turn.user {
    align-self: flex-end;
    max-width: 80%;
    background: color-mix(in srgb, var(--accent) 10%, var(--panel-alt));
    border: 1px solid color-mix(in srgb, var(--accent) 25%, var(--border));
    border-radius: 9px;
    padding: 0.4rem 0.6rem;
  }

  .turn.user .who {
    display: block;
    font-size: 0.62rem;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
    margin-bottom: 0.15rem;
  }

  .turn.user p {
    margin: 0;
    font-size: 0.8rem;
    line-height: 1.5;
    white-space: pre-wrap;
  }

  .thinking {
    border-left: 2px solid color-mix(in srgb, var(--accent) 30%, var(--border));
    padding-left: 0.6rem;
  }

  .block-head {
    display: flex;
    align-items: baseline;
    gap: 0.5rem;
    width: 100%;
    font: inherit;
    font-size: 0.68rem;
    color: var(--muted);
    background: none;
    border: none;
    padding: 0;
    cursor: pointer;
    text-align: left;
  }

  .block-title {
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }

  .block-meta {
    color: var(--muted);
  }

  .reasoning {
    margin: 0.25rem 0 0;
    font-family: var(--mono);
    font-size: 0.72rem;
    line-height: 1.5;
    color: var(--muted);
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 22rem;
    overflow-y: auto;
  }

  .stream-text pre {
    margin: 0;
    font-family: inherit;
    font-size: 0.82rem;
    line-height: 1.6;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .tool {
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--panel-alt);
    overflow: hidden;
  }

  .tool-head {
    display: grid;
    grid-template-columns: auto auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.45rem;
    width: 100%;
    font: inherit;
    font-size: 0.72rem;
    color: var(--text);
    background: none;
    border: none;
    padding: 0.28rem 0.5rem;
    cursor: pointer;
    text-align: left;
  }

  .tool-head:hover {
    background: var(--hover);
  }

  .tool-name {
    font-family: var(--mono);
    font-size: 0.72rem;
    color: var(--accent);
  }

  .tool-input {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
  }

  .tool-caret {
    color: var(--muted);
  }

  .tool-body {
    margin: 0;
    padding: 0.4rem 0.6rem;
    border-top: 1px solid var(--border);
    font-family: var(--mono);
    font-size: 0.7rem;
    line-height: 1.45;
    color: var(--muted);
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 18rem;
    overflow-y: auto;
  }

  .event {
    display: flex;
    gap: 0.4rem;
    font-size: 0.68rem;
    color: var(--muted);
    padding-left: 0.1rem;
  }

  .event-label {
    overflow-wrap: anywhere;
  }

  .event.kind-error .event-label {
    color: var(--danger);
  }

  .event.kind-stderr .event-label {
    color: var(--warn);
    font-family: var(--mono);
  }

  .event.kind-status .event-label {
    color: var(--text);
  }

  .working {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    font-size: 0.72rem;
    color: var(--muted);
  }

  .spinner {
    width: 0.7rem;
    height: 0.7rem;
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

  .banner {
    font-size: 0.74rem;
    border-radius: 6px;
    padding: 0.35rem 0.55rem;
  }

  .banner.error {
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 10%, var(--panel));
    border: 1px solid color-mix(in srgb, var(--danger) 35%, var(--border));
  }

  .banner.warn {
    color: var(--warn);
    background: color-mix(in srgb, var(--warn) 10%, var(--panel));
    border: 1px solid color-mix(in srgb, var(--warn) 35%, var(--border));
  }

  .composer {
    display: flex;
    gap: 0.45rem;
    padding: 0.6rem 1rem;
    border-top: 1px solid var(--border);
    background: var(--panel-alt);
    flex: none;
  }

  textarea {
    flex: 1;
    min-height: 2.4rem;
    max-height: 7rem;
    resize: vertical;
    font: inherit;
    font-size: 0.8rem;
    line-height: 1.45;
    color: var(--text);
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    padding: 0.4rem 0.55rem;
  }

  textarea:focus {
    outline: none;
    border-color: var(--accent);
  }

  .primary {
    align-self: flex-end;
    font: inherit;
    font-size: 0.78rem;
    font-weight: 600;
    color: var(--panel);
    background: var(--accent);
    border: 1px solid var(--accent);
    border-radius: 6px;
    padding: 0.42rem 0.9rem;
    cursor: pointer;
  }

  .primary:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .foot {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.45rem 0.9rem;
    border-top: 1px solid var(--border);
    background: var(--panel-alt);
    flex: none;
  }

  .spacer {
    flex: 1;
  }

  .danger,
  .ghost {
    font: inherit;
    font-size: 0.74rem;
    border-radius: 5px;
    padding: 0.2rem 0.6rem;
    cursor: pointer;
    background: none;
  }

  .danger {
    color: var(--danger);
    border: 1px solid color-mix(in srgb, var(--danger) 45%, var(--border-strong));
  }

  .ghost {
    color: var(--text);
    border: 1px solid var(--border-strong);
  }

  .danger:hover,
  .ghost:hover {
    background: var(--hover);
  }
</style>
