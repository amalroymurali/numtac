<script lang="ts">
  import { untrack } from 'svelte'
  import type { ChapterEntry } from '../api'
  import { activeEditor } from '../activeEditor.svelte'
  import { agentPin } from '../agentPin.svelte'
  import { IS_MAC, shortcutText } from '../keybindings.svelte'
  import { startColumnDrag } from '../drag'
  import { docs } from '../docs.svelte'
  import { formatTables } from '../editor/tableFormat'
  import type { EditorHandle } from '../editor/handle'
  import { agentPinKey, isPinnedStage, type Stage } from '../stages'
  import { ui } from '../ui.svelte'
  import OutlinePane from './OutlinePane.svelte'
  import PreviewPane from './PreviewPane.svelte'
  import QmdEditor from './QmdEditor.svelte'

  let { chapter, stage }: { chapter: ChapterEntry; stage: Stage } = $props()

  let entry = $derived(docs.peek(chapter.id, stage))
  let splitEl = $state<HTMLDivElement>()
  let handle = $state<EditorHandle | null>(null)
  let activeOffset = $state(0)
  let notice = $state<string | null>(null)
  let pinKey = $derived(isPinnedStage(stage) ? agentPinKey(chapter.path, stage) : null)

  function pinAtCursor(): void {
    if (!pinKey || !handle) return
    agentPin.set(pinKey, handle.cursorOffset(), handle.text().length)
  }

  $effect(() => {
    const current = handle
    if (current) activeEditor.set(current, stage, chapter.id)
    return () => activeEditor.clear(current)
  })

  $effect(() => {
    const target = chapter
    const currentStage = stage
    // Loading reads and writes the docs cache; keep that out of the effect's
    // dependency set so it cannot re-trigger itself.
    untrack(() => {
      void docs.load(target, currentStage)
    })
  })

  /** UTF-8 size of the buffer, matching what the backend reports. */
  function byteLength(text: string): number {
    return new TextEncoder().encode(text).length
  }

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} kB`
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  }

  async function save() {
    formatAllTables()
    await docs.save(chapter.id, stage)
    notice = null
  }

  function reload() {
    void docs.reload(chapter.id, stage)
  }

  function onEdit(text: string) {
    docs.setText(chapter.id, stage, text)
    notice = null
  }

  /** Pads every Markdown pipe table in the document so its columns line up. */
  function formatAllTables(): void {
    if (!handle || !entry?.file) return
    const doc = handle.text()
    const next = formatTables(doc)
    if (next === doc) {
      notice = 'Tables are already aligned.'
      return
    }
    const cursor = Math.min(handle.cursorOffset(), next.length)
    handle.replaceRange(0, doc.length, next)
    handle.selectRange(cursor, cursor)
    notice = `Tables aligned — ${shortcutText('save')} to save.`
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

  function setActiveOffset(offset: number): void {
    activeOffset = offset
  }

  function jumpToHeading(offset: number): void {
    handle?.select(offset)
  }

  function toggleOutline(): void {
    ui.setOutlineOpen(!ui.outlineOpen)
  }

  function startOutlineDrag(event: PointerEvent): void {
    const startX = event.clientX
    const startWidth = ui.outlineWidth
    startColumnDrag(event, (clientX) => {
      ui.setOutlineWidth(startWidth + clientX - startX)
    })
  }

  function onOutlineKey(event: KeyboardEvent): void {
    if (event.key === 'ArrowLeft') {
      event.preventDefault()
      ui.setOutlineWidth(ui.outlineWidth - 10)
    } else if (event.key === 'ArrowRight') {
      event.preventDefault()
      ui.setOutlineWidth(ui.outlineWidth + 10)
    }
  }
</script>

<div class="workspace">
  <div class="docbar">
    <span class="file">{stage}.qmd</span>
    {#if entry?.dirty}
      <span class="dirty" title="Unsaved changes">● unsaved</span>
    {:else if notice}
      <span class="ok">{notice}</span>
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
    {#if pinKey}
      <button
        type="button"
        class="pin-trigger"
        disabled={!entry?.file || !handle}
        title={`Move the OpenCode pin to the cursor line (${IS_MAC ? '⌥' : 'Alt'}-click a line to place it)`}
        aria-label="Move the OpenCode pin to the cursor line"
        onclick={pinAtCursor}
      >✦ Pin</button>
    {/if}
    <button
      type="button"
      class="outline-toggle"
      class:active={ui.outlineOpen}
      disabled={!entry?.file}
      aria-label={ui.outlineOpen ? 'Hide the document outline' : 'Show the document outline'}
      aria-pressed={ui.outlineOpen}
      title={ui.outlineOpen ? 'Hide the document outline' : 'Show the document outline'}
      onclick={toggleOutline}
    >☰</button>
    <button
      type="button"
      class="outline-toggle"
      title={`Align Markdown tables (${shortcutText('align-tables')})`}
      aria-label="Align Markdown tables"
      disabled={!entry?.file || !handle}
      onclick={formatAllTables}
    >▤</button>
    <button
      type="button"
      class="save"
      disabled={!entry?.dirty || entry?.saving}
      onclick={save}
    >
      Save <kbd>{shortcutText('save')}</kbd>
    </button>
  </div>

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
    <div
      class="split"
      bind:this={splitEl}
      style="grid-template-columns: {ui.splitRatio * 100}% 6px minmax(0, 1fr)"
    >
      <div class="pane editor">
        <div
          class="surface"
          class:with-outline={ui.outlineOpen}
          style={ui.outlineOpen
            ? `grid-template-columns: ${ui.outlineWidth}px 6px minmax(0, 1fr)`
            : undefined}
        >
          {#if ui.outlineOpen}
            <div class="outline-pane">
              <OutlinePane
                text={entry.buffer}
                {activeOffset}
                onpick={jumpToHeading}
                onclose={() => ui.setOutlineOpen(false)}
              />
            </div>
            <!-- A splitter is an interactive separator; the ARIA pattern needs both. -->
            <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
            <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
            <div
              class="gutter"
              role="separator"
              aria-orientation="vertical"
              aria-label="Resize the outline"
              tabindex="0"
              title="Drag to resize · double-click to reset"
              onpointerdown={startOutlineDrag}
              ondblclick={() => ui.resetOutlineWidth()}
              onkeydown={onOutlineKey}
            ></div>
          {/if}
          <div class="editor-pane">
            <QmdEditor
              bind:handle
              text={entry.buffer}
              docKey={entry.key}
              revision={entry.revision}
              pinKey={pinKey}
              pinFile={`${stage}.qmd`}
              onChange={onEdit}
              onSelection={setActiveOffset}
              onTableKey={formatAllTables}
            />
          </div>
        </div>
      </div>
      <!-- A splitter is an interactive separator; the ARIA pattern needs both. -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <div
        class="gutter"
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize the editor and preview"
        tabindex="0"
        title="Drag to resize · double-click to reset"
        onpointerdown={startSplitDrag}
        ondblclick={() => ui.resetSplit()}
        onkeydown={onSplitKey}
      ></div>
      <div class="pane preview">
        <PreviewPane {chapter} {stage} text={entry.buffer} />
      </div>
    </div>
  {/if}
</div>

<style>
  .workspace {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .docbar {
    display: flex;
    align-items: center;
    gap: 0.6rem;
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

  .pin-trigger {
    font: inherit;
    font-size: 0.7rem;
    line-height: 1;
    color: var(--accent);
    background: none;
    border: 1px solid color-mix(in srgb, var(--accent) 40%, var(--border-strong));
    border-radius: 5px;
    padding: 0.17rem 0.45rem;
    cursor: pointer;
  }

  .pin-trigger:hover:not(:disabled) {
    background: color-mix(in srgb, var(--accent) 12%, transparent);
  }

  .pin-trigger:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .outline-toggle {
    font: inherit;
    font-size: 0.8rem;
    line-height: 1;
    color: var(--text);
    background: none;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.16rem 0.4rem;
    cursor: pointer;
  }

  .outline-toggle:hover:not(:disabled) {
    background: var(--hover);
  }

  .outline-toggle.active {
    color: var(--accent);
    border-color: color-mix(in srgb, var(--accent) 45%, var(--border-strong));
    background: color-mix(in srgb, var(--accent) 10%, transparent);
  }

  .outline-toggle:disabled {
    opacity: 0.45;
    cursor: default;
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

  .surface {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .surface.with-outline {
    display: grid;
  }

  .editor-pane {
    flex: 1;
    min-height: 0;
    min-width: 0;
    overflow: hidden;
  }

  .outline-pane {
    min-height: 0;
    min-width: 0;
    overflow: hidden;
    background: var(--panel);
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

  .pane.preview {
    display: flex;
    flex-direction: column;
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
</style>
