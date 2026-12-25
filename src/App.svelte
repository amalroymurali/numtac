<script lang="ts">
  import { onMount } from 'svelte'
  import { initialStudy } from './lib/api'
  import { activeEditor } from './lib/activeEditor.svelte'
  import ChapterList from './lib/components/ChapterList.svelte'
  import NewChapterDialog from './lib/components/NewChapterDialog.svelte'
  import StagePane from './lib/components/StagePane.svelte'
  import SettingsDialog from './lib/components/SettingsDialog.svelte'
  import ShortcutsDialog from './lib/components/ShortcutsDialog.svelte'
  import StageTabs from './lib/components/StageTabs.svelte'
  import { startColumnDrag } from './lib/drag'
  import { docs } from './lib/docs.svelte'
  import { formatTables } from './lib/editor/tableFormat'
  import { EDITOR_ACTIONS, keybindings, shortcutText } from './lib/keybindings.svelte'
  import { panels } from './lib/panels.svelte'
  import { isProseStage, isTextStage, type Stage } from './lib/stages'
  import { study } from './lib/study.svelte'
  import { FONT_DEFAULT, FONT_MAX, FONT_MIN, ui } from './lib/ui.svelte'

  async function openStudy(): Promise<void> {
    await study.chooseRoot()
  }

  /** Aligns the live editor's tables in place so save keeps cursor and undo. */
  function formatActiveTables(): void {
    const handle = activeEditor.handle
    if (!handle) return
    const doc = handle.text()
    const next = formatTables(doc)
    if (next === doc) return
    const cursor = Math.min(handle.cursorOffset(), next.length)
    handle.replaceRange(0, doc.length, next)
    handle.selectRange(cursor, cursor)
  }

  async function saveCurrent(): Promise<void> {
    const chapter = study.selected
    if (!chapter || !isTextStage(study.stage) || study.stage === 'decisions') return
    formatActiveTables()
    await docs.save(chapter.id, study.stage)
  }

  async function rescanStudy(): Promise<void> {
    if (!study.index) return
    if (docs.hasDirty()) {
      study.error = 'Save or reload the edited document before rescanning the study.'
      return
    }
    await study.reload()
  }

  const GO_STAGES: Record<string, Stage> = {
    'go-instruct': 'instruct',
    'go-scratchpad': 'scratchpad',
    'go-results': 'results',
    'go-present': 'present',
    'go-draft': 'draft',
    'go-publish': 'publish',
    'go-dashboard': 'dashboard',
    'go-billboard': 'billboard',
    'go-decisions': 'decisions',
  }

  const MENU_ACTIONS: Record<string, string> = {
    settings: 'preferences',
    shortcuts: 'shortcuts',
    'new-chapter': 'new-chapter',
    open: 'open-study',
    save: 'save',
    rescan: 'rescan',
    'hide-sidebar': 'toggle-sidebar',
    'font-larger': 'font-larger',
    'font-smaller': 'font-smaller',
    'font-reset': 'font-reset',
  }

  async function runAction(actionId: string): Promise<void> {
    const go = GO_STAGES[actionId]
    if (go) {
      study.setStage(go)
      return
    }
    switch (actionId) {
      case 'new-chapter':
        if (study.index) newChapterOpen = true
        break
      case 'open-study':
        await openStudy()
        break
      case 'save':
        await saveCurrent()
        break
      case 'rescan':
        if (study.index) await rescanStudy()
        break
      case 'toggle-sidebar':
        ui.toggleSidebar()
        break
      case 'toggle-opencode':
        if (isProseStage(study.stage)) ui.toggleOpencode()
        break
      case 'toggle-outline':
        ui.setOutlineOpen(!ui.outlineOpen)
        break
      case 'font-larger':
        ui.stepFont(1)
        break
      case 'font-smaller':
        ui.stepFont(-1)
        break
      case 'font-reset':
        ui.resetFont()
        break
      case 'preferences':
        settingsOpen = true
        break
      case 'shortcuts':
        shortcutsOpen = true
        break
      case 'open-decisions-console':
        if (study.selected) {
          panels.request('decisions')
          study.setStage('decisions')
        }
        break
      case 'open-present-console':
        if (study.selected) {
          panels.request('present')
          study.setStage('present')
        }
        break
    }
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented) return
    if (shortcutsOpen || settingsOpen || newChapterOpen) return
    const actionId = keybindings.matchEvent(event)
    if (!actionId) return
    if (EDITOR_ACTIONS.has(actionId)) return
    event.preventDefault()
    void runAction(actionId)
  }

  let studyName = $derived(study.index?.name ?? 'No study open')
  let chapterName = $derived(
    study.selected ? (study.selected.title ?? study.selected.id) : null,
  )
  let settingsOpen = $state(false)
  let shortcutsOpen = $state(false)
  let newChapterOpen = $state(false)
  // Study-root observations are advisory; a new scan shows them again.
  let warningsOpen = $state(true)
  $effect(() => {
    void study.index
    warningsOpen = true
  })

  // `NumTacStudio.app --args <study-root>` opens a study without the picker.
  onMount(() => {
    void (async () => {
      try {
        const root = await initialStudy()
        if (root) await study.load(root)
      } catch {
        // Running in a plain browser (demo harness): no backend, nothing to do.
      }
    })()
  })

  // The native menu emits its item id; run the same function the key handler
  // does. In the demo harness there is no event bridge.
  onMount(() => {
    let unlisten: (() => void) | null = null
    void import('@tauri-apps/api/event')
      .then(({ listen }) =>
        listen<string>('menu', (event) => {
          const actionId = MENU_ACTIONS[event.payload]
          if (actionId) void runAction(actionId)
        }),
      )
      .then((fn) => {
        unlisten = fn
      })
      .catch(() => {})
    keybindings.syncMenu()
    return () => unlisten?.()
  })

  function startSidebarDrag(event: PointerEvent): void {
    const startX = event.clientX
    const startWidth = ui.sidebarWidth
    startColumnDrag(event, (clientX) => {
      ui.setSidebarWidth(startWidth + clientX - startX)
    })
  }

  function onSidebarKey(event: KeyboardEvent): void {
    if (event.key === 'ArrowLeft') {
      event.preventDefault()
      ui.setSidebarWidth(ui.sidebarWidth - 10)
    } else if (event.key === 'ArrowRight') {
      event.preventDefault()
      ui.setSidebarWidth(ui.sidebarWidth + 10)
    }
  }

  /** Middle-truncates long paths so both the root and the leaf stay visible. */
  function shortPath(path: string, max = 72): string {
    if (path.length <= max) return path
    const head = Math.ceil((max - 1) / 2)
    const tail = Math.floor((max - 1) / 2)
    return `${path.slice(0, head)}…${path.slice(-tail)}`
  }
</script>

<svelte:window onkeydown={onKeydown} />

<div class="app">
  <header class="titlebar" data-tauri-drag-region="deep">
    <div class="brand">
      <span class="mark" aria-hidden="true"></span>
      <span class="product">NumTacStudio</span>
      <span class="sep">/</span>
      <span class="study" title={study.index?.root ?? ''}>{studyName}</span>
      {#if chapterName}
        <span class="sep">/</span>
        <span class="chapter" title={study.selected?.path ?? ''}>{chapterName}</span>
      {/if}
    </div>

    <div class="actions">
      <button
        type="button"
        class="ghost settings"
        title="Preferences — document, editor, layout"
        aria-label="Preferences"
        onclick={() => (settingsOpen = true)}
      >⚙</button>
      <div class="fontsize" role="group" aria-label="Document text size">
        <button
          type="button"
          class="step"
          title="Smaller document text"
          disabled={ui.fontSize <= FONT_MIN}
          onclick={() => ui.stepFont(-1)}
        >A−</button>
        <button
          type="button"
          class="value"
          title="Reset document text to {FONT_DEFAULT} px"
          onclick={() => ui.resetFont()}
        >{ui.fontSize}</button>
        <button
          type="button"
          class="step"
          title="Larger document text"
          disabled={ui.fontSize >= FONT_MAX}
          onclick={() => ui.stepFont(1)}
        >A+</button>
      </div>
      <button type="button" class="ghost" disabled={!study.index || study.busy} onclick={() => study.reload()}>
        Rescan
      </button>
      <button type="button" class="primary" disabled={study.busy} onclick={() => study.chooseRoot()}>
        {study.busy ? 'Scanning…' : 'Open Study…'}
      </button>
    </div>
  </header>

  {#if study.error}
    <div class="banner" role="alert">
      <span>{study.error}</span>
      <button type="button" class="ghost small" onclick={() => (study.error = null)}>Dismiss</button>
    </div>
  {/if}

  {#if warningsOpen && study.index && study.index.warnings.length > 0}
    <div class="banner warn notice" role="status">
      <span>{study.index.warnings.join(' · ')}</span>
      <button type="button" class="ghost small" onclick={() => (warningsOpen = false)}>Dismiss</button>
    </div>
  {/if}

  <div
    class="body"
    style={ui.sidebarOpen
      ? `grid-template-columns: ${ui.sidebarWidth}px 6px minmax(0, 1fr)`
      : 'grid-template-columns: 34px minmax(0, 1fr)'}
  >
    {#if ui.sidebarOpen}
      <aside class="left">
        <ChapterList />
      </aside>
      <!-- A splitter is an interactive separator; the ARIA pattern needs both. -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <div
        class="gutter"
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize the chapter list"
        tabindex="0"
        title="Drag to resize · double-click to reset"
        onpointerdown={startSidebarDrag}
        ondblclick={() => ui.resetSidebar()}
        onkeydown={onSidebarKey}
      ></div>
    {:else}
      <aside class="rail" aria-label="Chapter list collapsed">
        <button
          type="button"
          class="rail-toggle"
          title={`Show the chapter list (${shortcutText('toggle-sidebar')})`}
          aria-label="Show the chapter list"
          aria-expanded="false"
          aria-controls="chapter-list"
          onclick={() => ui.setSidebarOpen(true)}
        >»</button>
        <span class="rail-label">Chapters</span>
        {#if study.index}
          <span class="rail-count">{study.index.chapters.length}</span>
        {/if}
      </aside>
    {/if}
    <main class="center">
      <StageTabs />
      <StagePane />
    </main>
  </div>

  <footer class="statusbar">
    {#if study.index}
      <span class="path" title={study.index.root}>{shortPath(study.index.root)}</span>
      <span class="spacer"></span>
      <span>{study.validCount} valid</span>
      {#if study.invalidCount > 0}
        <span class="bad">{study.invalidCount} invalid</span>
      {/if}
    {:else}
      <span class="muted">No study open — use {shortcutText('open-study')} or Open Study…</span>
    {/if}
  </footer>

  <SettingsDialog
    bind:open={settingsOpen}
    onopenshortcuts={() => {
      shortcutsOpen = true
    }}
  />
  <ShortcutsDialog bind:open={shortcutsOpen} />
  <NewChapterDialog bind:open={newChapterOpen} />
</div>

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: 100vh;
    overflow: hidden;
  }

  .titlebar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 0.45rem 1rem;
    padding: 0.55rem 0.85rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel);
    -webkit-user-select: none;
    user-select: none;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    flex: 1 1 11rem;
    min-width: 0;
    overflow: hidden;
    font-size: 0.85rem;
  }

  .mark {
    width: 14px;
    height: 14px;
    border-radius: 4px;
    background: linear-gradient(160deg, var(--accent), var(--accent-2));
    flex: none;
  }

  .product {
    font-weight: 600;
    letter-spacing: 0.01em;
  }

  .sep {
    color: var(--muted);
  }

  .study {
    flex: 0 1 auto;
    min-width: 0;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .chapter {
    flex: 0 2 auto;
    min-width: 0;
    color: var(--text);
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 0.4rem;
    flex: 0 1 auto;
  }

  button {
    font: inherit;
    font-size: 0.8rem;
    border-radius: 6px;
    padding: 0.3rem 0.7rem;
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

  button.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: #fff;
    font-weight: 500;
  }

  button.primary:hover:not(:disabled) {
    filter: brightness(1.06);
  }

  button.ghost {
    background: transparent;
  }

  button.settings {
    padding: 0.28rem 0.5rem;
    font-size: 0.9rem;
    line-height: 1;
  }

  button.small {
    padding: 0.15rem 0.5rem;
    font-size: 0.75rem;
  }

  .fontsize {
    display: flex;
    align-items: center;
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    overflow: hidden;
  }

  .fontsize button {
    border: none;
    border-radius: 0;
    background: none;
    padding: 0.28rem 0.42rem;
    font-size: 0.72rem;
    color: var(--muted);
    line-height: 1;
  }

  .fontsize button:hover:not(:disabled) {
    background: var(--hover);
    color: var(--text);
  }

  .fontsize .value {
    min-width: 1.9rem;
    border-left: 1px solid var(--border);
    border-right: 1px solid var(--border);
    font-variant-numeric: tabular-nums;
    color: var(--text);
  }

  .fontsize .step {
    font-weight: 600;
  }

  .banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.45rem 0.9rem;
    font-size: 0.8rem;
    background: color-mix(in srgb, var(--danger) 12%, var(--panel));
    border-bottom: 1px solid color-mix(in srgb, var(--danger) 35%, var(--border));
    color: var(--text);
  }

  .banner.warn {
    background: color-mix(in srgb, var(--warn) 14%, var(--panel));
    border-bottom-color: color-mix(in srgb, var(--warn) 40%, var(--border));
  }

  /* A non-fatal observation must never take the room of the work: small text,
     one line, and dismissible. */
  .banner.notice {
    padding: 0.22rem 0.9rem;
    font-size: 0.7rem;
    color: var(--muted);
  }

  .body {
    flex: 1;
    min-height: 0;
    display: grid;
  }

  .left {
    min-height: 0;
    background: var(--panel-alt);
    overflow: hidden;
  }

  .rail {
    min-height: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.45rem;
    padding-top: 0.35rem;
    background: var(--panel-alt);
    border-right: 1px solid var(--border);
  }

  .rail-toggle {
    font: inherit;
    font-size: 0.8rem;
    line-height: 1;
    color: var(--text);
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.15rem 0.32rem;
    cursor: pointer;
  }

  .rail-toggle:hover {
    background: var(--hover);
  }

  .rail-label {
    flex: 1;
    writing-mode: vertical-rl;
    transform: rotate(180deg);
    font-size: 0.62rem;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .rail-count {
    padding-bottom: 0.4rem;
    font-size: 0.62rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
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

  .center {
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg);
  }

  .statusbar {
    display: flex;
    align-items: center;
    gap: 0.85rem;
    padding: 0.3rem 0.9rem;
    border-top: 1px solid var(--border);
    background: var(--panel);
    font-size: 0.72rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 60%;
  }

  .spacer {
    flex: 1;
  }

  .bad {
    color: var(--danger);
    font-weight: 600;
  }

  .muted {
    color: var(--muted);
  }
</style>
