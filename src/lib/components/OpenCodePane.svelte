<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import {
    auditWebEdit,
    opencodeChatUrl,
    opencodeLastReply,
    readStageFile,
    type ChapterEntry,
    type OpenCodeReply,
  } from '../api'
  import { activeEditor } from '../activeEditor.svelte'
  import { docs } from '../docs.svelte'
  import { describeError } from '../errors'
  import { promote } from '../promote.svelte'
  import { study } from '../study.svelte'
  import { AUDITED_STAGES, STAGE_LABELS, type Stage } from '../stages'

  let {
    chapter,
    stage,
    oncollapse,
  }: { chapter: ChapterEntry; stage: Stage; oncollapse: () => void } = $props()

  let webUrl = $state<string | null>(null)
  let webOrigin = $state<string | null>(null)
  let sessionId = $state<string | null>(null)
  let loading = $state(true)
  let busy = $state(false)
  let error = $state<string | null>(null)
  let notice = $state<string | null>(null)
  let loadSeq = 0

  let seen = new Map<string, { fingerprint: string; text: string }>()
  let attempted = new Set<string>()

  let diskChanged = $state(false)
  let changedFingerprint = $state<string | null>(null)
  let ignoredFingerprint = $state<string | null>(null)

  let chatTitle = $derived(
    `Studio · ${study.index?.name ?? 'study'} · ${chapter.id}`,
  )
  let stageLabel = $derived(STAGE_LABELS[stage])
  let readOnlyFile = $derived(stage === 'instruct')
  let canAdd = $derived(
    Boolean(activeEditor.handle) &&
      activeEditor.stage === stage &&
      activeEditor.chapterId === chapter.id,
  )

  $effect(() => {
    const target = chapter
    untrack(() => {
      void loadChat(target, false)
    })
  })

  $effect(() => {
    // A conflict belongs to the stage that showed it.
    stage
    diskChanged = false
    changedFingerprint = null
    ignoredFingerprint = null
  })

  $effect(() => {
    // A new chapter starts a new file history: nothing pre-existing is audited.
    chapter
    seen = new Map()
    attempted = new Set()
  })

  $effect(() => {
    const target = chapter
    const activeStage = stage
    let stopped = false

    const check = async () => {
      // Every prose file is watched, not just the one on screen: the agent may
      // write draft.qmd while the scientist is on ScratchPad.
      for (const prose of AUDITED_STAGES) {
        const key = `${target.id}::${prose}`
        try {
          const file = await readStageFile(target.path, prose)
          if (stopped) return

          const previous = seen.get(key)
          if (!previous) {
            // First sight of this file: record it, never audit what was there.
            seen.set(key, { fingerprint: file.fingerprint, text: file.text })
          } else if (previous.fingerprint !== file.fingerprint) {
            const known = docs.peek(target.id, prose)
            // An in-flight app save is not a web edit: the entry's file is
            // updated in the same assignment that clears `saving`.
            const appSaved =
              Boolean(known?.saving) ||
              known?.file?.fingerprint === file.fingerprint
            if (!appSaved && sessionId && !attempted.has(file.fingerprint)) {
              try {
                await auditWebEdit(
                  target.path,
                  prose,
                  sessionId,
                  previous.text,
                  file.text,
                )
              } catch (cause) {
                // A broken audit must never stop the scientist working, and it
                // must not retry every tick.
                attempted.add(file.fingerprint)
                error = describeError(cause)
              }
            }
            seen.set(key, { fingerprint: file.fingerprint, text: file.text })
          }

          // The reload/conflict decision belongs to the stage on screen and is
          // made against the editor's copy, not against this cache.
          if (prose !== activeStage) continue
          const current = docs.peek(target.id, prose)
          if (!current || current.status !== 'ready' || !current.file) continue
          if (file.fingerprint === current.file.fingerprint) {
            diskChanged = false
            ignoredFingerprint = null
            continue
          }
          if (ignoredFingerprint === file.fingerprint) continue
          if (!current.dirty) {
            await docs.load(target, prose, { force: true })
            if (!stopped) {
              notice = `${prose}.qmd reloaded after an external edit.`
            }
          } else {
            changedFingerprint = file.fingerprint
            diskChanged = true
          }
        } catch {
          // The watcher is best-effort; the editor's own reload still works.
        }
      }
    }

    // Seed immediately: a change made right after the pane mounts must be
    // compared against the file as it was then, not as it is 1.5 s later.
    void check()
    const timer = setInterval(check, 1500)
    return () => {
      stopped = true
      clearInterval(timer)
    }
  })

  onMount(() => {
    window.addEventListener('message', onMessage)
    return () => window.removeEventListener('message', onMessage)
  })

  async function loadChat(target: ChapterEntry, fresh: boolean): Promise<void> {
    const seq = ++loadSeq
    const title = chatTitle
    loading = true
    error = null
    notice = null
    sessionId = null
    webUrl = null
    webOrigin = null
    try {
      const next = await opencodeChatUrl(
        title,
        target.path,
        fresh,
        'stage-write',
      )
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

  function retry(): void {
    void loadChat(chapter, false)
  }

  function newChat(): void {
    void loadChat(chapter, true)
  }

  async function currentReply(): Promise<OpenCodeReply | null> {
    if (!sessionId) {
      notice = 'OpenCode is not connected yet.'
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

  async function addToStage(): Promise<void> {
    const editor = activeEditor.handle
    if (!editor || activeEditor.stage !== stage || activeEditor.chapterId !== chapter.id) {
      notice = `The ${stageLabel} editor is still loading.`
      return
    }
    const reply = await currentReply()
    if (!reply) return

    const doc = editor.text()
    const at = editor.cursorOffset()
    editor.replaceRange(at, at, pad(doc, at, reply.text.trim()))
    editor.focus()
    notice = `Reply added to ${stage}.qmd — unsaved; ⌘S to save.`
  }

  async function makeDecision(): Promise<void> {
    const reply = await currentReply()
    if (!reply) return
    promote.proposeDecision(condense(reply.text))
    study.setStage('decisions')
  }

  async function reloadFromDisk(): Promise<void> {
    try {
      await docs.load(chapter, stage, { force: true })
      diskChanged = false
      ignoredFingerprint = null
      notice = `${stage}.qmd reloaded from disk.`
    } catch (cause) {
      error = describeError(cause)
    }
  }

  function keepMine(): void {
    ignoredFingerprint = changedFingerprint
    diskChanged = false
  }

  function onMessage(event: MessageEvent): void {
    if (event.origin !== webOrigin) return
    const data = event.data as { type?: unknown; sessionId?: unknown } | null
    if (!data || data.type !== 'numtac-opencode-session') return
    sessionId = typeof data.sessionId === 'string' ? data.sessionId : null
    notice = null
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
</script>

<aside class="opencode" aria-label="OpenCode">
  <header class="pane-head">
    <div class="head-row">
      <span class="spark" aria-hidden="true">✦</span>
      <span class="title">OpenCode</span>
      <span class="badge">shared</span>
      <span class="stage">{stageLabel}</span>
      {#if readOnlyFile}
        <span class="badge readonly" title="The OpenCode session cannot write instruct.qmd">
          read-only file
        </span>
      {/if}
      <span class="spacer"></span>
      {#if sessionId}
        <span class="session" title={sessionId}>{short(sessionId)}</span>
      {/if}
      <button
        type="button"
        class="ghost collapse"
        title="Collapse the OpenCode pane"
        aria-label="Collapse the OpenCode pane"
        onclick={oncollapse}
      >»</button>
    </div>
    <div class="head-actions">
      <button
        type="button"
        class="ghost small"
        disabled={loading || busy}
        title="Start a new shared conversation for this chapter"
        onclick={newChat}
      >New chat</button>
      <button
        type="button"
        class="ghost small"
        disabled={loading || busy || !canAdd || !sessionId}
        title="Insert the newest reply at the cursor in {stage}.qmd"
        onclick={addToStage}
      >Add to {stageLabel}</button>
      <button
        type="button"
        class="primary small"
        disabled={loading || busy || !sessionId}
        title="Prefill the Decisions composer with the newest reply"
        onclick={makeDecision}
      >Make decision</button>
    </div>
  </header>

  {#if notice}
    <div class="banner ok" role="status">{notice}</div>
  {/if}
  {#if diskChanged}
    <div class="banner warn" role="status">
      <span>{stage}.qmd changed on disk while you have unsaved edits.</span>
      <span class="banner-actions">
        <button type="button" class="ghost small" onclick={reloadFromDisk}>Reload</button>
        <button type="button" class="ghost small" onclick={keepMine}>Keep mine</button>
      </span>
    </div>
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
        title="OpenCode"
        allow="clipboard-read; clipboard-write"
      ></iframe>
    {:else if loading}
      <div class="state">Starting the OpenCode session…</div>
    {:else}
      <div class="state">
        <p>The OpenCode web UI is unavailable.</p>
        <button type="button" class="ghost" onclick={retry}>Try again</button>
      </div>
    {/if}
  </div>
</aside>

<style>
  .opencode {
    height: 100%;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--panel-alt);
    overflow: hidden;
  }

  .pane-head {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 0.28rem;
    padding: 0.32rem 0.5rem 0.38rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel);
  }

  .head-row {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    min-width: 0;
    font-size: 0.72rem;
    color: var(--muted);
  }

  .head-actions {
    display: flex;
    align-items: center;
    gap: 0.3rem;
    flex-wrap: wrap;
  }

  .title {
    font-weight: 600;
    color: var(--text);
  }

  .spark {
    color: var(--accent);
  }

  .badge {
    font-size: 0.6rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    padding: 0 0.35rem;
    white-space: nowrap;
  }

  .badge.readonly {
    color: var(--warn);
    border-color: color-mix(in srgb, var(--warn) 45%, var(--border-strong));
  }

  .stage {
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .session {
    font-family: var(--mono);
    font-size: 0.64rem;
    color: var(--muted);
    white-space: nowrap;
  }

  .spacer {
    flex: 1;
  }

  button {
    font: inherit;
    font-size: 0.7rem;
    border-radius: 5px;
    padding: 0.15rem 0.45rem;
    cursor: pointer;
    border: 1px solid var(--border-strong);
    background: var(--panel);
    color: var(--text);
  }

  button:hover:not(:disabled) {
    background: var(--hover);
  }

  button:disabled {
    opacity: 0.45;
    cursor: default;
  }

  button.ghost {
    background: transparent;
  }

  button.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: #fff;
    font-weight: 500;
  }

  button.collapse {
    font-size: 0.8rem;
    line-height: 1;
    padding: 0.12rem 0.34rem;
  }

  .banner {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    padding: 0.3rem 0.5rem;
    font-size: 0.68rem;
    line-height: 1.35;
    border-bottom: 1px solid var(--border);
    color: var(--text);
  }

  .banner.ok {
    background: color-mix(in srgb, var(--ok) 12%, var(--panel));
  }

  .banner.warn {
    background: color-mix(in srgb, var(--warn) 14%, var(--panel));
    border-bottom-color: color-mix(in srgb, var(--warn) 40%, var(--border));
  }

  .banner.error {
    background: color-mix(in srgb, var(--danger) 12%, var(--panel));
    border-bottom-color: color-mix(in srgb, var(--danger) 35%, var(--border));
  }

  .banner-actions {
    display: flex;
    gap: 0.25rem;
    flex: none;
  }

  .frame-wrap {
    flex: 1;
    min-height: 0;
    background: var(--panel);
  }

  iframe {
    display: block;
    width: 100%;
    height: 100%;
    border: 0;
    background: var(--panel);
  }

  .state {
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 0.6rem;
    padding: 1rem;
    text-align: center;
    font-size: 0.78rem;
    color: var(--muted);
  }

  .state p {
    margin: 0;
  }
</style>
