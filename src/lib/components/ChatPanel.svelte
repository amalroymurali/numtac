<script lang="ts">
  import { tick, untrack } from 'svelte'
  import {
    chatHistory,
    chatSend,
    type ChapterEntry,
    type ChatTurn,
  } from '../api'
  import { docs } from '../docs.svelte'
  import { describeError } from '../errors'
  import { renderQmd } from '../markdown/render'
  import { study } from '../study.svelte'

  let { chapter }: { chapter: ChapterEntry } = $props()

  let turns = $state<ChatTurn[]>([])
  let sessionId = $state<string | null>(null)
  let viewSession = $state<string | null>(null)
  let message = $state('')
  let sending = $state(false)
  let error = $state<string | null>(null)
  let elapsed = $state(0)
  let model = $state('')
  let listEl = $state<HTMLDivElement>()
  let textarea = $state<HTMLTextAreaElement>()

  $effect(() => {
    const target = chapter
    untrack(() => {
      viewSession = null
      void loadHistory(target)
    })
  })

  $effect(() => {
    if (!sending) return
    const started = Date.now()
    elapsed = 0
    const timer = setInterval(() => {
      elapsed = Math.floor((Date.now() - started) / 1000)
    }, 250)
    return () => clearInterval(timer)
  })

  $effect(() => {
    turns.length
    sending
    untrack(() => {
      void tick().then(scrollToEnd)
    })
  })

  async function loadHistory(
    target: ChapterEntry,
    wanted: string | null | undefined = undefined,
  ): Promise<void> {
    try {
      const history = await chatHistory(target.path)
      const focus = wanted === undefined ? (viewSession ?? history.sessionId) : wanted
      sessionId = focus
      viewSession = focus
      turns = focus === null
        ? history.turns
        : history.turns.filter((turn) => turn.sessionId === focus)
      error = null
      await tick()
      scrollToEnd()
    } catch (cause) {
      error = describeError(cause)
    }
  }

  async function send(): Promise<void> {
    const text = message.trim()
    if (!text || sending) return

    const target = chapter
    const previous = sessionId
    sending = true
    error = null
    message = ''

    const optimistic: ChatTurn = {
      decisionId: '',
      sessionId: previous ?? '',
      timestamp: new Date().toISOString(),
      user: text,
      reply: '',
      toolCalls: [],
      status: 'sending',
      exitCode: null,
      durationMs: 0,
      cost: null,
    }
    turns = [...turns, optimistic]
    await tick()
    scrollToEnd()

    try {
      const reply = await chatSend(
        target.path,
        text,
        previous ?? undefined,
        model.trim() || undefined,
      )
      sessionId = reply.sessionId
      viewSession = reply.sessionId
      // The signed decision and the chat block both landed in decisions.qmd.
      await docs.load(target, 'decisions', { force: true })
      await loadHistory(target, reply.sessionId)
    } catch (cause) {
      error = describeError(cause)
      turns = turns.filter((turn) => turn !== optimistic)
      await loadHistory(target, previous)
    } finally {
      sending = false
      textarea?.focus()
    }
  }

  function newChat(): void {
    if (sending) return
    sessionId = null
    viewSession = null
    turns = []
    message = ''
    error = null
    textarea?.focus()
  }

  function onComposerKey(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault()
      void send()
    }
  }

  function scrollToEnd(): void {
    if (listEl) listEl.scrollTop = listEl.scrollHeight
  }

  function replyHtml(text: string): string {
    const base = study.previewBaseUrl
    const id = chapter.id
    return renderQmd(text, {
      resolvePlot: (relative) => {
        if (base === null || !relative.startsWith('plots/')) return null
        const rest = relative.slice('plots/'.length)
        const encoded = rest.split('/').map(encodeURIComponent).join('/')
        return `${base}/plots/${encodeURIComponent(id)}/${encoded}`
      },
    })
  }

  function short(value: string, length = 10): string {
    return value.length > length ? `${value.slice(0, length)}…` : value
  }

  function formatTime(value: string): string {
    const date = new Date(value)
    return Number.isNaN(date.getTime())
      ? value
      : date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
  }

  function formatDuration(ms: number): string {
    if (ms < 1000) return `${ms} ms`
    if (ms < 60_000) return `${(ms / 1000).toFixed(1)} s`
    return `${Math.floor(ms / 60_000)}m ${Math.round((ms % 60_000) / 1000)}s`
  }

  function showDecisions(): void {
    study.setStage('decisions')
  }
</script>

<div class="chat">
  <header class="chat-head">
    <div class="title">
      <h3>Chat</h3>
      <span class="badge">{sessionId ? short(sessionId) : 'new session'}</span>
    </div>
    <span class="hint">read-only · signed · logged</span>
    <span class="spacer"></span>

    <label class="field">
      <span>Model</span>
      <input bind:value={model} placeholder="default" disabled={sending} />
    </label>
    <button type="button" class="ghost" disabled={sending || turns.length === 0} onclick={newChat}>
      New chat
    </button>
  </header>

  <div class="messages" bind:this={listEl}>
    {#if turns.length === 0}
      <div class="empty">
        <div class="empty-mark" aria-hidden="true">✦</div>
        <h4>Talk to the chapter agent</h4>
        <p>
          Ask about the mesh, the runs, a figure or the next step. This chat is
          <strong>read-only</strong>: the agent can read the chapter, but it cannot change
          a file. To make changes, run the build agent from the Decisions panel.
        </p>
        <p class="muted">
          Every message is signed as a read-only decision and logged in
          <code>decisions.qmd</code>.
        </p>
      </div>
    {/if}

    {#each turns as turn (turn.decisionId + turn.timestamp)}
      <article class="turn">
        <div class="user-row">
          <div class="bubble user">{turn.user}</div>
        </div>
        <div class="meta user-meta">
          {#if turn.decisionId}
            <button
              type="button"
              class="signed"
              title="Open the signed decision"
              onclick={showDecisions}
            >signed {short(turn.decisionId)}</button>
          {/if}
          <span>{formatTime(turn.timestamp)}</span>
        </div>

        {#if turn.reply}
          <div class="assistant-row">
            <div class="avatar" aria-hidden="true">✦</div>
            <div class="bubble assistant">{@html replyHtml(turn.reply)}</div>
          </div>
        {/if}

        {#if turn.toolCalls.length > 0}
          <details class="tools">
            <summary>
              {turn.toolCalls.length} tool call{turn.toolCalls.length === 1 ? '' : 's'}
            </summary>
            <ul>
              {#each turn.toolCalls as call (call.tool + call.input + call.output)}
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

        {#if turn.status !== 'ok' && turn.status !== 'sending'}
          <div class="turn-error">
            Run {turn.status}{#if turn.exitCode !== null} (exit {turn.exitCode}){/if}
          </div>
        {/if}

        {#if turn.durationMs > 0 || turn.cost !== null}
          <div class="meta">
            {formatDuration(turn.durationMs)}{#if turn.cost !== null} · ${turn.cost.toFixed(4)}{/if}
          </div>
        {/if}
      </article>
    {/each}

    {#if sending}
      <article class="turn">
        <div class="assistant-row">
          <div class="avatar" aria-hidden="true">✦</div>
          <div class="bubble assistant thinking">
            Thinking… <span>{elapsed}s</span>
          </div>
        </div>
      </article>
    {/if}
  </div>

  {#if error}
    <div class="error" role="alert">{error}</div>
  {/if}

  <div class="composer">
    <textarea
      bind:this={textarea}
      bind:value={message}
      placeholder="Ask about this chapter…"
      spellcheck="false"
      disabled={sending}
      onkeydown={onComposerKey}
    ></textarea>
    <button
      type="button"
      class="primary"
      disabled={!message.trim() || sending}
      onclick={send}
    >{sending ? 'Running…' : 'Send'}</button>
  </div>
</div>

<style>
  .chat {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg);
  }

  .chat-head {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.5rem;
    padding: 0.3rem 0.7rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel-alt);
    flex: none;
  }

  .title {
    display: flex;
    align-items: baseline;
    gap: 0.45rem;
  }

  .title h3 {
    margin: 0;
    font-size: 0.72rem;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .badge {
    font-family: var(--mono);
    font-size: 0.62rem;
    color: var(--muted);
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    padding: 0 0.4rem;
  }

  .hint {
    font-size: 0.68rem;
    color: var(--muted);
  }

  .spacer {
    flex: 1;
  }

  .field {
    display: flex;
    align-items: center;
    gap: 0.3rem;
    font-size: 0.68rem;
    color: var(--muted);
  }

  .field input {
    font: inherit;
    font-size: 0.7rem;
    height: 1.5rem;
    color: var(--text);
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 4px;
    padding: 0 0.3rem;
  }

  .field input {
    width: 10rem;
  }

  .ghost {
    font: inherit;
    font-size: 0.7rem;
    color: var(--text);
    background: none;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.14rem 0.5rem;
    cursor: pointer;
  }

  .ghost:hover:not(:disabled) {
    background: var(--hover);
  }

  .ghost:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .messages {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 1rem 1.4rem 1.4rem;
  }

  .turn {
    max-width: 62rem;
    margin: 0 auto 1.15rem;
  }

  .user-row {
    display: flex;
    justify-content: flex-end;
  }

  .assistant-row {
    display: flex;
    align-items: flex-start;
    gap: 0.5rem;
    margin-top: 0.5rem;
  }

  .bubble {
    max-width: min(46rem, 82%);
    padding: 0.5rem 0.7rem;
    border-radius: 9px;
    font-size: 0.84rem;
    line-height: 1.55;
    overflow-wrap: anywhere;
  }

  .bubble.user {
    color: #fff;
    background: var(--accent);
    border: 1px solid color-mix(in srgb, var(--accent) 75%, #000);
    white-space: pre-wrap;
  }

  .bubble.assistant {
    background: var(--panel);
    border: 1px solid var(--border);
    color: var(--text);
  }

  .bubble.assistant :global(p) {
    margin: 0.3em 0;
  }

  .bubble.assistant :global(p:first-child) {
    margin-top: 0;
  }

  .bubble.assistant :global(p:last-child) {
    margin-bottom: 0;
  }

  .bubble.assistant :global(pre) {
    overflow-x: auto;
    padding: 0.5rem;
    border-radius: 5px;
    background: var(--code-bg);
    font-size: 0.78rem;
  }

  .bubble.assistant :global(code) {
    font-family: var(--mono);
    font-size: 0.88em;
    background: var(--code-bg);
    border-radius: 3px;
    padding: 0.05em 0.22em;
  }

  .bubble.assistant :global(pre code) {
    background: none;
    padding: 0;
  }

  .bubble.assistant :global(ul),
  .bubble.assistant :global(ol) {
    margin: 0.35em 0;
    padding-left: 1.25rem;
  }

  .bubble.assistant :global(table) {
    border-collapse: collapse;
    margin: 0.4em 0;
    font-size: 0.9em;
  }

  .bubble.assistant :global(th),
  .bubble.assistant :global(td) {
    border: 1px solid var(--border-strong);
    padding: 0.2em 0.45em;
  }

  .avatar {
    flex: none;
    width: 1.5rem;
    height: 1.5rem;
    display: grid;
    place-items: center;
    border-radius: 50%;
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 12%, var(--panel));
    border: 1px solid color-mix(in srgb, var(--accent) 35%, var(--border));
    font-size: 0.72rem;
  }

  .meta {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    margin-top: 0.25rem;
    font-size: 0.66rem;
    color: var(--muted);
  }

  .user-meta {
    justify-content: flex-end;
  }

  .signed {
    font: inherit;
    font-family: var(--mono);
    font-size: 0.62rem;
    color: var(--ok);
    background: none;
    border: 1px solid color-mix(in srgb, var(--ok) 40%, var(--border));
    border-radius: 999px;
    padding: 0 0.35rem;
    cursor: pointer;
  }

  .signed:hover {
    background: color-mix(in srgb, var(--ok) 10%, transparent);
  }

  .tools {
    margin: 0.45rem 0 0 2rem;
    font-size: 0.72rem;
    color: var(--muted);
  }

  .tools summary {
    cursor: pointer;
    width: fit-content;
  }

  .tools ul {
    list-style: none;
    margin: 0.35rem 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    max-height: 14rem;
    overflow-y: auto;
  }

  .tools li {
    padding: 0.3rem 0.45rem;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--panel);
  }

  .tool-head {
    display: flex;
    align-items: baseline;
    gap: 0.4rem;
  }

  .tool-head code {
    font-family: var(--mono);
    color: var(--text);
    font-size: 0.7rem;
  }

  .tool-status {
    font-size: 0.62rem;
    color: var(--muted);
    border: 1px solid var(--border);
    border-radius: 999px;
    padding: 0 0.3rem;
  }

  .io {
    margin-top: 0.15rem;
    font-family: var(--mono);
    font-size: 0.66rem;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }

  .arrow {
    color: var(--muted);
  }

  .turn-error {
    margin: 0.35rem 0 0 2rem;
    font-size: 0.72rem;
    color: var(--danger);
  }

  .thinking {
    color: var(--muted);
  }

  .thinking span {
    font-variant-numeric: tabular-nums;
  }

  .empty {
    max-width: 34rem;
    margin: 4rem auto;
    text-align: center;
    color: var(--muted);
  }

  .empty-mark {
    width: 2.4rem;
    height: 2.4rem;
    margin: 0 auto 0.8rem;
    display: grid;
    place-items: center;
    border-radius: 50%;
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 12%, var(--panel));
    border: 1px solid color-mix(in srgb, var(--accent) 35%, var(--border));
  }

  .empty h4 {
    margin: 0 0 0.5rem;
    font-size: 0.95rem;
    color: var(--text);
  }

  .empty p {
    margin: 0.35rem 0;
    font-size: 0.8rem;
    line-height: 1.55;
  }

  .empty .muted {
    font-size: 0.72rem;
  }

  code {
    font-family: var(--mono);
    font-size: 0.9em;
  }

  .error {
    flex: none;
    padding: 0.35rem 0.7rem;
    font-size: 0.74rem;
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 10%, var(--panel));
    border-top: 1px solid var(--border);
  }

  .composer {
    flex: none;
    display: flex;
    align-items: flex-end;
    gap: 0.5rem;
    padding: 0.55rem 0.7rem;
    border-top: 1px solid var(--border);
    background: var(--panel);
  }

  .composer textarea {
    flex: 1;
    min-height: 2.5rem;
    max-height: 8rem;
    resize: vertical;
    font-family: var(--mono);
    font-size: 0.76rem;
    line-height: 1.5;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    padding: 0.4rem 0.55rem;
  }

  .composer textarea:focus {
    outline: 2px solid var(--accent);
    outline-offset: 0;
  }

  .composer .primary {
    font: inherit;
    font-size: 0.76rem;
    font-weight: 500;
    color: #fff;
    background: var(--accent);
    border: 1px solid var(--accent);
    border-radius: 5px;
    padding: 0.35rem 0.8rem;
    cursor: pointer;
  }

  .composer .primary:disabled {
    opacity: 0.45;
    cursor: default;
  }
</style>
