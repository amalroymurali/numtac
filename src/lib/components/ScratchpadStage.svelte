<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import {
    opencodeChatUrl,
    opencodeLastReply,
    type ChapterEntry,
    type OpenCodeReply,
  } from '../api'
  import { startColumnDrag } from '../drag'
  import type { EditorHandle } from '../editor/handle'
  import { describeError } from '../errors'
  import { promote } from '../promote.svelte'
  import { study } from '../study.svelte'
  import { ui } from '../ui.svelte'
  import ProseStage from './ProseStage.svelte'

  let { chapter }: { chapter: ChapterEntry } = $props()

  let splitEl = $state<HTMLDivElement>()
  let editor = $state<EditorHandle | null>(null)
  let webUrl = $state<string | null>(null)
  let webOrigin = $state<string | null>(null)
  let sessionId = $state<string | null>(null)
  let loading = $state(true)
  let busy = $state(false)
  let error = $state<string | null>(null)
  let notice = $state<string | null>(null)
  /** Guards against an older chapter's chat load overwriting a newer one. */
  let loadSeq = 0

  let chatTitle = $derived(
    `ScratchPad · ${study.index?.name ?? 'study'} · ${chapter.id}`,
  )

  $effect(() => {
    const target = chapter
    const title = chatTitle
    untrack(() => {
      void loadChat(target, title)
    })
  })

  onMount(() => {
    window.addEventListener('message', onMessage)
    return () => window.removeEventListener('message', onMessage)
  })

  async function loadChat(
    target: ChapterEntry,
    title: string,
    fresh = false,
  ): Promise<void> {
    const seq = ++loadSeq
    loading = true
    error = null
    notice = null
    sessionId = null
    webUrl = null
    webOrigin = null
    try {
      const label = title.trim() || `ScratchPad · ${target.id}`
      const next = await opencodeChatUrl(label, study.index?.root, fresh)
      if (seq !== loadSeq) return
      webOrigin = new URL(next.url, window.location.href).origin
      webUrl = next.url
      sessionId = next.sessionId
    } catch (cause) {
      if (seq !== loadSeq) return
      error = describeError(cause)
    } finally {
      if (seq === loadSeq) loading = false
    }
  }

  async function newChat(): Promise<void> {
    if (busy) return
    busy = true
    try {
      await loadChat(chapter, chatTitle, true)
    } finally {
      busy = false
    }
  }

  function retry(): void {
    void loadChat(chapter, chatTitle)
  }

  async function currentReply(): Promise<OpenCodeReply | null> {
    if (!sessionId) {
      notice = 'Open a chat on the right first.'
      return null
    }
    busy = true
    error = null
    notice = null
    try {
      const reply = await opencodeLastReply(sessionId)
      if (!reply) {
        notice = 'No assistant reply in this chat yet.'
        return null
      }
      return reply
    } catch (cause) {
      error = describeError(cause)
      return null
    } finally {
      busy = false
    }
  }

  async function addToScratchpad(): Promise<void> {
    if (!editor) {
      notice = 'The ScratchPad editor is still loading.'
      return
    }
    const reply = await currentReply()
    if (!reply) return

    const doc = editor.text()
    const at = editor.cursorOffset()
    editor.replaceRange(at, at, pad(doc, at, reply.text.trim()))
    editor.focus()
    notice = 'Reply added to scratchpad.qmd — unsaved; ⌘S to save.'
  }

  async function makeDecision(): Promise<void> {
    const reply = await currentReply()
    if (!reply) return
    promote.proposeDecision(condense(reply.text))
    study.setStage('decisions')
  }

  function onMessage(event: MessageEvent): void {
    if (event.origin !== webOrigin) return
    const data = event.data as { type?: unknown; sessionId?: unknown } | null
    if (!data || data.type !== 'numtac-opencode-session') return
    sessionId = typeof data.sessionId === 'string' ? data.sessionId : null
    notice = null
  }

  function setEditor(value: EditorHandle | null): void {
    editor = value
  }

  /** Keeps block spacing sane when the reply lands mid-paragraph. */
  function pad(text: string, at: number, snippet: string): string {
    const before = text.slice(0, at)
    const after = text.slice(at)
    let out = snippet.trim()

    if (before.length > 0 && !before.endsWith('\n\n')) {
      out = (before.endsWith('\n') ? '\n' : '\n\n') + out
    }
    if (after.length > 0 && !after.startsWith('\n\n')) {
      out += after.startsWith('\n') ? '\n' : '\n\n'
    }
    return out
  }

  /** A decision is one line: take the gist of the reply, not the whole essay. */
  function condense(text: string): string {
    const paragraphs = text
      .split(/\n\s*\n/)
      .map((part) => part.trim())
      .filter((part) => part.length > 0)
    const clean = (part: string): string =>
      part
        .replace(/^#{1,6}\s+/, '')
        .replace(/^[-*+]\s+/, '')
        .replace(/^\d+[.)]\s+/, '')
        .replace(/^>\s+/, '')
        .replace(/\s+/g, ' ')
        .trim()
    // Skip a bare heading such as "## Summary"; the decision needs the gist.
    const first =
      paragraphs.find(
        (part) => !/^#{1,6}\s+[^\n]*$/.test(part) && clean(part).length >= 12,
      ) ??
      paragraphs[0] ??
      text.trim()
    const cleaned = clean(first)
    return cleaned.length > 240 ? `${cleaned.slice(0, 239)}…` : cleaned
  }

  function short(value: string, length = 10): string {
    return value.length > length ? `${value.slice(0, length)}…` : value
  }

  function startSplitDrag(event: PointerEvent): void {
    const rect = splitEl?.getBoundingClientRect()
    if (!rect) return
    startColumnDrag(event, (clientX) => {
      ui.setScratchRatio((clientX - rect.left) / rect.width)
    })
  }

  function onSplitKey(event: KeyboardEvent): void {
    if (event.key === 'ArrowLeft') {
      event.preventDefault()
      ui.setScratchRatio(ui.scratchRatio - 0.02)
    } else if (event.key === 'ArrowRight') {
      event.preventDefault()
      ui.setScratchRatio(ui.scratchRatio + 0.02)
    }
  }
</script>

<div class="scratchpad">
  <div
    class="split"
    bind:this={splitEl}
    style="grid-template-columns: {ui.scratchRatio * 100}% 6px minmax(0, 1fr)"
  >
    <div class="pane editor">
      <ProseStage {chapter} stage="scratchpad" onready={setEditor} />
    </div>

    <!-- A splitter is an interactive separator; the ARIA pattern needs both. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      class="gutter"
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize the ScratchPad editor and chat"
      tabindex="0"
      title="Drag to resize · double-click to reset"
      onpointerdown={startSplitDrag}
      ondblclick={() => ui.resetScratch()}
      onkeydown={onSplitKey}
    ></div>

    <div class="pane chat">
      <header class="chatbar">
        <span class="chat-title">OpenCode</span>
        <span class="badge">free chat</span>
        <span class="hint">Plan agent · audited shell</span>
        {#if sessionId}
          <span class="session" title={sessionId}>{short(sessionId)}</span>
        {/if}
        <span class="spacer"></span>
        <button
          type="button"
          class="ghost"
          disabled={loading || busy}
          title="Start a new read-only conversation"
          onclick={newChat}
        >New chat</button>
        <button
          type="button"
          class="ghost"
          disabled={loading || busy || !sessionId}
          title="Insert the newest reply into scratchpad.qmd (unsaved)"
          onclick={addToScratchpad}
        >Add to ScratchPad</button>
        <button
          type="button"
          class="primary"
          disabled={loading || busy || !sessionId}
          title="Prefill the Decisions composer with the newest reply"
          onclick={makeDecision}
        >Make decision</button>
      </header>

      {#if notice}
        <div class="banner ok" role="status">{notice}</div>
      {/if}

      {#if error}
        <div class="banner error" role="alert">
          <span>{error}</span>
          <button type="button" class="ghost small" onclick={retry}>Retry</button>
        </div>
      {/if}

      <div class="frame-wrap">
        {#if webUrl}
          <iframe
            src={webUrl}
            title="OpenCode chat"
            allow="clipboard-read; clipboard-write"
          ></iframe>
        {:else if loading}
          <div class="state">Starting the OpenCode chat…</div>
        {:else}
          <div class="state">
            <p>The OpenCode web chat is unavailable.</p>
            <button type="button" class="ghost" onclick={retry}>Try again</button>
          </div>
        {/if}
      </div>
    </div>
  </div>
</div>

<style>
  .scratchpad {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .split {
    flex: 1;
    min-height: 0;
    display: grid;
  }

  .pane {
    min-height: 0;
    min-width: 0;
  }

  .pane.editor {
    display: flex;
    flex-direction: column;
    background: var(--panel-alt);
    overflow: hidden;
  }

  .pane.chat {
    display: flex;
    flex-direction: column;
    background: var(--bg);
    overflow: hidden;
  }

  .gutter {
    position: relative;
    min-height: 0;
    background: var(--panel);
    cursor: col-resize;
    touch-action: none;
  }

  .gutter::before {
    content: '';
    position: absolute;
    top: 0;
    bottom: 0;
    left: 50%;
    width: 1px;
    transform: translateX(-50%);
    background: var(--border);
  }

  .gutter:hover::before,
  .gutter:focus-visible::before {
    width: 2px;
    background: var(--accent);
  }

  .gutter:focus-visible {
    outline: none;
  }

  .chatbar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.35rem;
    padding: 0.3rem 0.55rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel-alt);
    flex: none;
  }

  .chat-title {
    font-size: 0.72rem;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .badge {
    font-size: 0.62rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    padding: 0 0.4rem;
  }

  .hint {
    font-size: 0.66rem;
    color: var(--muted);
  }

  .session {
    font-family: var(--mono);
    font-size: 0.62rem;
    color: var(--muted);
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    padding: 0 0.4rem;
  }

  .spacer {
    flex: 1;
  }

  .ghost,
  .primary {
    font: inherit;
    font-size: 0.7rem;
    border-radius: 5px;
    padding: 0.16rem 0.55rem;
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

  .primary {
    color: #fff;
    background: var(--accent);
    border: 1px solid var(--accent);
    font-weight: 500;
  }

  .ghost:disabled,
  .primary:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .ghost.small {
    font-size: 0.66rem;
    padding: 0.1rem 0.4rem;
  }

  .frame-wrap {
    flex: 1;
    min-height: 0;
    position: relative;
    background: var(--bg);
  }

  iframe {
    width: 100%;
    height: 100%;
    border: none;
    background: var(--bg);
    display: block;
  }

  .state {
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 0.6rem;
    padding: 1.5rem;
    font-size: 0.82rem;
    color: var(--muted);
    text-align: center;
  }

  .state p {
    margin: 0;
  }

  .banner {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.32rem 0.7rem;
    font-size: 0.72rem;
    border-bottom: 1px solid var(--border);
    flex: none;
  }

  .banner.ok {
    color: var(--ok);
    background: color-mix(in srgb, var(--ok) 10%, var(--panel));
  }

  .banner.error {
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 10%, var(--panel));
  }

  .banner span {
    flex: 1;
  }
</style>
