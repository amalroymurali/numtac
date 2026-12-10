<script lang="ts">
  import { tick, untrack } from 'svelte'
  import {
    agentChat,
    agentRunView,
    cancelAgentRun,
    decide,
    deleteEntry,
    editDecision,
    listDecisions,
    listExecutions,
    proposeEntry,
    runDecision,
    startAgentQueue,
    submitJob,
    type AgentRunView,
    type ChapterEntry,
    type Decision,
    type ExecutionEntry,
  } from '../api'
  import { activity } from '../activity.svelte'
  import { docs } from '../docs.svelte'
  import { describeError } from '../errors'
  import { promote } from '../promote.svelte'
  import AgentConsole from './AgentConsole.svelte'
  import DecisionComposer from './DecisionComposer.svelte'
  import AgentPanel from './AgentPanel.svelte'
  import ExecutionList from './ExecutionList.svelte'
  import QmdPreview from './QmdPreview.svelte'

  let { chapter }: { chapter: ChapterEntry } = $props()

  type Kind = 'surprise' | 'decision'

  const DECISION_ACTIONS = [
    { label: 'Sign', status: 'SIGNED' },
    { label: 'Reject', status: 'REJECTED' },
    { label: 'Postpone', status: 'POSTPONED' },
  ]

  const SURPRISE_ACTIONS = [{ label: 'Sign', status: 'SIGNED' }]

  let all = $state<Decision[]>([])
  let executions = $state<ExecutionEntry[]>([])
  let decisionsError = $state<string | null>(null)
  let selectedId = $state<string | null>(null)
  let expandedId = $state<string | null>(null)
  let pendingDelete = $state<string | null>(null)
  let viewingId = $state<string | null>(null)
  let editingId = $state<string | null>(null)
  let editAction = $state('')
  let editText = $state('')
  let editParametersText = $state('{}')
  let editWhy = $state('')
  let editWasSigned = $state(false)
  let busy = $state<string | null>(null)
  let agentOpen = $state(false)
  let agentRun = $state<AgentRunView | null>(null)
  let agentStarting = $state(false)
  let agentSending = $state(false)
  let actionError = $state<string | null>(null)
  let notice = $state<string | null>(null)
  let logBody = $state<HTMLDivElement>()

  let composeKind = $state<Kind>('decision')
  let entryText = $state('')
  let composing = $state(false)
  let composeError = $state<string | null>(null)
  let composeNotice = $state<string | null>(null)
  let composerOpen = $state(false)
  let logOpen = $state(false)
  let buildOpen = $state(false)

  let agentRunning = $derived(agentRun?.status === 'running')
  let locked = $derived(
    busy !== null || agentRunning || agentStarting || composing,
  )
  // Proposals and signatures are app-authored appends, so they stay available
  // while Execute runs; only another run, command, or rewrite is locked.
  let appendLocked = $derived(
    busy !== null || agentStarting || composing,
  )
  let busyIndicator = $derived(
    busy !== null || agentRunning || agentStarting || agentSending,
  )

  $effect(() => {
    if (!busyIndicator) return
    return activity.begin('decisions')
  })

  let entry = $derived(docs.peek(chapter.id, 'decisions'))

  let groups = $derived([
    {
      key: 'surprise' as const,
      title: 'Surprises',
      hint: 'unexpected observations',
      rows: all.filter((item) => item.kind === 'surprise'),
      actions: SURPRISE_ACTIONS,
    },
    {
      key: 'decision' as const,
      title: 'Decisions',
      hint: 'choices and their authorisation',
      rows: all.filter((item) => item.kind === 'decision'),
      actions: DECISION_ACTIONS,
    },
  ])

  function parametersOf(item: Decision | null): Record<string, unknown> {
    if (!item?.parameters) return {}
    try {
      const parsed = JSON.parse(item.parameters)
      return parsed && typeof parsed === 'object' ? (parsed as Record<string, unknown>) : {}
    } catch {
      return {}
    }
  }

  // Only build decisions join the execute queue. Chat, insert, draft and
  // Present builds have their own signed records; shell and job decisions have
  // their own path.
  function isBuildDecision(item: Decision): boolean {
    if (item.kind !== 'decision') return false
    const params = parametersOf(item)
    const mode = typeof params.mode === 'string' ? params.mode : ''
    if (
      mode === 'chat' ||
      mode === 'chat-readonly' ||
      mode === 'insert' ||
      mode === 'draft' ||
      mode === 'present' ||
      mode === 'present-master' ||
      mode === 'present-full' ||
      mode === 'present-chat' ||
      mode === 'agent-chat'
    ) {
      return false
    }
    if ('command' in params || 'host' in params || 'script' in params) return false
    const task = typeof params.task === 'string' ? params.task : (item.action ?? '')
    return task.trim().length > 0
  }

  function executionsFor(id: string | null): ExecutionEntry[] {
    if (!id) return []
    return executions.filter((entry) => entry.decisionId === id)
  }

  function isExecuted(item: Decision): boolean {
    return executionsFor(item.id).some(
      (entry) => entry.kind === 'agent' && entry.status === 'ok',
    )
  }

  /** Only an unsigned proposal with no execution record may be deleted. */
  function canDelete(item: Decision): boolean {
    if (!item.id || item.signature !== null) return false
    if (item.status !== 'PROPOSED' && item.status !== 'UNMARKED') return false
    if (executionsFor(item.id).length > 0) return false
    // A log rewrite during another decisions run would trip its tamper guard.
    return !activity.isRunning('decisions')
  }

  /**
   * Editable until an execution record exists, whatever the current answer is:
   * a rejected or postponed decision can be rewritten and proposed again.
   */
  function canEdit(item: Decision): boolean {
    if (!item.id || locked) return false
    if (executionsFor(item.id).length > 0) return false
    return !activity.isRunning('decisions')
  }

  function startEdit(item: Decision): void {
    if (!canEdit(item) || !item.id) return
    editingId = item.id
    editAction = item.action ?? ''
    editParametersText = item.parameters ?? '{}'
    editText = item.what ?? item.action ?? ''
    editWhy = item.why ?? ''
    editWasSigned = item.signature !== null || item.status === 'SIGNED'
    actionError = null
    notice = null
  }

  function cancelEdit(): void {
    editingId = null
    editAction = ''
    editParametersText = '{}'
    editText = ''
    editWhy = ''
    editWasSigned = false
  }

  async function saveEdit(item: Decision): Promise<void> {
    if (!item.id || editingId !== item.id || locked) return
    const target = chapter
    const id = item.id
    busy = id
    actionError = null
    notice = null
    try {
      await editDecision(
        target.path,
        id,
        editAction,
        editParametersText,
        editText,
        editWhy,
      )
      if (chapter.path !== target.path) return
      const wasSigned = editWasSigned
      cancelEdit()
      await reloadLog()
      notice = wasSigned
        ? `Edited ${short(id)} — its signature was cleared; sign it again.`
        : `Edited proposal ${short(id)}.`
    } catch (cause) {
      if (chapter.path === target.path) actionError = describeError(cause)
    } finally {
      busy = null
    }
  }

  // A delete is a two-click action; let the confirmation expire.
  $effect(() => {
    const id = pendingDelete
    if (!id) return
    const timer = setTimeout(() => {
      if (pendingDelete === id) pendingDelete = null
    }, 5_000)
    return () => clearTimeout(timer)
  })

  function isQueued(item: Decision): boolean {
    return (
      item.kind === 'decision' &&
      item.status === 'SIGNED' &&
      item.verified &&
      isBuildDecision(item) &&
      !isExecuted(item)
    )
  }

  let queue = $derived(all.filter((item) => isQueued(item)))

  let selected = $derived(all.find((item) => item.id === selectedId) ?? null)
  let canRun = $derived(
    selected !== null &&
      selected.kind === 'decision' &&
      selected.status === 'SIGNED' &&
      selected.verified &&
      typeof parametersOf(selected).command === 'string',
  )
  let canSubmit = $derived(
    selected !== null &&
      selected.kind === 'decision' &&
      selected.status === 'SIGNED' &&
      selected.verified &&
      typeof parametersOf(selected).host === 'string' &&
      typeof parametersOf(selected).remote_dir === 'string' &&
      typeof parametersOf(selected).script === 'string',
  )

  let runHint = $derived.by(() => {
    if (!selected) return 'Select a decision first'
    if (selected.kind !== 'decision') return 'Surprises cannot be run'
    if (selected.status !== 'SIGNED') return `Decision is ${selected.status}`
    if (!selected.verified) return 'The signature does not verify'
    if (typeof parametersOf(selected).command !== 'string') {
      return 'No command in this decision; use Execute for the build agent'
    }
    return selected.action ?? selected.id
  })

  let queueHint = $derived.by(() => {
    if (agentRunning) {
      const done = agentRun?.queueDone ?? 0
      const total = agentRun?.queueTotal ?? 0
      const current = agentRun?.currentDecision
        ? ` · ${short(agentRun.currentDecision)}`
        : ''
      return total > 0
        ? `Executing ${Math.min(done + 1, total)}/${total}${current}`
        : `Executing${current}`
    }
    if (queue.length === 0) return 'No signed decision waiting'
    return `${queue.length} signed decision${queue.length === 1 ? '' : 's'} queued`
  })

  async function refresh(): Promise<void> {
    try {
      const [nextDecisions, nextExecutions] = await Promise.all([
        listDecisions(chapter.path),
        listExecutions(chapter.path),
      ])
      all = nextDecisions
      executions = nextExecutions
      decisionsError = null
      if (selectedId && !all.some((item) => item.id === selectedId)) {
        selectedId = null
      }
      if (expandedId && !all.some((item) => item.id === expandedId)) {
        expandedId = null
      }
    } catch (cause) {
      all = []
      executions = []
      decisionsError = describeError(cause)
    }
  }

  $effect(() => {
    const target = chapter
    untrack(() => {
      void docs.load(target, 'decisions')
    })
  })

  let logFingerprint = $derived(entry?.file?.fingerprint ?? '')

  // The backend is the only writer of decisions.qmd (entries, runs, drafts),
  // so a new fingerprint means the tables may be stale.
  $effect(() => {
    logFingerprint
    untrack(() => {
      void refresh()
      void tick().then(scrollToEnd)
    })
  })

  // A reply promoted from the ScratchPad only fills the composer. The
  // scientist still presses "Add proposal" and then "Sign".
  $effect(() => {
    const draft = promote.decisionDraft
    if (draft === null) return
    untrack(() => {
      composeKind = 'decision'
      entryText = draft
      composeError = null
      composeNotice = 'From the ScratchPad chat — review it, then Add proposal.'
      composerOpen = true
      promote.takeDecisionDraft()
    })
  })

  function scrollToEnd(): void {
    setTimeout(() => {
      logBody?.querySelector('.preview-scroll')?.scrollTo({ top: 1e9 })
    }, 300)
  }

  async function reloadLog(): Promise<void> {
    await docs.load(chapter, 'decisions', { force: true })
    await refresh()
    await tick()
    scrollToEnd()
  }

  async function removeEntry(decision: Decision): Promise<void> {
    if (!decision.id || locked || !canDelete(decision)) return
    if (pendingDelete !== decision.id) {
      pendingDelete = decision.id
      return
    }

    const target = chapter
    const id = decision.id
    busy = id
    actionError = null
    notice = null
    composeNotice = null
    composeError = null
    try {
      await deleteEntry(target.path, id)
      if (chapter.path !== target.path) return
      pendingDelete = null
      if (selectedId === id) selectedId = null
      await reloadLog()
      notice = `Deleted unsigned proposal ${short(id)}.`
    } catch (cause) {
      if (chapter.path === target.path) actionError = describeError(cause)
    } finally {
      busy = null
    }
  }

  async function act(decision: Decision, status: string): Promise<void> {
    if (!decision.id || appendLocked) return

    busy = decision.id
    actionError = null
    notice = null
    composeNotice = null
    composeError = null
    try {
      await decide(chapter.path, decision.id, status)
      selectedId = decision.id
      await reloadLog()
      notice = `${decision.id} → ${status}`
    } catch (cause) {
      actionError = describeError(cause)
    } finally {
      busy = null
    }
  }

  async function run(): Promise<void> {
    if (!selected?.id || locked) return

    busy = selected.id
    actionError = null
    notice = null
    try {
      const record = await runDecision(chapter.path, selected.id)
      await reloadLog()
      const outcome = record.timedOut ? 'timed out' : `exit ${record.exitCode ?? 'none'}`
      notice = `Ran ${record.command} — ${outcome} in ${record.durationMs} ms`
    } catch (cause) {
      actionError = describeError(cause)
    } finally {
      busy = null
    }
  }

  async function submit(): Promise<void> {
    if (!selected?.id || locked) return

    busy = selected.id
    actionError = null
    notice = null
    try {
      const submission = await submitJob(chapter.path, selected.id)
      await reloadLog()
      notice = `Submitted to ${submission.host} — job ${submission.jobId}`
    } catch (cause) {
      actionError = describeError(cause)
    } finally {
      busy = null
    }
  }

  async function refreshAgentRun(target: ChapterEntry = chapter): Promise<void> {
    try {
      const next = await agentRunView(target.path)
      if (chapter.path === target.path) agentRun = next
    } catch {
      // Best-effort: the console is a convenience, not the source of truth.
    }
  }

  function openAgentConsole(): void {
    agentOpen = true
    void refreshAgentRun()
  }

  async function executeQueue(): Promise<void> {
    if (locked || agentStarting) return

    const ids = queue
      .map((item) => item.id)
      .filter((id): id is string => Boolean(id))
    if (ids.length === 0) return

    agentOpen = true
    agentStarting = true
    actionError = null
    notice = null
    composeNotice = null
    composeError = null

    try {
      agentRun = await startAgentQueue(chapter.path, ids)
    } catch (cause) {
      actionError = describeError(cause)
    } finally {
      agentStarting = false
    }
  }

  async function cancelAgent(): Promise<void> {
    const target = chapter
    try {
      const stopped = await cancelAgentRun(target.path)
      if (chapter.path !== target.path) return
      if (stopped) {
        notice = 'Stopping…'
        actionError = null
      }
    } catch (cause) {
      if (chapter.path === target.path) actionError = describeError(cause)
    } finally {
      void refreshAgentRun(target)
    }
  }

  async function sendAgentMessage(text: string): Promise<void> {
    if (agentSending || agentRunning) return
    const target = chapter
    agentSending = true
    actionError = null
    notice = null

    try {
      const next = await agentChat(target.path, text)
      if (chapter.path === target.path) agentRun = next
      await reloadLog()
      void docs.refresh(target, 'scratchpad')
    } catch (cause) {
      if (chapter.path === target.path) actionError = describeError(cause)
      throw cause
    } finally {
      agentSending = false
      void refreshAgentRun(target)
    }
  }

  // The backend keeps the live run in memory. Poll it while the console is
  // open or a run is active, so reasoning and tool calls arrive without a
  // Tauri event channel.
  $effect(() => {
    const target = chapter
    const active = agentOpen || agentRunning
    if (!active) return
    let stopped = false
    const poll = async () => {
      try {
        const next = await agentRunView(target.path)
        if (stopped || chapter.path !== target.path) return
        const previous = agentRun?.status ?? 'idle'
        agentRun = next
        if (previous === 'running' && next.status !== 'running') {
          void reloadLog()
          // The run may have appended a progress snippet to the ScratchPad.
          void docs.refresh(target, 'scratchpad')
          if (next.status === 'done') {
            notice = `Executed ${next.queueDone} decision${next.queueDone === 1 ? '' : 's'}; the updates are in the log.`
          } else if (next.status === 'failed') {
            actionError = next.error ?? 'The build agent failed.'
          } else if (next.status === 'cancelled') {
            notice = 'Execute cancelled.'
          }
        }
      } catch {
        // Best-effort; the command that started the run reports the real error.
      }
    }
    void poll()
    const timer = setInterval(poll, 350)
    return () => {
      stopped = true
      clearInterval(timer)
    }
  })

  function toggleHistory(id: string | null): void {
    if (!id) return
    expandedId = expandedId === id ? null : id
  }

  async function add(
    kind: Kind,
    what: string,
    why: string,
    action: string,
    parameters: string,
  ): Promise<void> {
    if (!what.trim() || appendLocked) return

    composing = true
    composeError = null
    composeNotice = null
    try {
      const decision = await proposeEntry(chapter.path, kind, what, why, action, parameters)
      entryText = ''
      composerOpen = false
      selectedId = decision.id
      await reloadLog()
      composeNotice = `Proposed ${decision.kind} ${decision.id} — sign it in the table`
    } catch (cause) {
      composeError = describeError(cause)
    } finally {
      composing = false
    }
  }

  function actionDisabled(item: Decision, status: string): boolean {
    if (appendLocked) return true
    // A SIGNED block whose signature does not verify still needs the scientist's
    // signature (imported logs, another machine); let Sign repair it.
    if (status === 'SIGNED') return item.status === 'SIGNED' && item.verified
    return item.status === status
  }

  function short(value: string | null, length = 10): string {
    if (!value) return '—'
    return value.length > length ? `${value.slice(0, length)}…` : value
  }
</script>

<div class="decisions-stage">
  <section class="entries" class:expanded={expandedId !== null}>
    <header class="panel-head">
      <h3>Decisions</h3>
      <span class="count">{all.length}</span>
      <span class="spacer"></span>
      <span class="hint">{queueHint}</span>
      <button
        type="button"
        class="ghost"
        title="Open the build agent console (reasoning, tool calls, conversation)"
        onclick={openAgentConsole}
      >Console</button>
      <button
        type="button"
        class="execute"
        disabled={queue.length === 0 || locked}
        title="Run every signed, unexecuted build decision with the LLM"
        onclick={executeQueue}
      >{agentRunning ? 'EXECUTING' : `EXECUTE ${queue.length}`}</button>
      <button
        type="button"
        class="ghost"
        disabled={!canRun || locked}
        title={runHint}
        onclick={run}
      >Run cmd</button>
      <button
        type="button"
        class="ghost"
        disabled={!canSubmit || locked}
        title="Submit this decision's script over SSH"
        onclick={submit}
      >Submit</button>
      <button
        type="button"
        class="ghost build"
        disabled={locked}
        title="Run the build agent under a signed decision (writes code/, data/, plots/)"
        onclick={() => (buildOpen = true)}
      ><span class="spark" aria-hidden="true">✦</span> Build…</button>
    </header>

    {#if actionError}
      <div class="banner error" role="alert">{actionError}</div>
    {:else if notice}
      <div class="banner ok" role="status">{notice}</div>
    {/if}

    {#if decisionsError}
      <p class="empty error">{decisionsError}</p>
    {:else if all.length === 0}
      <p class="empty">
        Nothing proposed yet. Write a surprise or a decision below, add it, then sign it.
      </p>
    {:else}
      <div class="tables">
        {#each groups as group (group.key)}
          <section class="group">
            <header class="group-head">
              <h4>{group.title}</h4>
              <span class="group-hint">{group.hint}</span>
              <span class="count">{group.rows.length}</span>
            </header>

            {#if group.rows.length === 0}
              <p class="empty small">No {group.title.toLowerCase()} yet.</p>
            {:else}
              <div class="table-wrap">
                <table>
                  <thead>
                    <tr>
                      <th>ID</th>
                      <th>Timestamp</th>
                      <th>Entry</th>
                      <th>Status</th>
                      <th>Signature</th>
                      <th>Exec</th>
                      <th>Actions</th>
                    </tr>
                  </thead>
                  <tbody>
                    {#each group.rows as item (item.id ?? item.line)}
                      <tr class:selected={selectedId === item.id} data-decision={item.id}>
                        <td class="mono">
                          <button
                            type="button"
                            class="pick"
                            class:active={selectedId === item.id}
                            title={item.id ?? 'no id'}
                            onclick={() => (selectedId = item.id)}
                          >{short(item.id)}</button>
                        </td>
                        <td class="mono">{item.timestamp ?? '—'}</td>
                        <td class="entry"><button type="button" class="what" title="Open this decision" onclick={() => (viewingId = item.id)}>{item.what ?? item.action ?? item.heading}</button></td>
                        <td>
                          <span
                            class="status"
                            class:signed={item.status === 'SIGNED'}
                            class:proposed={item.status === 'PROPOSED'}
                            class:rejected={item.status === 'REJECTED'}
                            class:postponed={item.status === 'POSTPONED'}
                            class:deferred={item.status === 'DEFERRED'}
                          >
                            {item.status}
                          </span>
                          {#if item.verified}
                            <span class="tick" title="signature verified">✓</span>
                          {/if}
                          {#if isExecuted(item)}
                            <span class="executed" title="executed by the build agent">executed</span>
                          {/if}
                          {#if item.historyCount > 1}
                            <span class="history" title="append-only transitions">{item.historyCount}</span>
                          {/if}
                        </td>
                        <td class="mono">{short(item.signature)}</td>
                        <td class="exec">
                          <button
                            type="button"
                            class="history-btn"
                            class:active={expandedId === item.id}
                            title="Post-execute entries"
                            onclick={() => toggleHistory(item.id)}
                          >
                            {#if executionsFor(item.id).length > 0}
                              {executionsFor(item.id).length} update{executionsFor(item.id).length === 1 ? '' : 's'}
                            {:else if isQueued(item)}
                              queued
                            {:else}
                              —
                            {/if}
                          </button>
                        </td>
                        <td class="actions">
                          {#each group.actions as action (action.status)}
                            <button
                              type="button"
                              disabled={actionDisabled(item, action.status)}
                              title="{action.label} {item.id ?? ''}"
                              onclick={() => act(item, action.status)}
                            >{action.label}</button>
                          {/each}
                          {#if canEdit(item)}
                            <button
                              type="button"
                              class="edit"
                              disabled={locked || busy === item.id}
                              title={item.signature
                                ? 'Edit this decision; its signature is cleared and it must be signed again'
                                : 'Edit this proposal'}
                              onclick={() => startEdit(item)}
                            >Edit</button>
                          {/if}
                          {#if canDelete(item)}
                            <button
                              type="button"
                              class="delete"
                              class:confirm={pendingDelete === item.id}
                              disabled={locked}
                              title={pendingDelete === item.id
                                ? 'Click again to delete this unsigned proposal'
                                : 'Delete this unsigned proposal; signed or executed entries are protected'}
                              onclick={() => void removeEntry(item)}
                            >{pendingDelete === item.id ? 'Confirm' : 'Delete'}</button>
                          {/if}
                        </td>
                      </tr>
                      {#if expandedId === item.id}
                        <tr class="exec-row">
                          <td colspan="7">
                            <ExecutionList entries={executionsFor(item.id)} chapterId={chapter.id} />
                          </td>
                        </tr>
                      {/if}
                      {#if editingId === item.id}
                        <tr class="edit-row">
                          <td colspan="7">
                            <div class="edit-form">
                              <label>
                                <span>What</span>
                                <input
                                  type="text"
                                  bind:value={editText}
                                  placeholder="One line: the choice, shown in the list"
                                  spellcheck="false"
                                />
                              </label>
                              <label>
                                <span>Why</span>
                                <textarea
                                  rows="4"
                                  bind:value={editWhy}
                                  placeholder="The reasoning, shown when the row is opened"
                                  spellcheck="false"
                                ></textarea>
                              </label>
                              <label>
                                <span>Action (what the agent runs)</span>
                                <input type="text" bind:value={editAction} placeholder="Defaults to What" spellcheck="false" />
                              </label>
                              <label>
                                <span>Parameters</span>
                                <input type="text" bind:value={editParametersText} placeholder={'{}'} spellcheck="false" />
                              </label>
                              <p class="edit-hint">
                                {#if editWasSigned}
                                  This decision is signed. Saving clears the signature, so it must be
                                  signed again.
                                {:else}
                                  Saving replaces the block; the id stays the same.
                                {/if}
                              </p>
                              <div class="edit-actions">
                                <button type="button" onclick={cancelEdit}>Cancel</button>
                                <button
                                  type="button"
                                  class="save"
                                  disabled={busy === item.id || editAction.trim().length === 0}
                                  onclick={() => void saveEdit(item)}
                                >{busy === item.id ? 'Saving…' : 'Save'}</button>
                              </div>
                            </div>
                          </td>
                        </tr>
                      {/if}
                    {/each}
                  </tbody>
                </table>
              </div>
            {/if}
          </section>
        {/each}
      </div>
    {/if}
  </section>

  <div class="compose-bar">
    {#if composeError}
      <span class="error-text">{composeError}</span>
    {:else if composeNotice}
      <span class="ok-text">{composeNotice}</span>
    {:else}
      <span class="hint">Proposals stay unsigned until you sign them.</span>
    {/if}
    <span class="spacer"></span>
    <button
      type="button"
      class="ghost"
      disabled={appendLocked}
      title="Read the append-only log"
      onclick={() => (logOpen = true)}
    >Log</button>
    <button
      type="button"
      class="ghost"
      disabled={appendLocked}
      title="Propose an unexpected observation"
      onclick={() => {
        composeKind = 'surprise'
        entryText = ''
        composeError = null
        composerOpen = true
      }}
    >New surprise</button>
    <button
      type="button"
      class="primary"
      disabled={appendLocked}
      title="Propose a decision in the editor"
      onclick={() => {
        composeKind = 'decision'
        entryText = ''
        composeError = null
        composerOpen = true
      }}
    >New decision</button>
  </div>
</div>

<AgentPanel bind:open={buildOpen} />

<AgentConsole
  bind:open={agentOpen}
  {chapter}
  run={agentRun}
  starting={agentStarting}
  sending={agentSending}
  oncancel={() => void cancelAgent()}
  onsend={sendAgentMessage}
/>

{#if viewingId}
  {@const viewed = all.find((item) => item.id === viewingId)}
  {#if viewed}
    <div
      class="log-backdrop"
      role="presentation"
      onclick={(event) => {
        if (event.target === event.currentTarget) viewingId = null
      }}
    >
      <div class="log-dialog viewer" role="dialog" aria-modal="true" aria-label="Decision">
        <header>
          <h2>Decision {short(viewed.id)}</h2>
          <span class="status-badge">{viewed.status}</span>
          {#if viewed.verified}<span class="tick" title="signature verified">✓</span>{/if}
          <span class="spacer"></span>
          <button type="button" class="ghost" onclick={() => (viewingId = null)}>✕</button>
        </header>
        <div class="viewer-body">
          <h3>What</h3>
          <p>{viewed.what ?? viewed.action ?? '—'}</p>
          <h3>Why</h3>
          <p class="why">{viewed.why ?? '—'}</p>
          <h3>Runs</h3>
          <p class="mono">{viewed.action ?? '—'}</p>
          <p class="mono muted">parameters: {viewed.parameters ?? '{}'}</p>
          <h3>Signature</h3>
          <p class="mono muted">
            {viewed.signature ? `${short(viewed.signature, 16)} · ${viewed.signedBy ?? 'unknown'} · ${viewed.signedAt ?? ''}` : 'unsigned'}
          </p>
          <p class="mono muted">{viewed.historyCount} block{viewed.historyCount === 1 ? '' : 's'} in the log</p>
        </div>
      </div>
    </div>
  {/if}
{/if}

<DecisionComposer
  bind:open={composerOpen}
  initialKind={composeKind}
  initialWhat={entryText}
  initialWhy={''}
  initialAction={''}
  initialParameters={'{}'}
  busy={composing}
  error={composeError}
  onadd={(kind, what, why, action, parameters) => void add(kind, what, why, action, parameters)}
/>

{#if logOpen}
  <div
    class="log-backdrop"
    role="presentation"
    onclick={(event) => {
      if (event.target === event.currentTarget) logOpen = false
    }}
  >
    <div class="log-dialog" role="dialog" aria-modal="true" aria-label="Decision log">
      <header>
        <h2>Log</h2>
        <span class="badge">append-only</span>
        <span class="spacer"></span>
        {#if entry?.file}
          <span class="meta">{entry.file.bytes} B</span>
        {/if}
        <button type="button" class="ghost" onclick={() => (logOpen = false)}>✕</button>
      </header>
      <div class="log-body" bind:this={logBody}>
        {#if entry?.status === 'ready' && entry.file}
          <QmdPreview text={entry.file.text} chapterId={chapter.id} />
        {:else if entry?.status === 'error'}
          <p class="empty error">{entry.error}</p>
        {:else}
          <p class="empty">Loading decisions.qmd…</p>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .decisions-stage {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .entries {
    flex: 1 1 46%;
    min-height: 0;
    display: flex;
    flex-direction: column;
    border-bottom: 1px solid var(--border);
  }

  .entries.expanded {
    flex: 1 1 70%;
  }

  .tables {
    overflow: auto;
    min-height: 0;
  }

  .group {
    border-bottom: 1px solid var(--border);
  }

  .group:last-child {
    border-bottom: none;
  }

  .group-head {
    display: flex;
    align-items: baseline;
    gap: 0.5rem;
    padding: 0.35rem 0.7rem 0.2rem;
    background: var(--panel);
    position: sticky;
    top: 0;
    z-index: 1;
  }

  .group-head h4 {
    margin: 0;
    font-size: 0.72rem;
    font-weight: 650;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--text);
  }

  .group-hint {
    font-size: 0.66rem;
    color: var(--muted);
  }

  .panel-head {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.5rem;
    padding: 0.3rem 0.7rem;
    background: var(--panel-alt);
    border-bottom: 1px solid var(--border);
    flex: none;
  }

  .panel-head h3 {
    margin: 0;
    font-size: 0.72rem;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .count,
  .badge {
    font-size: 0.66rem;
    color: var(--muted);
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    padding: 0 0.4rem;
    font-variant-numeric: tabular-nums;
  }

  .badge {
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .hint {
    font-size: 0.7rem;
    color: var(--muted);
  }

  .spacer {
    flex: 1;
  }

  .meta {
    font-size: 0.7rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .execute {
    font: inherit;
    font-size: 0.72rem;
    font-weight: 700;
    letter-spacing: 0.06em;
    color: #fff;
    background: var(--ok);
    border: 1px solid var(--ok);
    border-radius: 5px;
    padding: 0.16rem 0.7rem;
    cursor: pointer;
  }

  .execute:disabled {
    background: var(--panel);
    border-color: var(--border-strong);
    color: var(--muted);
    cursor: default;
    font-weight: 600;
  }

  .ghost {
    font: inherit;
    font-size: 0.72rem;
    color: var(--text);
    background: none;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.14rem 0.55rem;
    cursor: pointer;
  }

  .ghost:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .spark {
    color: var(--accent);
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

  .banner.error {
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 10%, var(--panel));
  }

  .table-wrap {
    overflow: auto;
    min-height: 0;
  }

  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.76rem;
  }

  th,
  td {
    text-align: left;
    padding: 0.28rem 0.7rem;
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
  }

  th {
    position: sticky;
    top: 0;
    background: var(--panel);
    font-weight: 600;
    font-size: 0.7rem;
    color: var(--muted);
  }

  tr.selected td {
    background: var(--selected);
  }

  td.entry {
    white-space: normal;
    min-width: 14rem;
  }

  .mono {
    font-family: var(--mono);
    font-size: 0.72rem;
    color: var(--muted);
  }

  .pick {
    font: inherit;
    font-family: var(--mono);
    font-size: 0.72rem;
    color: var(--muted);
    background: none;
    border: 1px solid transparent;
    border-radius: 4px;
    padding: 0.05rem 0.3rem;
    cursor: pointer;
  }

  .pick:hover {
    background: var(--hover);
  }

  .pick.active {
    color: var(--text);
    border-color: var(--border-strong);
    background: var(--panel);
  }

  .status {
    font-size: 0.68rem;
    letter-spacing: 0.04em;
    padding: 0.05rem 0.4rem;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    color: var(--muted);
  }

  .status.signed {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 45%, var(--border));
    background: color-mix(in srgb, var(--ok) 10%, transparent);
  }

  .status.proposed {
    color: var(--muted);
    border-style: dashed;
  }

  .status.rejected {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 45%, var(--border));
    background: color-mix(in srgb, var(--danger) 10%, transparent);
  }

  .status.postponed,
  .status.deferred {
    color: var(--accent-2);
    border-color: color-mix(in srgb, var(--accent-2) 45%, var(--border));
    background: color-mix(in srgb, var(--accent-2) 10%, transparent);
  }

  .executed {
    font-size: 0.6rem;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--accent);
    border: 1px solid color-mix(in srgb, var(--accent) 40%, var(--border));
    border-radius: 999px;
    padding: 0 0.3rem;
    margin-left: 0.25rem;
  }

  .tick {
    color: var(--ok);
    font-size: 0.7rem;
    margin-left: 0.2rem;
  }

  .history {
    font-size: 0.62rem;
    color: var(--muted);
    border: 1px solid var(--border);
    border-radius: 999px;
    padding: 0 0.28rem;
    margin-left: 0.25rem;
  }

  .actions {
    display: flex;
    gap: 0.25rem;
  }

  .actions button {
    font: inherit;
    font-size: 0.68rem;
    padding: 0.1rem 0.4rem;
    border-radius: 4px;
    border: 1px solid var(--border-strong);
    background: var(--panel);
    color: var(--text);
    cursor: pointer;
  }

  .actions button:hover:not(:disabled) {
    background: var(--hover);
  }

  .actions button:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .actions button.delete {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 35%, var(--border-strong));
  }

  .actions button.delete.confirm {
    color: #fff;
    background: var(--danger);
    border-color: var(--danger);
  }

  .exec {
    vertical-align: top;
  }

  .history-btn {
    font: inherit;
    font-family: var(--mono);
    font-size: 0.66rem;
    color: var(--muted);
    background: none;
    border: 1px solid transparent;
    border-radius: 4px;
    padding: 0.08rem 0.35rem;
    cursor: pointer;
  }

  .history-btn:hover {
    background: var(--hover);
    color: var(--text);
  }

  .history-btn.active {
    color: var(--text);
    border-color: var(--border-strong);
    background: var(--panel);
  }

  .exec-row td {
    padding: 0;
    background: var(--panel-alt);
    border-bottom: 1px solid var(--border-strong);
    white-space: normal;
  }

  textarea {
    font-family: var(--mono);
    font-size: 0.76rem;
    line-height: 1.5;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    padding: 0.4rem 0.55rem;
    resize: vertical;
    min-height: 2.9rem;
    max-height: 7rem;
  }

  textarea:focus {
    outline: 2px solid var(--accent);
    outline-offset: 0;
  }

  .error-text {
    font-size: 0.72rem;
    color: var(--danger);
  }

  .ok-text {
    font-size: 0.72rem;
    color: var(--ok);
  }

  .log-body {
    flex: 1;
    min-height: 0;
  }

  .empty {
    margin: 0;
    padding: 0.7rem;
    font-size: 0.8rem;
    color: var(--muted);
  }

  .empty.small {
    padding: 0.45rem 0.7rem;
    font-size: 0.74rem;
  }

  .empty.error {
    color: var(--danger);
  }

  .edit-row td {
    background: var(--panel-alt);
    border-bottom: 1px solid var(--border);
  }

  .edit-form {
    display: grid;
    gap: 0.5rem;
    padding: 0.75rem 0.9rem;
  }

  .edit-form label {
    display: grid;
    gap: 0.25rem;
    font-size: 0.76rem;
    color: var(--muted);
  }

  .edit-form input,
  .edit-form textarea {
    font: inherit;
    font-size: 0.82rem;
    color: var(--text);
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.35rem 0.5rem;
  }

  .edit-form textarea {
    resize: vertical;
    min-height: 4.5rem;
  }

  .edit-hint {
    margin: 0;
    font-size: 0.74rem;
    color: var(--muted);
  }

  .edit-actions {
    display: flex;
    gap: 0.4rem;
    justify-content: flex-end;
  }

  .edit-actions .save {
    background: var(--selected);
    border-color: var(--border-strong);
    color: var(--text);
  }

  .compose-bar {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.45rem 0.6rem;
    border-top: 1px solid var(--border);
    background: var(--panel-alt);
  }

  .compose-bar .hint {
    font-size: 0.76rem;
    color: var(--muted);
  }

  .log-backdrop {
    position: fixed;
    inset: 0;
    z-index: 40;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 4vh 5vw;
    background: color-mix(in srgb, var(--bg, #000) 55%, transparent);
  }

  .log-dialog {
    display: flex;
    flex-direction: column;
    width: min(900px, 100%);
    max-height: 84vh;
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 10px;
    overflow: hidden;
  }

  .log-dialog header {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.55rem 0.7rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel-alt);
  }

  .log-dialog header h2 {
    margin: 0;
    font-size: 0.88rem;
    font-weight: 600;
  }

  .log-dialog .log-body {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
</style>
