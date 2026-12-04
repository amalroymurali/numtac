<script lang="ts">
  import { tick, untrack } from 'svelte'
  import { agentInsert } from '../api'
  import type { ChapterEntry } from '../api'
  import { docs } from '../docs.svelte'
  import { describeError } from '../errors'
  import type { EditorHandle } from '../editor/handle'
  import QmdEditor from './QmdEditor.svelte'

  let { chapter }: { chapter: ChapterEntry } = $props()

  const MARKER = '<!-- NUMTAC_INSERT -->'

  let entry = $derived(docs.peek(chapter.id, 'instruct'))
  let handle = $state<EditorHandle | null>(null)

  let open = $state(false)
  let instruction = $state('')
  let busy = $state(false)
  let error = $state<string | null>(null)
  let notice = $state<string | null>(null)
  let anchor = $state({ left: 16, top: 16 })
  let offset = $state(0)
  let popover = $state<HTMLDivElement>()
  let input = $state<HTMLTextAreaElement>()

  $effect(() => {
    const target = chapter
    untrack(() => {
      void docs.load(target, 'instruct')
    })
  })

  function byteLength(text: string): number {
    return new TextEncoder().encode(text).length
  }

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} kB`
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  }

  function save(): void {
    void docs.save(chapter.id, 'instruct')
  }

  function reload(): void {
    void docs.reload(chapter.id, 'instruct')
  }

  function onEdit(text: string): void {
    docs.setText(chapter.id, 'instruct', text)
  }

  function openAgent(): void {
    if (!handle || !entry?.file) return

    offset = insertionPoint(entry.buffer, handle.cursorOffset())
    const coords = handle.coords(offset)
    const width = 390
    const left = coords
      ? Math.min(Math.max(coords.left, 12), window.innerWidth - width - 12)
      : 16
    let top = coords ? coords.bottom + 8 : 80
    if (top > window.innerHeight - 210) {
      top = Math.max((coords?.top ?? 220) - 200, 12)
    }

    anchor = { left, top }
    open = true
    error = null
    notice = null
    void tick().then(() => input?.focus())
  }

  function close(): void {
    if (busy) return
    open = false
    error = null
    handle?.focus()
  }

  /**
   * Block snippets never split a paragraph or a list item: if the caret is on
   * a line with text, the insertion goes after the blank line that ends the
   * block. On a blank line it stays exactly where the caret is.
   */
  function insertionPoint(text: string, cursor: number): number {
    const lineStart = text.lastIndexOf('\n', Math.max(cursor - 1, 0)) + 1
    const lineEnd = text.indexOf('\n', cursor)
    const lineText = text.slice(lineStart, lineEnd === -1 ? text.length : lineEnd)
    if (lineText.trim() === '') return cursor

    const rest = text.slice(cursor)
    const match = /\n[ \t]*\n/.exec(rest)
    return match ? cursor + match.index + match[0].length : text.length
  }

  /** Puts the marker on its own block so the model sees a clear insertion point. */
  function markCursor(text: string, at: number): string {
    const before = text.slice(0, at).replace(/\s+$/, '')
    const after = text.slice(at).replace(/^\s+/, '')
    return `${before}\n\n${MARKER}\n\n${after}`
  }

  /** Keeps block spacing sane when the snippet lands mid-paragraph. */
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

  async function send(): Promise<void> {
    if (!handle || !entry?.file || busy) return

    const text = instruction.trim()
    if (!text) {
      error = 'Write an instruction for the agent first.'
      return
    }

    const buffer = entry.buffer
    const at = offset

    busy = true
    error = null
    handle.setReadOnly(true)
    try {
      const result = await agentInsert(
        chapter.path,
        'instruct',
        text,
        markCursor(buffer, at),
      )
      handle.insert(at, pad(buffer, at, result.insertion))
      open = false
      instruction = ''
      notice = `Inserted ${result.insertion.length} characters from ${result.decision.id} — ⌘S to save`
      // The decision and the snippet are already in the workbench log.
      await docs.load(chapter, 'workbench', { force: true })
    } catch (cause) {
      error = describeError(cause)
    } finally {
      busy = false
      handle?.setReadOnly(false)
    }
  }

  function onKeydown(event: KeyboardEvent): void {
    if (!open) return
    if (event.key === 'Escape') {
      event.preventDefault()
      close()
    }
  }

  function onWindowClick(event: MouseEvent): void {
    if (!open || busy) return
    const target = event.target as Node
    if (popover?.contains(target)) return
    if (target instanceof Element && target.closest('.agent-trigger')) return
    close()
  }
</script>

<svelte:window onkeydown={onKeydown} onclick={onWindowClick} />

<div class="instruct">
  <div class="docbar">
    <span class="file">instruct.qmd</span>
    <span class="mode" title="Markdown is styled in place; the cursor reveals its source">live markdown</span>
    {#if entry?.dirty}
      <span class="dirty" title="Unsaved changes">● unsaved</span>
    {:else if entry?.notice}
      <span class="ok">{entry.notice}</span>
    {/if}
    {#if entry?.saving}
      <span class="muted">saving…</span>
    {/if}
    <span class="spacer"></span>
    {#if entry?.status === 'ready'}
      <span class="meta">{formatBytes(byteLength(entry.buffer))}</span>
    {/if}
    <button
      type="button"
      class="agent-trigger"
      disabled={!entry?.file}
      title="Ask the agent to draft text at the cursor (⌘⏎)"
      onclick={openAgent}
    >
      <span class="spark" aria-hidden="true">✦</span> Agent at cursor <kbd>⌘⏎</kbd>
    </button>
    <button
      type="button"
      class="save"
      disabled={!entry?.dirty || entry?.saving}
      onclick={save}
    >
      Save <kbd>⌘S</kbd>
    </button>
  </div>

  {#if notice}
    <div class="banner ok" role="status">{notice}</div>
  {/if}

  {#if entry?.error}
    <div class="doc-error" role="alert">
      <span>{entry.error}</span>
      <button type="button" onclick={reload}>Reload from disk</button>
    </div>
  {/if}

  {#if !entry || entry.status === 'loading'}
    <div class="state">Loading instruct.qmd…</div>
  {:else if entry.status === 'error'}
    <div class="state error">{entry.error}</div>
  {:else if entry.file}
    <div class="surface">
      <QmdEditor
        bind:handle
        text={entry.buffer}
        docKey={entry.key}
        revision={entry.revision}
        mode="live"
        onAgentKey={openAgent}
        onChange={onEdit}
      />
    </div>
  {/if}
</div>

{#if open && entry?.file}
  <div
    class="agent-pop"
    role="dialog"
    aria-label="Ask the agent to write at the cursor"
    style="left: {anchor.left}px; top: {anchor.top}px"
    bind:this={popover}
  >
    <div class="pop-head">
      <span class="spark" aria-hidden="true">✦</span>
      <span class="pop-title">Agent at the cursor</span>
      <span class="meta">instruct.qmd</span>
    </div>

    <textarea
      bind:this={input}
      bind:value={instruction}
      placeholder="e.g. Add a paragraph defining the friction Reynolds number and why Re_tau = 180 is the baseline."
      spellcheck="false"
      disabled={busy}
    ></textarea>

    {#if error}
      <p class="pop-error" role="alert">{error}</p>
    {/if}

    <div class="pop-actions">
      <span class="pop-hint">
        {busy
          ? 'Drafting…'
          : 'The snippet lands here; nothing is saved until you press ⌘S.'}
      </span>
      <button type="button" class="ghost" disabled={busy} onclick={close}>Cancel</button>
      <button
        type="button"
        class="primary"
        disabled={busy || !instruction.trim()}
        onclick={send}
      >
        {busy ? 'Drafting…' : 'Insert'}
      </button>
    </div>
  </div>
{/if}

<style>
  .instruct {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .docbar {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    padding: 0.22rem 0.7rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel);
    font-size: 0.72rem;
    color: var(--muted);
    flex: none;
  }

  .file {
    font-family: var(--mono);
    color: var(--text);
  }

  .mode {
    font-size: 0.64rem;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--muted);
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    padding: 0 0.4rem;
  }

  .meta {
    font-variant-numeric: tabular-nums;
  }

  .spacer {
    flex: 1;
  }

  .dirty {
    color: var(--warn);
    font-weight: 600;
  }

  .ok {
    color: var(--ok);
  }

  .muted {
    color: var(--muted);
  }

  .agent-trigger {
    font: inherit;
    font-size: 0.72rem;
    color: var(--text);
    background: none;
    border: 1px solid color-mix(in srgb, var(--accent) 45%, var(--border-strong));
    border-radius: 5px;
    padding: 0.14rem 0.55rem;
    cursor: pointer;
  }

  .agent-trigger:hover:not(:disabled) {
    background: var(--hover);
  }

  .agent-trigger:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .spark {
    color: var(--accent);
    font-size: 0.9em;
    margin-right: 0.1rem;
  }

  .save {
    font: inherit;
    font-size: 0.72rem;
    color: var(--text);
    background: var(--panel-alt);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.16rem 0.5rem;
    cursor: pointer;
  }

  .save:hover:not(:disabled) {
    background: var(--hover);
  }

  .save:disabled {
    opacity: 0.45;
    cursor: default;
  }

  kbd {
    font-family: var(--mono);
    font-size: 0.9em;
    color: var(--muted);
  }

  .banner {
    padding: 0.32rem 0.7rem;
    font-size: 0.74rem;
    border-bottom: 1px solid var(--border);
    flex: none;
  }

  .banner.ok {
    color: var(--ok);
    background: color-mix(in srgb, var(--ok) 10%, var(--panel));
  }

  .doc-error {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.4rem 0.8rem;
    font-size: 0.78rem;
    color: var(--text);
    background: color-mix(in srgb, var(--danger) 12%, var(--panel));
    border-bottom: 1px solid color-mix(in srgb, var(--danger) 35%, var(--border));
    flex: none;
  }

  .doc-error button {
    font: inherit;
    font-size: 0.74rem;
    padding: 0.15rem 0.5rem;
    border-radius: 5px;
    border: 1px solid var(--border-strong);
    background: var(--panel);
    color: var(--text);
    cursor: pointer;
  }

  .surface {
    flex: 1;
    min-height: 0;
  }

  .state {
    margin: auto;
    padding: 2rem;
    font-size: 0.85rem;
    color: var(--muted);
  }

  .state.error {
    color: var(--danger);
  }

  .agent-pop {
    position: fixed;
    z-index: 50;
    width: 24rem;
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
    padding: 0.6rem;
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 9px;
    box-shadow: 0 18px 50px rgb(0 0 0 / 32%);
  }

  .pop-head {
    display: flex;
    align-items: baseline;
    gap: 0.35rem;
    font-size: 0.74rem;
  }

  .pop-title {
    font-weight: 600;
  }

  .pop-head .meta {
    margin-left: auto;
    font-family: var(--mono);
    font-size: 0.68rem;
    color: var(--muted);
  }

  textarea {
    font-family: var(--mono);
    font-size: 0.76rem;
    line-height: 1.5;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    padding: 0.4rem 0.5rem;
    resize: vertical;
    min-height: 4.2rem;
    max-height: 10rem;
  }

  textarea:focus {
    outline: 2px solid var(--accent);
    outline-offset: 0;
  }

  .pop-error {
    margin: 0;
    font-size: 0.72rem;
    color: var(--danger);
  }

  .pop-actions {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }

  .pop-hint {
    flex: 1;
    font-size: 0.66rem;
    line-height: 1.35;
    color: var(--muted);
  }

  .ghost,
  .primary {
    font: inherit;
    font-size: 0.74rem;
    border-radius: 5px;
    padding: 0.2rem 0.6rem;
    cursor: pointer;
  }

  .ghost {
    color: var(--text);
    background: none;
    border: 1px solid var(--border-strong);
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
</style>
