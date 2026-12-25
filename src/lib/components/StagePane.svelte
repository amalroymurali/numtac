<script lang="ts">
  import type { Violation } from '../api'
  import { agentPin } from '../agentPin.svelte'
  import { shortcutText } from '../keybindings.svelte'
  import { startColumnDrag } from '../drag'
  import { agentPinKey, isPinnedStage, isProseStage } from '../stages'
  import { study } from '../study.svelte'
  import { ui } from '../ui.svelte'
  import { webEditAudit } from '../webEditAudit.svelte'
  import AgentPinBrace from './AgentPinBrace.svelte'
  import BillboardStage from './BillboardStage.svelte'
  import DashboardStage from './DashboardStage.svelte'
  import DecisionsStage from './DecisionsStage.svelte'
  import OpenCodePane from './OpenCodePane.svelte'
  import PresentStage from './PresentStage.svelte'
  import ProseStage from './ProseStage.svelte'
  import ScratchpadStage from './ScratchpadStage.svelte'
  import StageWorkspace from './StageWorkspace.svelte'

  let chapter = $derived(study.selected)
  let violations = $derived(
    chapter && chapter.status.state === 'invalid' ? chapter.status.violations : [],
  )
  let showChat = $derived(Boolean(chapter) && isProseStage(study.stage))
  let currentPinKey = $derived(
    chapter && isPinnedStage(study.stage)
      ? agentPinKey(chapter.path, study.stage)
      : null,
  )
  let pinned = $derived(
    Boolean(currentPinKey && agentPin.view?.key === currentPinKey),
  )

  // The audit watcher is shell-level on purpose: it must keep watching while
  // Decisions or Dashboard is showing, because that is when agents write.
  $effect(() => {
    const target = chapter
    if (!target) {
      webEditAudit.stop()
      return
    }
    webEditAudit.start(target)
    return () => webEditAudit.stop()
  })

  function startChatDrag(event: PointerEvent): void {
    const startX = event.clientX
    const startWidth = ui.opencodeWidth
    startColumnDrag(event, (clientX) => {
      ui.setOpencodeWidth(startWidth - (clientX - startX))
    })
  }

  function onChatKey(event: KeyboardEvent): void {
    if (event.key === 'ArrowLeft') {
      event.preventDefault()
      ui.setOpencodeWidth(ui.opencodeWidth + 20)
    } else if (event.key === 'ArrowRight') {
      event.preventDefault()
      ui.setOpencodeWidth(ui.opencodeWidth - 20)
    }
  }

  const KIND_LABELS: Record<Violation['kind'], string> = {
    missingFile: 'missing file',
    missingDir: 'missing folder',
    unexpectedEntry: 'unexpected entry',
    wrongType: 'wrong type',
    unreadable: 'unreadable',
  }
</script>

<div class="workspace">
  <section class="stage">
    {#if !study.index}
    <div class="empty">
      <h2>Open a study root</h2>
      <p>
        A study root contains <code>chapter-*</code> folders, each holding the
        stage files (<code>instruct.qmd</code>, <code>decisions.qmd</code>,
        <code>scratchpad.qmd</code>, <code>results.qmd</code>, <code>draft.qmd</code>,
        <code>publish.qmd</code>, <code>present.qmd</code> and
        <code>dashboard.html</code>), an optional <code>billboard.qmd</code>, and
        the <code>code/</code>, <code>data/</code> and <code>plots/</code>
        folders.
      </p>
      <p class="muted">Use <kbd>{shortcutText('open-study')}</kbd> or the button in the toolbar.</p>
    </div>
  {:else if !chapter}
    <div class="empty">
      <h2>No chapter selected</h2>
      <p class="muted">Pick a chapter in the left pane.</p>
    </div>
  {:else if violations.length > 0}
    <div class="violations">
      <header>
        <h2>Schema violation — chapter blocked</h2>
        <p>
          <code>{chapter.id}</code> does not match the closed chapter schema. The backend
          refuses to open it until the folder is fixed on disk.
        </p>
      </header>
      <ul>
        {#each violations as violation (violation.path + violation.kind)}
          <li>
            <span class="kind">{KIND_LABELS[violation.kind]}</span>
            <code class="path">{violation.path}</code>
            <span class="detail">{violation.detail}</span>
          </li>
        {/each}
      </ul>
    </div>
  {:else if study.stage === 'instruct' || study.stage === 'results'}
    <ProseStage {chapter} stage={study.stage} />
  {:else if study.stage === 'scratchpad'}
    <ScratchpadStage {chapter} />
  {:else if study.stage === 'billboard'}
    <BillboardStage {chapter} />
  {:else if study.stage === 'decisions'}
    <DecisionsStage {chapter} />
  {:else if study.stage === 'dashboard'}
    <DashboardStage {chapter} />
  {:else if study.stage === 'present'}
    <PresentStage {chapter} />
  {:else}
    <StageWorkspace {chapter} stage={study.stage} />
  {/if}
  </section>

  {#if showChat && chapter}
    {#if ui.opencodeOpen}
      <!-- A splitter is an interactive separator; the ARIA pattern needs both. -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <div
        class="gutter"
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize the OpenCode pane"
        tabindex="0"
        title="Drag to resize · double-click to reset"
        onpointerdown={startChatDrag}
        ondblclick={() => ui.resetOpencodeWidth()}
        onkeydown={onChatKey}
      ></div>
    {:else}
      <aside class="chat-rail" aria-label="OpenCode pane collapsed">
        <button
          type="button"
          class="rail-toggle"
          title="Show the shared OpenCode pane"
          aria-label="Show the shared OpenCode pane"
          aria-expanded="false"
          onclick={() => ui.setOpencodeOpen(true)}
        >«</button>
        <span class="rail-label">OpenCode</span>
        {#if pinned}
          <span class="rail-pin" title="OpenCode is pinned in this editor" aria-label="OpenCode is pinned in this editor">✦</span>
        {/if}
      </aside>
    {/if}
    <!-- Kept mounted while collapsed so the web UI keeps its scroll position;
         only leaving the prose stages unmounts it, and the session is reused. -->
    <aside
      class="chat-pane"
      class:collapsed={!ui.opencodeOpen}
      style="width: {ui.opencodeWidth}px"
      aria-hidden={!ui.opencodeOpen}
    >
      <OpenCodePane
        {chapter}
        stage={study.stage}
        oncollapse={() => ui.setOpencodeOpen(false)}
      />
      <AgentPinBrace pinKey={currentPinKey} />
    </aside>
  {/if}
</div>

<style>
  .workspace {
    flex: 1;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  .stage {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .chat-pane {
    position: relative;
    flex: none;
    min-height: 0;
    min-width: 0;
    max-width: 48%;
    overflow: hidden;
    border-left: 1px solid var(--border);
    background: var(--panel-alt);
  }

  .chat-pane.collapsed {
    display: none;
  }

  .chat-rail {
    flex: none;
    width: 34px;
    min-height: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.45rem;
    padding-top: 0.35rem;
    background: var(--panel-alt);
    border-left: 1px solid var(--border);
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

  .rail-pin {
    flex: none;
    width: 22px;
    height: 22px;
    margin-bottom: 0.5rem;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: 999px;
    background: var(--accent);
    color: #fff;
    font-size: 0.82rem;
    font-weight: 700;
    line-height: 1;
    box-shadow:
      0 0 0 2px color-mix(in srgb, var(--panel-alt) 80%, transparent),
      0 0 8px color-mix(in srgb, var(--accent) 55%, transparent);
  }

  .gutter {
    position: relative;
    flex: none;
    width: 6px;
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

  .empty {
    margin: auto;
    max-width: 34rem;
    padding: 2rem;
    text-align: center;
  }

  .empty h2 {
    margin: 0 0 0.6rem;
    font-size: 1.05rem;
    font-weight: 600;
  }

  .empty p {
    margin: 0.35rem 0;
    font-size: 0.86rem;
    line-height: 1.55;
    color: var(--muted);
  }

  code {
    font-family: var(--mono);
    font-size: 0.82em;
    padding: 0.08em 0.32em;
    border-radius: 3px;
    background: var(--code-bg);
  }

  kbd {
    font-family: var(--mono);
    font-size: 0.8em;
    padding: 0.1em 0.35em;
    border: 1px solid var(--border-strong);
    border-bottom-width: 2px;
    border-radius: 4px;
    background: var(--panel);
  }

  .violations {
    margin: 1.5rem auto;
    padding: 0 1.5rem;
    max-width: 52rem;
    width: 100%;
    overflow-y: auto;
  }

  .violations header h2 {
    margin: 0 0 0.4rem;
    font-size: 1rem;
    font-weight: 600;
    color: var(--danger);
  }

  .violations header p {
    margin: 0 0 1rem;
    font-size: 0.85rem;
    line-height: 1.55;
    color: var(--muted);
  }

  .violations ul {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 8px;
    overflow: hidden;
  }

  .violations li {
    display: grid;
    grid-template-columns: 9.5rem 1fr;
    gap: 0.25rem 0.75rem;
    padding: 0.6rem 0.85rem;
    font-size: 0.82rem;
    border-bottom: 1px solid var(--border);
  }

  .violations li:last-child {
    border-bottom: none;
  }

  .kind {
    color: var(--danger);
    font-weight: 600;
  }

  .path {
    justify-self: start;
  }

  .detail {
    grid-column: 2;
    color: var(--muted);
  }
</style>
