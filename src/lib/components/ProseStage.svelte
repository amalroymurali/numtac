<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
  import {
    billboardAddCard,
    billboardGenerateCard,
    billboardRead,
    insertCancel,
    insertRun,
    insertStart,
    listPlots,
    proposeEntry,
    revealPlot,
    type CardRow,
    type ChapterEntry,
    type InsertView,
    type PlotEntry,
  } from '../api'
  import { activeEditor } from '../activeEditor.svelte'
  import { agentPin } from '../agentPin.svelte'
  import { decisionTemplate, draftAt, findDrafts, whatLine, whatOffset } from '../decisionDraft'
  import { docs } from '../docs.svelte'
  import { startColumnDrag } from '../drag'
  import { describeError } from '../errors'
  import {
    applyEdit,
    insertCodeBlock,
    insertLink,
    insertRule,
    insertTable as insertTableEdit,
    setHeading,
    toggleLinePrefix,
    wrapSelection,
    type LinePrefix,
  } from '../editor/format'
  import { formatTables } from '../editor/tableFormat'
  import type { EditorHandle } from '../editor/handle'
  import {
    setFigureHandler,
    setMathHandler,
    setPlotChapterPath,
    setPlotRevealer,
    setPlotResolver,
    setTableHandler,
    type MathTarget,
  } from '../editor/livePreview'
  import { agentPinKey, isPinnedStage, type Stage } from '../stages'
  import { scratchDraft } from '../scratchDraft.svelte'
  import { study } from '../study.svelte'
  import { ui } from '../ui.svelte'
  import CardComposer from './CardComposer.svelte'
  import MathEditor from './MathEditor.svelte'
  import OutlinePane from './OutlinePane.svelte'
  import QmdEditor from './QmdEditor.svelte'

  let {
    chapter,
    stage,
    onready,
  }: {
    chapter: ChapterEntry
    stage: Stage
    /** Lets a host panel reach the editor handle (ScratchPad promotion). */
    onready?: (handle: EditorHandle | null) => void
  } = $props()

  const MARKER = '<!-- NUMTAC_INSERT -->'

  let entry = $derived(docs.peek(chapter.id, stage))
  let handle = $state<EditorHandle | null>(null)

  // Publish the mounted editor so the shared OpenCode pane can insert a
  // promoted reply without owning the CodeMirror instance itself.
  $effect(() => {
    const current = handle
    untrack(() => {
      onready?.(current)
      if (current) activeEditor.set(current, stage, chapter.id)
      else activeEditor.clear(current)
    })
    return () =>
      untrack(() => {
        onready?.(null)
        activeEditor.clear(current)
      })
  })

  // The Agent-at-cursor popover stays available on the other prose panels but
  // never in the ScratchPad notes; the shared OpenCode pane is separate.
  let agentAllowed = $derived(stage !== 'scratchpad')

  let open = $state(false)
  let instruction = $state('')
  let busy = $state(false)
  let pushing = $state(false)
  let live = $state<InsertView | null>(null)
  let error = $state<string | null>(null)
  let notice = $state<string | null>(null)
  let anchor = $state({ left: 16, top: 16 })
  let offset = $state(0)
  let popover = $state<HTMLDivElement>()
  let input = $state<HTMLTextAreaElement>()

  let activeOffset = $state(0)
  let pinKey = $derived(isPinnedStage(stage) ? agentPinKey(chapter.path, stage) : null)

  let mathTarget = $state<MathTarget | null>(null)
  let mathAnchor = $state({ left: 16, top: 16 })

  let plotOpen = $state(false)
  let plotMode = $state<'plot' | 'image'>('plot')
  let plots = $state<PlotEntry[] | null>(null)
  let plotError = $state<string | null>(null)
  let plotLoading = $state(false)
  let plotAnchor = $state({ left: 16, top: 16 })

  let tableOpen = $state(false)
  let tableRows = $state(3)
  let tableCols = $state(3)
  let tableAnchor = $state({ left: 16, top: 16 })

  // Card from selection: extract a draft BillBoard card from the selected
  // prose (or the current line) and let the scientist edit it before adding.
  let cardBusy = $state(false)
  let cardOpen = $state(false)
  let cardBusySaving = $state(false)
  let cardError = $state<string | null>(null)
  let cardDraftTitle = $state('')
  let cardDraftRows = $state<CardRow[]>([])
  let cardDraftSource = $state<string | null>(null)
  let cardSections = $state<string[]>([])
  let cardSection = $state('General')

  const IMAGE_FILE = /\.(png|jpe?g|gif|svg|webp|avif)$/i
  const HTML_FILE = /\.html?$/i

  let canFormat = $derived(Boolean(entry?.file) && !busy && !mathTarget && !open)
  let visiblePlots = $derived(
    (plots ?? []).filter((plot) =>
      plotMode === 'image' ? IMAGE_FILE.test(plot.name) : HTML_FILE.test(plot.name),
    ),
  )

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
    setTableHandler((from) => handle?.select(from))
    return () => {
      setMathHandler(null)
      setFigureHandler(null)
      setTableHandler(null)
    }
  })

  // The figure widget's folder button locates the plot on disk.
  $effect(() => {
    const path = chapter.path
    setPlotChapterPath(path)
    setPlotRevealer((relative) => {
      const cleaned = relative.replace(/^\.?\/?plots\//, '')
      notice = null
      error = null
      void revealPlot(path, cleaned)
        .then(() => {
          notice = `Revealed plots/${cleaned} in Finder`
        })
        .catch((cause) => {
          error = describeError(cause)
        })
    })
    return () => {
      setPlotChapterPath(null)
      setPlotRevealer(null)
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

  async function save(): Promise<void> {
    formatAllTables()
    await docs.save(chapter.id, stage)
    notice = null
  }

  function reload(): void {
    void docs.reload(chapter.id, stage)
  }

  /** Put back the unsaved text an external write replaced. */
  function restoreRecovery(): void {
    docs.restoreRecovery(chapter.id, stage)
  }

  /** Drop the set-aside text; the file version stays in the editor. */
  function dismissRecovery(): void {
    docs.dismissRecovery(chapter.id, stage)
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
    if (!agentAllowed || !handle || !entry?.file) return

    plotOpen = false
    if (tableOpen) tableOpen = false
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
    if (tableOpen) tableOpen = false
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

  function openPlots(event: MouseEvent, mode: 'plot' | 'image' = 'plot'): void {
    if (!entry?.file || busy) return
    if (open) open = false
    if (mathTarget) closeMath()
    if (tableOpen) tableOpen = false

    plotMode = mode
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect()
    plotAnchor = {
      left: Math.min(Math.max(rect.left - 110, 12), window.innerWidth - 340),
      top: rect.bottom + 6,
    }
    plotOpen = true
    if (!plots) void loadPlots()
  }

  function openTable(event: MouseEvent): void {
    if (!entry?.file || busy) return
    if (open) open = false
    if (mathTarget) closeMath()
    if (plotOpen) plotOpen = false

    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect()
    tableAnchor = {
      left: Math.min(Math.max(rect.left - 90, 12), window.innerWidth - 280),
      top: rect.bottom + 6,
    }
    tableOpen = true
  }

  /** Applies one of the toolbar's inline or block Markdown edits. */
  function format(action: 'bold' | 'italic' | 'strike' | 'code' | LinePrefix | 'link' | 'rule' | 'codeblock'): void {
    if (!handle) return

    const doc = handle.text()
    const { from, to } = handle.selection()
    switch (action) {
      case 'bold':
        applyEdit(handle, wrapSelection(doc, from, to, '**', '**', 'bold text'))
        break
      case 'italic':
        applyEdit(handle, wrapSelection(doc, from, to, '*', '*', 'italic text'))
        break
      case 'strike':
        applyEdit(handle, wrapSelection(doc, from, to, '~~', '~~', 'struck text'))
        break
      case 'code':
        applyEdit(handle, wrapSelection(doc, from, to, '`', '`', 'code'))
        break
      case 'bullet':
      case 'numbered':
      case 'task':
      case 'quote':
        applyEdit(handle, toggleLinePrefix(doc, from, to, action))
        break
      case 'link':
        applyEdit(handle, insertLink(doc, from, to))
        break
      case 'rule':
        applyEdit(handle, insertRule(doc, from, to))
        break
      case 'codeblock':
        applyEdit(handle, insertCodeBlock(doc, from, to))
        break
    }
  }

  /** The style dropdown: paragraph or one of the six heading levels. */
  function applyStyle(event: Event): void {
    const select = event.currentTarget as HTMLSelectElement
    const level = Number(select.value)
    select.value = ''
    if (!handle || !entry?.file) return

    const { from, to } = handle.selection()
    applyEdit(handle, setHeading(handle.text(), from, to, level))
  }

  function insertTableAtCursor(): void {
    if (!handle || !entry?.file) return

    const { from, to } = handle.selection()
    applyEdit(handle, insertTableEdit(handle.text(), from, to, tableRows, tableCols))
    tableOpen = false
  }

  /** Pads every Markdown pipe table in the document so its columns line up. */
  function formatAllTables(): void {
    if (!handle || !entry?.file || !canFormat) return

    const doc = handle.text()
    const next = formatTables(doc)
    if (next === doc) {
      notice = 'Tables are already aligned.'
      return
    }
    const cursor = Math.min(handle.cursorOffset(), next.length)
    handle.replaceRange(0, doc.length, next)
    handle.selectRange(cursor, cursor)
    notice = 'Tables aligned — ⌘S to save.'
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

  /** Asks the read-only card agent for a BillBoard draft from the selection. */
  async function makeCardFromSelection(): Promise<void> {
    if (!handle || !entry?.file || busy || cardBusy) return
    const doc = handle.text()
    let { from, to } = handle.selection()
    if (from === to) {
      const lineStart = doc.lastIndexOf('\n', Math.max(from - 1, 0)) + 1
      const lineEndRaw = doc.indexOf('\n', from)
      const lineEnd = lineEndRaw === -1 ? doc.length : lineEndRaw
      from = lineStart
      to = lineEnd
    }
    const selection = doc.slice(from, to).trim()
    if (!selection) {
      error = 'Select a passage or place the cursor on a line with a variable and value first.'
      return
    }
    const before = doc.slice(Math.max(0, from - 900), from)
    const after = doc.slice(to, Math.min(doc.length, to + 900))
    const target = chapter
    cardBusy = true
    error = null
    notice = null
    try {
      const [draft, view] = await Promise.all([
        billboardGenerateCard(target.path, stage, selection, before, after),
        billboardRead(target.path).catch(() => null),
      ])
      if (chapter.path !== target.path) return
      cardDraftTitle = draft.title
      cardDraftRows =
        draft.rows.length > 0
          ? draft.rows.map((row) => ({ ...row }))
          : [{ variable: '', value: '' }]
      cardDraftSource = draft.source ?? `${stage}.qmd`
      const sections = (view?.sections ?? [])
        .filter((section) => !section.synthetic)
        .map((section) => section.title)
      cardSections = sections
      cardSection = sections[0] ?? 'General'
      cardError = null
      cardOpen = true
    } catch (cause) {
      if (chapter.path === target.path) error = describeError(cause)
    } finally {
      cardBusy = false
    }
  }

  async function addDraftCard(payload: {
    section: string
    title: string
    rows: CardRow[]
    source: string | null
  }): Promise<void> {
    if (cardBusySaving) return
    const target = chapter
    cardBusySaving = true
    cardError = null
    try {
      await billboardAddCard(
        target.path,
        payload.section,
        payload.title,
        payload.rows,
        payload.source,
      )
      if (chapter.path !== target.path) return
      cardOpen = false
      notice = `Added "${payload.title.trim()}" to BillBoard — unsigned, not in force.`
    } catch (cause) {
      if (chapter.path === target.path) cardError = describeError(cause)
    } finally {
      cardBusySaving = false
    }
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

  /** Decision drafts living in the ScratchPad. */
  let drafts = $derived(
    stage === 'scratchpad' && entry ? findDrafts(entry.buffer) : [],
  )

  // A New decision request lands here: append the template (or a prefilled
  // conflict-resolution draft) and start writing.
  $effect(() => {
    if (stage !== 'scratchpad') return
    if (entry?.status !== 'ready' || !handle) return
    const pending = scratchDraft.peek()
    if (!pending) return
    scratchDraft.take()
    appendDraftTemplate(pending.text ?? decisionTemplate(), pending.notice)
  })

  function appendDraftTemplate(
    block: string,
    noticeText?: string,
  ): void {
    if (!handle) return
    const buffer = handle.text()
    const at = buffer.length
    handle.insert(at, block)
    handle.select(at + whatOffset(block))
    handle.focus()
    notice =
      noticeText ??
      'Write the What line and the Why reasoning, then Push as proposal.'
  }

  /** Creates an unsigned proposal from the draft at the cursor, then switches
   *  to the Decisions panel. Signing stays a separate, explicit click. */
  async function pushDraft(): Promise<void> {
    if (!entry?.file || pushing) return
    // The editor handle can be missing while a panel remounts; the draft at
    // the cursor is a convenience, never a requirement.
    const cursor = handle?.cursorOffset() ?? entry.buffer.length
    const draft =
      draftAt(entry.buffer, cursor) ?? drafts[drafts.length - 1] ?? null
    if (!draft) {
      error = 'No decision draft in the ScratchPad.'
      return
    }
    const what = whatLine(draft.what)
    if (!what) {
      error = 'Write a What line in the draft first.'
      return
    }
    pushing = true
    error = null
    try {
      await proposeEntry(
        chapter.path,
        'decision',
        what,
        draft.why,
        what,
        '{}',
        draft.details,
        draft.values,
      )
      study.setStage('decisions')
    } catch (cause) {
      error = describeError(cause)
    } finally {
      pushing = false
    }
  }

  /** Polls the live run until it finishes; the buffer is untouched meanwhile. */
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
      let view = await insertStart(chapter.path, stage, text, markCursor(buffer, at))
      live = view
      while (view.status === 'running') {
        await new Promise((resolve) => setTimeout(resolve, 120))
        view = await insertRun(chapter.path)
        live = view
      }

      if (view.status === 'done' && view.cleaned) {
        handle.insert(at, pad(buffer, at, view.cleaned))
        open = false
        instruction = ''
        notice = `Inserted ${view.cleaned.length} characters from ${view.decisionId ?? 'the agent'} — ⌘S to save`
        // The decision and the snippet are already in the decisions log.
        await docs.load(chapter, 'decisions', { force: true })
      } else if (view.status === 'cancelled') {
        error = 'Stopped. The buffer is unchanged.'
      } else {
        error = view.error ?? 'The insertion failed.'
      }
    } catch (cause) {
      error = describeError(cause)
    } finally {
      busy = false
      live = null
      handle?.setReadOnly(false)
    }
  }

  async function stop(): Promise<void> {
    if (!busy) return
    try {
      await insertCancel(chapter.path)
    } catch (cause) {
      error = describeError(cause)
    }
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key !== 'Escape') return
    if (tableOpen) {
      event.preventDefault()
      tableOpen = false
      return
    }
    if (plotOpen) {
      event.preventDefault()
      plotOpen = false
      return
    }
    if (!open) return
    event.preventDefault()
    close()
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

  function pinAtCursor(): void {
    if (!pinKey || !handle) return
    agentPin.set(pinKey, handle.cursorOffset(), handle.text().length)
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

  function onWindowClick(event: MouseEvent): void {
    const target = event.target as Node
    if (target instanceof Element) {
      // The click that opens a popover must not close it again.
      if (
        target.closest('.math-pop') ||
        target.closest('.math-trigger') ||
        target.closest('.plot-pop') ||
        target.closest('.plot-trigger') ||
        target.closest('.table-pop') ||
        target.closest('.table-trigger') ||
        target.closest('.cm-lp-table') ||
        target.closest('.cm-lp-math') ||
        target.closest('.cm-lp-math-block') ||
        target.closest('.cm-lp-figure')
      ) {
        return
      }
    }
    if (plotOpen) plotOpen = false
    if (tableOpen) tableOpen = false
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

{#snippet editorSurface()}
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
          text={entry?.buffer ?? ''}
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
        text={entry?.buffer ?? ''}
        docKey={entry?.key ?? ''}
        revision={entry?.revision ?? 0}
        mode="live"
        pinKey={pinKey}
        pinFile={`${stage}.qmd`}
        onAgentKey={openAgent}
        onMathKey={insertMath}
        onTableKey={formatAllTables}
        onChange={onEdit}
        onSelection={setActiveOffset}
      />
    </div>
  </div>
{/snippet}

<div class="instruct">
  {#if entry?.recovery}
    <div class="banner warn external" role="status">
      <span>
        The agent wrote to {stage}.qmd — the editor now shows that version. Your
        unsaved text was set aside.
      </span>
      <span class="spacer"></span>
      <button type="button" onclick={restoreRecovery}>Restore my text</button>
      <button type="button" onclick={dismissRecovery}>Dismiss</button>
    </div>
  {/if}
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
    {#if stage === 'scratchpad' && drafts.length > 0}
      <button
        type="button"
        class="push"
        disabled={pushing}
        title="Create an unsigned proposal from the decision draft at the cursor"
        onclick={() => void pushDraft()}
      >⇪ Push as proposal</button>
    {/if}
    {#if stage === 'instruct' || stage === 'scratchpad'}
      <button
        type="button"
        class="card-trigger"
        disabled={!entry?.file || busy || cardBusy}
        title="Extract a variable/value card from the selection (or current line) for the BillBoard"
        onclick={() => void makeCardFromSelection()}
      >{cardBusy ? 'Reading selection…' : '▤ Card from selection'}</button>
    {/if}
    {#if agentAllowed}
      <button
        type="button"
        class="agent-trigger"
        disabled={!entry?.file}
        title="Ask the agent to draft text at the cursor (⌘⏎)"
        onclick={openAgent}
      >
        <span class="spark" aria-hidden="true">✦</span> Agent at cursor <kbd>⌘⏎</kbd>
      </button>
    {/if}
    {#if pinKey}
      <button
        type="button"
        class="pin-trigger"
        disabled={!entry?.file || !handle}
        title="Move the OpenCode pin to the cursor line (⌥-click a line to place it)"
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
      class="save"
      disabled={!entry?.dirty || entry?.saving}
      onclick={save}
    >
      Save <kbd>⌘S</kbd>
    </button>
  </div>

  <div class="formatbar" role="toolbar" aria-label="Markdown formatting">
    <div class="format-group">
      <button
        type="button"
        class="fmt"
        title="Undo (⌘Z)"
        aria-label="Undo"
        disabled={!canFormat}
        onclick={() => handle?.undo()}
      >↶</button>
      <button
        type="button"
        class="fmt"
        title="Redo (⇧⌘Z)"
        aria-label="Redo"
        disabled={!canFormat}
        onclick={() => handle?.redo()}
      >↷</button>
    </div>

    <div class="format-group">
      <select
        class="style-select"
        title="Paragraph style"
        aria-label="Paragraph style"
        disabled={!canFormat}
        onchange={applyStyle}
      >
        <option value="">Style</option>
        <option value="0">Paragraph</option>
        <option value="1">Heading 1</option>
        <option value="2">Heading 2</option>
        <option value="3">Heading 3</option>
        <option value="4">Heading 4</option>
        <option value="5">Heading 5</option>
        <option value="6">Heading 6</option>
      </select>
    </div>

    <div class="format-group">
      <button type="button" class="fmt" title="Bold (⌘B)" aria-label="Bold"
        disabled={!canFormat} onclick={() => format('bold')}><b>B</b></button>
      <button type="button" class="fmt" title="Italic (⌘I)" aria-label="Italic"
        disabled={!canFormat} onclick={() => format('italic')}><i>I</i></button>
      <button type="button" class="fmt" title="Strikethrough" aria-label="Strikethrough"
        disabled={!canFormat} onclick={() => format('strike')}><s>S</s></button>
      <button type="button" class="fmt" title="Inline code" aria-label="Inline code"
        disabled={!canFormat} onclick={() => format('code')}><span class="fmt-mono">&lt;/&gt;</span></button>
    </div>

    <div class="format-group">
      <button type="button" class="fmt" title="Bullet list" aria-label="Bullet list"
        disabled={!canFormat} onclick={() => format('bullet')}><span class="fmt-bullet">•</span></button>
      <button type="button" class="fmt" title="Numbered list" aria-label="Numbered list"
        disabled={!canFormat} onclick={() => format('numbered')}>1.</button>
      <button type="button" class="fmt" title="Task list" aria-label="Task list"
        disabled={!canFormat} onclick={() => format('task')}>☐</button>
      <button type="button" class="fmt" title="Blockquote" aria-label="Blockquote"
        disabled={!canFormat} onclick={() => format('quote')}>❝</button>
    </div>

    <div class="format-group">
      <button type="button" class="fmt" title="Link (⌘K)" aria-label="Link"
        disabled={!canFormat} onclick={() => format('link')}>🔗</button>
      <button type="button" class="fmt" title="Horizontal rule" aria-label="Horizontal rule"
        disabled={!canFormat} onclick={() => format('rule')}>―</button>
      <button type="button" class="fmt" title="Code block" aria-label="Code block"
        disabled={!canFormat} onclick={() => format('codeblock')}><span class="fmt-mono">{'{ }'}</span></button>
      <button type="button" class="fmt table-trigger" title="Insert a table" aria-label="Insert a table"
        disabled={!canFormat} onclick={openTable}>▦</button>
      <button type="button" class="fmt" title="Align Markdown tables"
        aria-label="Align Markdown tables" disabled={!canFormat}
        onclick={formatAllTables}>▤</button>
    </div>

    <div class="format-group insert">
      <button
        type="button"
        class="plot-trigger"
        disabled={!entry?.file || busy}
        title="Insert an image from plots/"
        onclick={(event) => openPlots(event, 'image')}
      >
        <span class="plot-glyph" aria-hidden="true">▧</span> Image…
      </button>
      <button
        type="button"
        class="plot-trigger"
        disabled={!entry?.file || busy}
        title="Insert an HTML plot from plots/"
        onclick={(event) => openPlots(event, 'plot')}
      >
        <span class="plot-glyph" aria-hidden="true">▣</span> Plot…
      </button>
      <button
        type="button"
        class="math-trigger"
        disabled={!entry?.file || busy}
        title="Insert an equation (⇧⌘M)"
        onclick={insertMath}
      >
        <span class="sigma" aria-hidden="true">∑</span> Math <kbd>⇧⌘M</kbd>
      </button>
    </div>
  </div>

  {#if notice}
    <div class="banner ok" role="status">{notice}</div>
  {/if}

  {#if error}
    <div class="banner warn" role="alert">{error}</div>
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
    {@render editorSurface()}
  {/if}
</div>

{#if plotOpen}
  <div
    class="plot-pop"
    role="dialog"
    aria-label={plotMode === 'image' ? 'Insert an image' : 'Insert a plot'}
    style="left: {plotAnchor.left}px; top: {plotAnchor.top}px"
  >
    <div class="plot-head">
      <span class="plot-title">{plotMode === 'image' ? 'Insert an image' : 'Insert a plot'}</span>
      <span class="plot-path">plots/</span>
    </div>

    {#if plotLoading}
      <p class="plot-note">Scanning plots/…</p>
    {:else if plotError}
      <p class="plot-note error">{plotError}</p>
    {:else if visiblePlots.length === 0}
      <p class="plot-note">
        No {plotMode === 'image' ? 'image' : 'HTML plot'} files in <code>plots/</code> yet.
      </p>
    {:else}
      <ul class="plot-list">
        {#each visiblePlots as plot (plot.name)}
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

{#if tableOpen}
  <div
    class="table-pop"
    role="dialog"
    aria-label="Insert a table"
    style="left: {tableAnchor.left}px; top: {tableAnchor.top}px"
  >
    <div class="table-head">Insert a table</div>
    <label class="table-row">
      <span>Rows</span>
      <input type="number" min="2" max="20" bind:value={tableRows} />
    </label>
    <label class="table-row">
      <span>Columns</span>
      <input type="number" min="1" max="12" bind:value={tableCols} />
    </label>
    <div class="table-actions">
      <span class="table-hint">{tableRows} × {tableCols}</span>
      <span class="spacer"></span>
      <button type="button" class="ghost" onclick={() => (tableOpen = false)}>Cancel</button>
      <button type="button" class="primary" onclick={insertTableAtCursor}>Insert</button>
    </div>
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

<CardComposer
  open={cardOpen}
  heading="Card from selection"
  initialTitle={cardDraftTitle}
  initialRows={cardDraftRows}
  initialSource={cardDraftSource}
  initialSection={cardSection}
  sections={cardSections}
  showSection={true}
  titleEditable={true}
  busy={cardBusySaving}
  error={cardError}
  submitLabel="Add to BillBoard"
  onclose={() => {
    if (cardBusySaving) return
    cardOpen = false
    cardError = null
  }}
  onconfirm={(payload) => void addDraftCard(payload)}
/>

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

    {#if live && busy}
      <div class="live" aria-live="polite">
        <div class="pane">
          <div class="pane-head">
            <span>{live.phase === 'Thinking' ? 'Thinking' : 'Thinking · done'}</span>
            <span class="pane-meta">{Math.round(live.elapsedMs / 1000)} s</span>
          </div>
          <pre class="thinking">{live.reasoning || '…'}</pre>
        </div>
        <div class="pane">
          <div class="pane-head">
            <span>Writing</span>
            <span class="pane-meta">{live.chars} chars</span>
          </div>
          <pre class="writing">{live.text}<span class="caret" aria-hidden="true">▍</span></pre>
        </div>
      </div>
    {/if}

    {#if error}
      <p class="pop-error" role="alert">{error}</p>
    {/if}

    <div class="pop-actions">
      <span class="pop-hint">
        {busy
          ? 'Nothing reaches the document until the run finishes.'
          : 'The snippet lands here; nothing is saved until you press ⌘S.'}
      </span>
      <button type="button" class="ghost" disabled={busy} onclick={close}>Cancel</button>
      {#if busy}
        <button type="button" class="stop" onclick={() => void stop()}>Stop</button>
      {:else}
        <button type="button" class="primary" disabled={!instruction.trim()} onclick={send}>
          Insert
        </button>
      {/if}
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

  .formatbar {
    display: flex;
    align-items: center;
    gap: 0.15rem;
    padding: 0.18rem 0.55rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel-alt);
    overflow-x: auto;
    flex: none;
    scrollbar-width: thin;
  }

  .format-group {
    display: flex;
    align-items: center;
    gap: 1px;
    padding-right: 0.35rem;
    margin-right: 0.2rem;
    border-right: 1px solid var(--border);
    flex: none;
  }

  .format-group:last-child {
    border-right: none;
  }

  .format-group.insert {
    margin-left: auto;
  }

  .fmt {
    appearance: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 1.55rem;
    height: 1.5rem;
    padding: 0 0.28rem;
    border: 1px solid transparent;
    border-radius: 4px;
    background: none;
    color: var(--text);
    font: inherit;
    font-size: 0.78rem;
    line-height: 1;
    cursor: pointer;
  }

  .fmt:hover:not(:disabled) {
    background: var(--hover);
    border-color: var(--border);
  }

  .fmt:active:not(:disabled) {
    background: var(--selected);
  }

  .fmt:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .fmt b,
  .fmt i,
  .fmt s {
    font-size: 0.82rem;
  }

  .fmt-mono {
    font-family: var(--mono);
    font-size: 0.66rem;
  }

  .fmt-bullet {
    font-size: 1rem;
    line-height: 0.8;
  }

  .style-select {
    font: inherit;
    font-size: 0.7rem;
    height: 1.5rem;
    max-width: 7.2rem;
    color: var(--text);
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 4px;
    padding: 0 0.2rem;
    cursor: pointer;
  }

  .style-select:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .format-group .plot-trigger,
  .format-group .math-trigger {
    padding: 0.12rem 0.45rem;
    font-size: 0.7rem;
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

  .table-pop {
    position: fixed;
    z-index: 53;
    width: 16rem;
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
    padding: 0.6rem;
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 9px;
    box-shadow: 0 18px 50px rgb(0 0 0 / 32%);
  }

  .table-head {
    font-size: 0.76rem;
    font-weight: 600;
  }

  .table-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.6rem;
    font-size: 0.74rem;
    color: var(--muted);
  }

  .table-row input {
    width: 4.2rem;
    font: inherit;
    font-size: 0.76rem;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.18rem 0.4rem;
  }

  .table-actions {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    padding-top: 0.1rem;
  }

  .table-hint {
    font-size: 0.68rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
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

  .push {
    font: inherit;
    font-size: 0.72rem;
    color: var(--accent);
    background: none;
    border: 1px solid color-mix(in srgb, var(--accent) 40%, var(--border-strong));
    border-radius: 5px;
    padding: 0.14rem 0.45rem;
    cursor: pointer;
  }

  .push:hover:not(:disabled) {
    background: color-mix(in srgb, var(--accent) 12%, transparent);
  }

  .push:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .card-trigger {
    font: inherit;
    font-size: 0.72rem;
    color: var(--text);
    background: none;
    border: 1px solid color-mix(in srgb, var(--accent) 35%, var(--border-strong));
    border-radius: 5px;
    padding: 0.14rem 0.5rem;
    cursor: pointer;
  }

  .card-trigger:hover:not(:disabled) {
    background: color-mix(in srgb, var(--accent) 10%, transparent);
  }

  .card-trigger:disabled {
    opacity: 0.45;
    cursor: default;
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

  .banner.warn {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    color: var(--warn);
    background: color-mix(in srgb, var(--warn) 12%, var(--panel));
  }

  .banner.warn button {
    font: inherit;
    font-size: 0.72rem;
    color: var(--text);
    background: var(--panel-alt);
    border: 1px solid color-mix(in srgb, var(--warn) 40%, var(--border-strong));
    border-radius: 4px;
    padding: 0.12rem 0.45rem;
    cursor: pointer;
  }

  .banner.warn button:hover {
    border-color: var(--warn);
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
    background: var(--outline-bg, var(--panel));
  }

  .gutter {
    position: relative;
    min-height: 0;
    background: var(--outline-bg, var(--panel));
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

  .live {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
    max-height: 18rem;
    overflow: auto;
  }

  .pane {
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--panel-alt);
    overflow: hidden;
  }

  .pane-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    padding: 0.18rem 0.45rem;
    font-size: 0.62rem;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--muted);
    border-bottom: 1px solid var(--border);
  }

  .pane-meta {
    font-variant-numeric: tabular-nums;
  }

  .thinking,
  .writing {
    margin: 0;
    padding: 0.4rem 0.5rem;
    max-height: 8rem;
    overflow: auto;
    white-space: pre-wrap;
    word-break: break-word;
    font-size: 0.72rem;
    line-height: 1.45;
  }

  .thinking {
    color: var(--muted);
    font-style: italic;
  }

  .writing {
    font-family: var(--cm-font, ui-monospace, Menlo, monospace);
    color: var(--text);
  }

  .caret {
    color: var(--accent);
    animation: blink 1s steps(2, start) infinite;
  }

  @keyframes blink {
    to {
      visibility: hidden;
    }
  }

  .stop {
    font: inherit;
    font-size: 0.74rem;
    border-radius: 5px;
    padding: 0.2rem 0.6rem;
    cursor: pointer;
    color: #fff;
    background: var(--danger);
    border: 1px solid var(--danger);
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
