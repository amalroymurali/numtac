<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
  import { agentInsert, listPlots, type ChapterEntry, type PlotEntry } from '../api'
  import { docs } from '../docs.svelte'
  import { startColumnDrag } from '../drag'
  import { describeError } from '../errors'
  import type { EditorHandle } from '../editor/handle'
  import {
    setFigureHandler,
    setMathHandler,
    setPlotResolver,
    type MathTarget,
  } from '../editor/livePreview'
  import type { Stage } from '../stages'
  import { study } from '../study.svelte'
  import { ui } from '../ui.svelte'
  import MathEditor from './MathEditor.svelte'
  import ProvenancePanel from './ProvenancePanel.svelte'
  import QmdEditor from './QmdEditor.svelte'

  let { chapter, stage }: { chapter: ChapterEntry; stage: Stage } = $props()

  const MARKER = '<!-- NUMTAC_INSERT -->'

  let entry = $derived(docs.peek(chapter.id, stage))
  let handle = $state<EditorHandle | null>(null)
  let splitEl = $state<HTMLDivElement>()

  // Results is the only prose panel with a second surface: the provenance
  // report. It shares the editor/preview divider with Draft and Publish.
  let showProvenance = $derived(stage === 'results')

  let open = $state(false)
  let instruction = $state('')
  let busy = $state(false)
  let error = $state<string | null>(null)
  let notice = $state<string | null>(null)
  let anchor = $state({ left: 16, top: 16 })
  let offset = $state(0)
  let popover = $state<HTMLDivElement>()
  let input = $state<HTMLTextAreaElement>()

  let mathTarget = $state<MathTarget | null>(null)
  let mathAnchor = $state({ left: 16, top: 16 })

  let plotOpen = $state(false)
  let plots = $state<PlotEntry[] | null>(null)
  let plotError = $state<string | null>(null)
  let plotLoading = $state(false)
  let plotAnchor = $state({ left: 16, top: 16 })

  $effect(() => {
    const target = chapter
    const currentStage = stage
    // Switching between two live-editor panels reuses this component, so the
    // stage must be a tracked dependency; the load itself stays untracked.
    untrack(() => {
      void docs.load(target, currentStage)
    })
  })

  // Every rendered equation calls this when clicked.
  onMount(() => {
    setMathHandler(openMath)
    setFigureHandler((from) => handle?.select(from))
    return () => {
      setMathHandler(null)
      setFigureHandler(null)
    }
  })

  // Figures are served by the loopback plot server, exactly like the preview.
  $effect(() => {
    const base = study.previewBaseUrl
    const id = chapter.id
    setPlotResolver((relative) => {
      if (base === null) return null
      // The markdown path is `plots/<file>`; the server route is `/plots/<chapter>/`.
      const cleaned = relative.replace(/^\.?\/?plots\//, '')
      const encoded = cleaned.split('/').map(encodeURIComponent).join('/')
      return `${base}/plots/${encodeURIComponent(id)}/${encoded}`
    })
    return () => setPlotResolver(null)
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
    void docs.save(chapter.id, stage)
  }

  function reload(): void {
    void docs.reload(chapter.id, stage)
  }

  function onEdit(text: string): void {
    docs.setText(chapter.id, stage, text)
  }

  function place(
    coords: { left: number; top: number; bottom: number } | null,
    width: number,
    height: number,
  ): { left: number; top: number } {
    const left = coords
      ? Math.min(Math.max(coords.left, 12), window.innerWidth - width - 12)
      : 16
    let top = coords ? coords.bottom + 8 : 80
    if (top + height > window.innerHeight - 12) {
      top = Math.max((coords?.top ?? height + 20) - height - 8, 12)
    }
    return { left, top }
  }

  function openAgent(): void {
    if (!handle || !entry?.file) return

    plotOpen = false
    if (mathTarget) closeMath()
    offset = insertionPoint(entry.buffer, handle.cursorOffset())
    anchor = place(handle.coords(offset), 390, 210)
    open = true
    error = null
    notice = null
    void tick().then(() => input?.focus())
  }

  function openMath(target: MathTarget): void {
    if (!handle) return
    plotOpen = false
    if (open) open = false
    mathAnchor = place(handle.coords(target.from), 432, 340)
    mathTarget = target
    handle.setReadOnly(true)
  }

  function closeMath(): void {
    mathTarget = null
    handle?.setReadOnly(false)
    handle?.focus()
  }

  function applyMath(tex: string, display: boolean): void {
    const target = mathTarget
    if (!handle || !target) return

    const trimmed = tex.trim()
    let replacement = ''
    if (trimmed) {
      if (display) {
        if (target.multiline) {
          replacement = `$$\n${trimmed}\n$$`
        } else if (target.display) {
          replacement = `$$${trimmed}$$`
        } else {
          // inline → display: give the equation its own block.
          replacement = `\n\n$$\n${trimmed}\n$$\n\n`
        }
      } else {
        replacement = `$${trimmed}$`
      }
    }

    // `$x$$y$` would read as a display delimiter; keep adjacent equations apart.
    const buffer = entry?.buffer ?? ''
    if (replacement.startsWith('$') && buffer[target.from - 1] === '$') {
      replacement = ` ${replacement}`
    }
    if (replacement.endsWith('$') && buffer[target.to] === '$') {
      replacement = `${replacement} `
    }

    handle.replaceRange(target.from, target.to, replacement)
    mathTarget = null
    handle.setReadOnly(false)
    handle.focus()
  }

  function humanize(name: string): string {
    const base = name.replace(/\.[^.]+$/, '').replace(/[-_]+/g, ' ')
    return base.charAt(0).toUpperCase() + base.slice(1)
  }

  function slug(name: string): string {
    return name
      .replace(/\.[^.]+$/, '')
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-|-$/g, '')
  }

  async function loadPlots(): Promise<void> {
    plotLoading = true
    plotError = null
    try {
      plots = await listPlots(chapter.path)
    } catch (cause) {
      plots = []
      plotError = describeError(cause)
    } finally {
      plotLoading = false
    }
  }

  function openPlots(event: MouseEvent): void {
    if (!entry?.file || busy) return
    if (open) open = false
    if (mathTarget) closeMath()

    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect()
    plotAnchor = {
      left: Math.min(Math.max(rect.left - 110, 12), window.innerWidth - 340),
      top: rect.bottom + 6,
    }
    plotOpen = true
    if (!plots) void loadPlots()
  }

  /** Inserts `![caption](plots/<file>){#fig-…}` after the current block. */
  function insertPlot(plot: PlotEntry): void {
    if (!handle || !entry?.file) return

    const buffer = entry.buffer
    const at = insertionPoint(buffer, handle.cursorOffset())
    const snippet = `![${humanize(plot.name)}](plots/${plot.name}){#fig-${slug(plot.name)}}`
    let text = pad(buffer, at, snippet)
    if (!text.endsWith('\n')) text += '\n'

    handle.replaceRange(at, at, text)
    plotOpen = false
  }

  /** ∑ Math, or ⇧⌘M: wrap the selection (or start fresh) in inline maths. */
  function insertMath(): void {
    if (!handle || !entry?.file) return
    const range = handle.selection()
    openMath({
      from: range.from,
      to: range.to,
      tex: entry.buffer.slice(range.from, range.to),
      display: false,
      multiline: false,
    })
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
        stage,
        text,
        markCursor(buffer, at),
      )
      handle.insert(at, pad(buffer, at, result.insertion))
      open = false
      instruction = ''
      notice = `Inserted ${result.insertion.length} characters from ${result.decision.id} — ⌘S to save`
      // The decision and the snippet are already in the decisions log.
      await docs.load(chapter, 'decisions', { force: true })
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

  function startSplitDrag(event: PointerEvent): void {
    const rect = splitEl?.getBoundingClientRect()
    if (!rect) return
    startColumnDrag(event, (clientX) => {
      ui.setSplitRatio((clientX - rect.left) / rect.width)
    })
  }

  function onSplitKey(event: KeyboardEvent): void {
    if (event.key === 'ArrowLeft') {
      event.preventDefault()
      ui.setSplitRatio(ui.splitRatio - 0.02)
    } else if (event.key === 'ArrowRight') {
      event.preventDefault()
      ui.setSplitRatio(ui.splitRatio + 0.02)
    }
  }

  function onWindowClick(event: MouseEvent): void {
    const target = event.target as Node
    if (target instanceof Element) {
      // The click that opens a popover must not close it again.
      if (
        target.closest('.math-pop') ||
        target.closest('.math-trigger') ||
        target.closest('.plot-pop') ||
        target.closest('.plot-trigger') ||
        target.closest('.cm-lp-math') ||
        target.closest('.cm-lp-math-block') ||
        target.closest('.cm-lp-figure')
      ) {
        return
      }
    }
    if (plotOpen) plotOpen = false
    if (mathTarget) {
      closeMath()
      return
    }
    if (!open || busy) return
    if (popover?.contains(target)) return
    if (target instanceof Element && target.closest('.agent-trigger')) return
    close()
  }
</script>

<svelte:window onkeydown={onKeydown} onclick={onWindowClick} />

<div class="instruct">
  <div class="docbar">
    <span class="file">{stage}.qmd</span>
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
      class="plot-trigger"
      disabled={!entry?.file || busy}
      title="Insert a plot from plots/"
      onclick={openPlots}
    >
      <span class="plot-glyph" aria-hidden="true">▣</span> Plot…
    </button>
    <button
      type="button"
      class="math-trigger"
      disabled={!entry?.file}
      title="Insert an equation (⇧⌘M)"
      onclick={insertMath}
    >
      <span class="sigma" aria-hidden="true">∑</span> Math <kbd>⇧⌘M</kbd>
    </button>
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
    <div class="state">Loading {stage}.qmd…</div>
  {:else if entry.status === 'error'}
    <div class="state error">{entry.error}</div>
  {:else if entry.file}
    {#if showProvenance}
      <div
        class="split"
        bind:this={splitEl}
        style="grid-template-columns: {ui.splitRatio * 100}% 6px minmax(0, 1fr)"
      >
        <div class="pane editor">
          <QmdEditor
            bind:handle
            text={entry.buffer}
            docKey={entry.key}
            revision={entry.revision}
            mode="live"
            onAgentKey={openAgent}
            onMathKey={insertMath}
            onChange={onEdit}
          />
        </div>
        <!-- A splitter is an interactive separator; the ARIA pattern needs both. -->
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div
          class="gutter"
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize the editor and provenance"
          tabindex="0"
          title="Drag to resize · double-click to reset"
          onpointerdown={startSplitDrag}
          ondblclick={() => ui.resetSplit()}
          onkeydown={onSplitKey}
        ></div>
        <div class="pane report">
          <ProvenancePanel {chapter} />
        </div>
      </div>
    {:else}
      <div class="surface">
        <QmdEditor
          bind:handle
          text={entry.buffer}
          docKey={entry.key}
          revision={entry.revision}
          mode="live"
          onAgentKey={openAgent}
          onMathKey={insertMath}
          onChange={onEdit}
        />
      </div>
    {/if}
  {/if}
</div>

{#if plotOpen}
  <div
    class="plot-pop"
    role="dialog"
    aria-label="Insert a plot"
    style="left: {plotAnchor.left}px; top: {plotAnchor.top}px"
  >
    <div class="plot-head">
      <span class="plot-title">Insert a plot</span>
      <span class="plot-path">plots/</span>
    </div>

    {#if plotLoading}
      <p class="plot-note">Scanning plots/…</p>
    {:else if plotError}
      <p class="plot-note error">{plotError}</p>
    {:else if !plots || plots.length === 0}
      <p class="plot-note">No files in <code>plots/</code> yet.</p>
    {:else}
      <ul class="plot-list">
        {#each plots as plot (plot.name)}
          <li>
            <button type="button" onclick={() => insertPlot(plot)}>
              <span class="plot-name">{plot.name}</span>
              <span class="plot-size">{formatBytes(plot.bytes)}</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}

    <p class="plot-foot">
      Inserts <code>{'![caption](plots/…){#fig-…}'}</code> at the cursor.
    </p>
  </div>
{/if}

{#if mathTarget}
  <MathEditor
    target={mathTarget}
    anchor={mathAnchor}
    onapply={applyMath}
    onclose={closeMath}
  />
{/if}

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
      <span class="meta">{stage}.qmd</span>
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

  .plot-trigger {
    font: inherit;
    font-size: 0.72rem;
    color: var(--text);
    background: none;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.14rem 0.55rem;
    cursor: pointer;
  }

  .plot-trigger:hover:not(:disabled) {
    background: var(--hover);
  }

  .plot-trigger:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .plot-glyph {
    color: var(--accent-2);
    font-size: 0.85em;
    margin-right: 0.1rem;
  }

  .plot-pop {
    position: fixed;
    z-index: 52;
    width: 21rem;
    max-height: 24rem;
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    padding: 0.55rem;
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 9px;
    box-shadow: 0 18px 50px rgb(0 0 0 / 32%);
  }

  .plot-head {
    display: flex;
    align-items: baseline;
    gap: 0.4rem;
    font-size: 0.74rem;
  }

  .plot-title {
    font-weight: 600;
  }

  .plot-path {
    margin-left: auto;
    font-family: var(--mono);
    font-size: 0.68rem;
    color: var(--muted);
  }

  .plot-list {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 0.1rem;
  }

  .plot-list button {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.6rem;
    font: inherit;
    font-size: 0.74rem;
    color: var(--text);
    background: none;
    border: 1px solid transparent;
    border-radius: 5px;
    padding: 0.22rem 0.4rem;
    cursor: pointer;
    text-align: left;
  }

  .plot-list button:hover {
    background: var(--hover);
    border-color: var(--border);
  }

  .plot-name {
    font-family: var(--mono);
    font-size: 0.72rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .plot-size {
    font-size: 0.66rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    flex: none;
  }

  .plot-note {
    margin: 0;
    padding: 0.35rem 0.4rem;
    font-size: 0.74rem;
    color: var(--muted);
  }

  .plot-note.error {
    color: var(--danger);
  }

  .plot-foot {
    margin: 0;
    padding-top: 0.15rem;
    border-top: 1px solid var(--border);
    font-size: 0.66rem;
    color: var(--muted);
  }

  .plot-foot code,
  .plot-note code {
    font-family: var(--mono);
    font-size: 0.9em;
  }

  .math-trigger {
    font: inherit;
    font-size: 0.72rem;
    color: var(--text);
    background: none;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.14rem 0.55rem;
    cursor: pointer;
  }

  .math-trigger:hover:not(:disabled) {
    background: var(--hover);
  }

  .math-trigger:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .sigma {
    color: var(--accent-2);
    font-size: 0.9em;
    margin-right: 0.1rem;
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
    background: var(--panel-alt);
    overflow: hidden;
  }

  .pane.report {
    background: var(--panel);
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
