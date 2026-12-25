<script lang="ts">
  import { untrack } from 'svelte'
  import {
    loadPresentSource,
    savePresentSource,
    type ChapterEntry,
    type PresentDeck,
    type PresentSource,
    type PresentSourceFile,
  } from '../api'
  import { describeError } from '../errors'
  import { shortcutText } from '../keybindings.svelte'
  import type { EditorHandle } from '../editor/handle'
  import { ui } from '../ui.svelte'
  import OutlinePane from './OutlinePane.svelte'
  import QmdEditor from './QmdEditor.svelte'

  let {
    chapter,
    deck,
    target = null,
    onupdated,
    onnotice,
  }: {
    chapter: ChapterEntry
    deck: PresentDeck | null
    /** `{ id, nonce }`: open this source file when a slide row asks for it. */
    target?: { id: string; nonce: number } | null
    onupdated: (deck: PresentDeck) => void
    onnotice: (message: string) => void
  } = $props()

  let source = $state<PresentSource | null>(null)
  let selectedId = $state('master')
  let buffer = $state('')
  let dirty = $state(false)
  let loading = $state(true)
  let saving = $state(false)
  let error = $state<string | null>(null)
  let notice = $state<string | null>(null)
  let revision = $state(0)
  let activeOffset = $state(0)
  let handle = $state<EditorHandle | null>(null)
  let docKey = $state('')
  let loadSeq = 0
  let drafts = new Map<string, { buffer: string; dirty: boolean }>()
  let lastLoadedKey = ''

  let files = $derived(source?.files ?? [])
  let selected = $derived(
    files.find((file) => file.id === selectedId) ?? files[0] ?? null,
  )
  let isMaster = $derived(selected?.kind === 'master')
  let canSave = $derived(Boolean(selected) && dirty && !saving && !loading)

  $effect(() => {
    const path = chapter.path
    const stamp = deck?.builtAtMs ?? 0
    const key = `${path}:${stamp}`
    untrack(() => {
      if (key === lastLoadedKey) return
      lastLoadedKey = key
      void loadSource(path)
    })
  })

  $effect(() => {
    const wanted = target
    if (!wanted) return
    untrack(() => {
      const match = files.find(
        (file) =>
          file.id === wanted.id ||
          (file.kind === 'slide' && file.slide && wanted.id === `slide:${file.slide}`),
      )
      if (match) selectFile(match.id)
    })
  })

  async function loadSource(path: string): Promise<void> {
    const seq = ++loadSeq
    loading = true
    error = null
    try {
      const next = await loadPresentSource(path)
      if (seq !== loadSeq || chapter.path !== path) return
      source = next
      drafts = new Map()
      dirty = false
      notice = null
      if (!next || next.files.length === 0) {
        buffer = ''
        selectedId = 'master'
        return
      }
      const keep = next.files.find((file) => file.id === selectedId)
      selectFile(keep?.id ?? 'master', false)
    } catch (cause) {
      if (seq === loadSeq && chapter.path === path) {
        error = describeError(cause)
        source = null
      }
    } finally {
      if (seq === loadSeq) loading = false
    }
  }

  function selectFile(id: string, remember = true): void {
    if (!source) return
    const next = source.files.find((file) => file.id === id)
    if (!next) return
    if (remember && selectedId !== id) {
      drafts.set(selectedId, { buffer, dirty })
    }
    selectedId = next.id
    const draft = drafts.get(next.id)
    buffer = draft?.buffer ?? next.qmd
    dirty = draft?.dirty ?? false
    activeOffset = 0
    revision += 1
    docKey = `${chapter.id}:present-source:${next.id}:${revision}`
    error = null
    notice = null
  }

  function onEdit(text: string): void {
    buffer = text
    dirty = text !== (selected?.qmd ?? '')
    drafts.set(selectedId, { buffer: text, dirty })
    notice = null
  }

  function setActiveOffset(offset: number): void {
    activeOffset = offset
  }

  async function save(): Promise<void> {
    if (!selected || !canSave) return
    const targetId = selected.id
    const targetPath = chapter.path
    saving = true
    error = null
    notice = null
    try {
      const nextDeck = await savePresentSource(targetPath, targetId, buffer)
      if (chapter.path !== targetPath) return
      dirty = false
      drafts.delete(targetId)
      const savedText = buffer
      notice = targetId === 'master' ? 'Saved present-master.qmd' : `Saved ${selected.title}`
      onnotice(`Present source saved: ${selected.title}`)
      lastLoadedKey = `${targetPath}:${nextDeck.builtAtMs}`
      onupdated(nextDeck)
      // Refresh the derived source views (slide templates, sections).
      const next = await loadPresentSource(targetPath)
      if (chapter.path !== targetPath) return
      source = next
      dirty = false
      if (next?.files.some((file) => file.id === targetId)) {
        selectedId = targetId
        const file = next.files.find((item) => item.id === targetId)
        buffer = file?.qmd ?? savedText
        docKey = `${chapter.id}:present-source:${targetId}:${++revision}`
      }
    } catch (cause) {
      if (chapter.path === targetPath) error = describeError(cause)
    } finally {
      saving = false
    }
  }

  function jumpToHeading(offset: number): void {
    handle?.select(offset)
  }

  function fileBadge(file: PresentSourceFile): string {
    if (file.kind === 'master') return 'qmd'
    if (file.kind === 'title') return 'title'
    return file.kind === 'slide' ? 'slide' : 'section'
  }
</script>

<div class="source">
  <aside class="files" aria-label="Generated presentation qmd files">
    <header class="files-head">
      <span>Source files</span>
      <span class="count">{files.length}</span>
    </header>
    {#if loading}
      <p class="state">Loading…</p>
    {:else if !source}
      <p class="state">No generated qmd yet. Press Build deck in Builder.</p>
    {:else}
      <div class="file-list">
        {#each files as file (file.id)}
          <button
            type="button"
            class="file-row"
            class:active={selectedId === file.id}
            title={file.title}
            onclick={() => selectFile(file.id)}
          >
            <span class="kind">{fileBadge(file)}</span>
            <span class="label">{file.title}</span>
          </button>
        {/each}
      </div>
    {/if}
  </aside>

  <div class="work">
    <div class="docbar">
      <span class="file">
        {selectedId === 'master'
          ? 'present-master.qmd'
          : selectedId === 'title'
            ? 'title slide'
            : selected?.title ?? 'source'}
      </span>
      {#if isMaster}<span class="mode">main presentation qmd</span>{/if}
      {#if dirty}<span class="dirty" title="Unsaved changes">● unsaved</span>{/if}
      {#if notice}<span class="ok">{notice}</span>{/if}
      {#if saving}<span class="muted">saving…</span>{/if}
      <span class="spacer"></span>
      <button
        type="button"
        class="ghost outline-toggle"
        class:active={ui.outlineOpen}
        disabled={!selected}
        title={ui.outlineOpen ? 'Hide the document outline' : 'Show the document outline'}
        onclick={() => ui.setOutlineOpen(!ui.outlineOpen)}
      >☰ Outline</button>
      <button
        type="button"
        class="save"
        disabled={!canSave}
        onclick={() => void save()}
      >Save <kbd>{shortcutText('save')}</kbd></button>
    </div>

    {#if error}
      <div class="banner error" role="alert">{error}</div>
    {/if}

    {#if loading}
      <div class="state">Loading generated qmd…</div>
    {:else if selected}
      <div class="edit" class:with-outline={ui.outlineOpen}>
        {#if ui.outlineOpen}
          <div class="outline-pane">
            <OutlinePane
              text={buffer}
              {activeOffset}
              onpick={jumpToHeading}
              onclose={() => ui.setOutlineOpen(false)}
            />
          </div>
        {/if}
        <div class="editor-pane">
          <QmdEditor
            bind:handle
            text={buffer}
            {docKey}
            {revision}
            mode="live"
            onChange={onEdit}
            onSelection={setActiveOffset}
          />
        </div>
      </div>
    {:else}
      <div class="state">
        No generated qmd yet. Save <code>present.qmd</code> or press Build deck.
      </div>
    {/if}
  </div>
</div>

<style>
  .source {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    background: var(--bg);
  }

  .files {
    width: 170px;
    flex: none;
    min-height: 0;
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--border);
    background: var(--panel);
  }

  .files-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.4rem;
    padding: 0.32rem 0.6rem;
    border-bottom: 1px solid var(--border);
    font-size: 0.68rem;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
    flex: none;
  }

  .count {
    font-variant-numeric: tabular-nums;
    font-weight: 500;
    letter-spacing: 0;
  }

  .file-list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0.25rem;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .file-row {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    width: 100%;
    min-width: 0;
    padding: 0.3rem 0.4rem;
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    color: var(--text);
    font: inherit;
    font-size: 0.72rem;
    text-align: left;
    cursor: pointer;
  }

  .file-row:hover {
    background: var(--hover);
  }

  .file-row.active {
    background: var(--accent-soft, rgba(80, 140, 255, 0.14));
    border-color: var(--accent, #4b7bec);
  }

  .kind {
    flex: none;
    font-size: 0.58rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
    min-width: 2.8rem;
  }

  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .work {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .docbar {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    padding: 0.3rem 0.6rem;
    border-bottom: 1px solid var(--border);
    font-size: 0.72rem;
    flex: none;
  }

  .docbar .file {
    font-weight: 600;
    font-family: var(--mono, ui-monospace, monospace);
  }

  .docbar .mode,
  .docbar .muted {
    color: var(--muted);
  }

  .docbar .dirty {
    color: var(--warn, #c1841a);
  }

  .docbar .ok {
    color: var(--ok, #2d8a4e);
  }

  .spacer {
    flex: 1;
  }

  .ghost {
    border: 1px solid var(--border);
    border-radius: 5px;
    background: none;
    color: var(--text);
    font: inherit;
    font-size: 0.7rem;
    padding: 0.18rem 0.45rem;
    cursor: pointer;
  }

  .ghost.active {
    border-color: var(--accent, #4b7bec);
  }

  .save {
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--accent, #4b7bec);
    color: #fff;
    font: inherit;
    font-size: 0.72rem;
    padding: 0.2rem 0.55rem;
    cursor: pointer;
  }

  .save:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .banner.error {
    padding: 0.35rem 0.6rem;
    font-size: 0.74rem;
    color: #b3261e;
    background: rgba(179, 38, 30, 0.08);
    border-bottom: 1px solid var(--border);
  }

  .state {
    padding: 0.8rem;
    font-size: 0.76rem;
    color: var(--muted);
  }

  .edit {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
  }

  .edit.with-outline {
    grid-template-columns: minmax(140px, 32%) minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
  }

  .outline-pane {
    min-height: 0;
    overflow: hidden;
    display: flex;
    border-right: 1px solid var(--border);
  }

  .editor-pane {
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    display: flex;
  }
</style>
