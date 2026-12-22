<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
  import { agentChat, agentRunView, cancelAgentRun, completeDecision, decide, deleteEntry, editDecision, jobSetHost, jobStatus, listDecisions, listExecutions, proposeEntry, runDecision, startAgentQueue, submitJob, type AgentRunView, type ChapterEntry, type Decision, type ExecutionEntry, type ValuePair } from '../api'
  import { activity } from '../activity.svelte'
  import { billboard } from '../billboard.svelte'
  import { scratchDraft } from '../scratchDraft.svelte'
  import { study } from '../study.svelte'
  import { docs } from '../docs.svelte'
  import { describeError } from '../errors'
  import { panels } from '../panels.svelte'
  import { promote } from '../promote.svelte'
  import AgentConsole from './AgentConsole.svelte'
  import DecisionComposer from './DecisionComposer.svelte'
  import ParameterLedger from './ParameterLedger.svelte'
  import AgentPanel from './AgentPanel.svelte'
  import ExecutionList from './ExecutionList.svelte'
  import QmdPreview from './QmdPreview.svelte'
  import ScanBanner from './ScanBanner.svelte'

  let { chapter }: { chapter: ChapterEntry } = $props()

  let stageWidth = $state(0)
  let rootRem = $state(16)
  $effect(() => {
    const readRootRem = () => {
      const size = parseFloat(getComputedStyle(document.documentElement).fontSize)
      rootRem = Number.isFinite(size) && size > 0 ? size : 16
    }
    readRootRem()
    const observer = new MutationObserver(readRootRem)
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ['style'] })
    return () => observer.disconnect()
  })
  // Below ~56rem the five-column table cannot keep every action reachable;
  // switch to a stacked row layout driven by the available panel width, not
  // the viewport alone (the sidebar changes the stage width too).
  let compact = $derived(stageWidth > 0 && stageWidth < rootRem * 56)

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
  /** Non-null while the editor popup is editing that decision. */
  let editingId = $state<string | null>(null)
  let composerWhat = $state('')
  let composerWhy = $state('')
  let composerDetails = $state('')
  let composerValues = $state<ValuePair[]>([])
  let composerAction = $state('')
  let composerParameters = $state('{}')
  let composerSigned = $state(false)
  let busy = $state<string | null>(null)
  let poking = $state<string | null>(null)
  let hostTarget = $state<Decision | null>(null)
  let hostValue = $state('')
  let savingHost = $state(false)
  let agentOpen = $state(false)
  let agentRun = $state<AgentRunView | null>(null)
  let agentStarting = $state(false)
  let agentSending = $state(false)
  let actionError = $state<string | null>(null)
  let notice = $state<string | null>(null)
  let logBody = $state<HTMLDivElement>()

  let composeKind = $state<Kind>('decision')
  let composing = $state(false)
  let composeError = $state<string | null>(null)
  let composeNotice = $state<string | null>(null)
  let composerOpen = $state(false)
  let logOpen = $state(false)
  let buildOpen = $state(false)
  // The graph mounts only while it is shown, so it refetches on every switch.
  let viewMode = $state<'table' | 'ledger'>('table')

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

  // Postponed entries leave the timeline for their own bottom section, so they
  // cannot hide between older rows. Signing or rejecting one moves it back into
  // Decisions at the time of that decision.
  let groups = $derived(
    [
      {
        key: 'surprise' as const,
        title: 'Surprises',
        hint: 'unexpected observations',
        rows: all.filter(
          (item) => item.kind === 'surprise' && item.status !== 'POSTPONED',
        ),
        actions: SURPRISE_ACTIONS,
      },
      {
        key: 'decision' as const,
        title: 'Decisions',
        hint: 'choices and their authorisation',
        rows: all.filter(
          (item) => item.kind === 'decision' && item.status !== 'POSTPONED',
        ),
        actions: DECISION_ACTIONS,
      },
      {
        key: 'backlog' as const,
        title: 'Backlog',
        hint: 'postponed, waiting for a decision',
        rows: all.filter((item) => item.status === 'POSTPONED'),
        actions: DECISION_ACTIONS,
      },
    ].filter((group) => group.key !== 'backlog' || group.rows.length > 0),
  )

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
    const action = (item.action ?? '').trim()
    if (action === 'sign_card' || action === 'retire_card') return false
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

  /** A completion record written by the explicit Mark completed action. */
  function isCompleted(item: Decision): boolean {
    return executionsFor(item.id).some((entry) => entry.kind === 'completed')
  }

  function isExecuted(item: Decision): boolean {
    return executionsFor(item.id).some(
      (entry) =>
        (entry.kind === 'agent' && entry.status === 'ok') ||
        entry.kind === 'job' ||
        entry.kind === 'completed',
    )
  }

  /** The latest `### Job` record, or null. */
  function latestJob(item: Decision): ExecutionEntry | null {
    const jobs = executionsFor(item.id).filter((entry) => entry.kind === 'job')
    return jobs.length > 0 ? jobs[jobs.length - 1] : null
  }

  /** A job's Slurm state, as the panel names it. */
  function jobLabel(state: string): string {
    switch (state) {
      case 'pending':
        return 'SQUEUED'
      case 'running':
        return 'RUNNING'
      case 'completed':
        return 'EXECUTED'
      case 'failed':
        return 'FAILED'
      default:
        return 'UNKNOWN'
    }
  }

  /** A submitted job with no usable ssh host: Poke cannot ask the cluster. */
  function needsHost(item: Decision): boolean {
    const job = latestJob(item)
    if (!job) return false
    const host = job.host?.trim() ?? ''
    return host === '' || host === 'unknown'
  }

  function jobClass(state: string): string {
    switch (state) {
      case 'pending':
        return 'job-pending'
      case 'running':
        return 'job-running'
      case 'completed':
        return 'job-done'
      case 'failed':
        return 'job-failed'
      default:
        return ''
    }
  }

  /** The most recent agent run for an id, or null. */
  function latestAgentExecution(id: string | null): ExecutionEntry | null {
    if (!id) return null
    const runs = executions.filter(
      (entry) => entry.decisionId === id && entry.kind === 'agent',
    )
    return runs.length > 0 ? runs[runs.length - 1] : null
  }

  /**
   * A run was attempted and did not succeed. Such a decision must not put
   * itself back in the queue: a failure that retries on its own is invisible
   * work. Retry is explicit, and re-signing the decision counts as a fresh
   * attempt because its timestamp moves past the failed run's.
   */
  function isFailed(item: Decision): boolean {
    if (isExecuted(item)) return false
    const latest = latestAgentExecution(item.id)
    if (!latest || latest.status === 'ok' || latest.status === 'cancelled') {
      return false
    }
    if (!item.timestamp) return true
    return item.timestamp <= latest.timestamp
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
  function isMandateDecision(item: Decision): boolean {
    const action = (item.action ?? '').trim()
    return action === 'sign_card' || action === 'retire_card'
  }

  function canEdit(item: Decision): boolean {
    if (!item.id || locked) return false
    if (isMandateDecision(item)) return false
    if (executionsFor(item.id).length > 0) return false
    return !activity.isRunning('decisions')
  }

  function startEdit(item: Decision): void {
    if (!canEdit(item) || !item.id) return
    editingId = item.id
    composeKind = item.kind
    composerWhat = item.what ?? item.action ?? ''
    composerWhy = item.why ?? ''
    composerDetails = item.details ?? ''
    composerValues = item.values.map((pair) => ({ ...pair }))
    composerAction = item.action ?? ''
    composerParameters = item.parameters ?? '{}'
    composerSigned = item.signature !== null || item.status === 'SIGNED'
    composeError = null
    composerOpen = true
  }

  /** New decisions are drafted in the ScratchPad, never signed here. */
  function startDraft(): void {
    scratchDraft.request()
    study.setStage('scratchpad')
  }

  function startCompose(kind: Kind): void {
    editingId = null
    composeKind = kind
    composerWhat = ''
    composerWhy = ''
    composerDetails = ''
    composerValues = []
    composerAction = ''
    composerParameters = '{}'
    composerSigned = false
    composeError = null
    composerOpen = true
  }

  function cancelEdit(): void {
    editingId = null
    composerOpen = false
    composerSigned = false
  }

  async function saveEdit(
    id: string,
    what: string,
    why: string,
    details: string,
    values: ValuePair[],
    action: string,
    parameters: string,
  ): Promise<void> {
    if (locked) return
    const target = chapter
    const wasSigned = composerSigned
    busy = id
    actionError = null
    notice = null
    composing = true
    try {
      await editDecision(target.path, id, action, parameters, what, why, details, values)
      if (chapter.path !== target.path) return
      cancelEdit()
      await reloadLog()
      notice = wasSigned
        ? `Edited ${short(id)} — its signature was cleared; sign it again.`
        : `Edited proposal ${short(id)}.`
    } catch (cause) {
      if (chapter.path === target.path) composeError = describeError(cause)
    } finally {
      composing = false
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
    const job = latestJob(item)
    // A waiting job keeps the queue alive: Execute checks the job instead of
    // running the agent again, so the button is never dead while a job waits.
    const jobWaiting = job !== null && (job.status === 'pending' || job.status === 'running')
    return (
      item.kind === 'decision' &&
      item.status === 'SIGNED' &&
      item.verified &&
      (isBuildDecision(item) || jobWaiting) &&
      (!isExecuted(item) || jobWaiting) &&
      !isFailed(item)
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

  onMount(() => {
    const pending = billboard.takeNotice()
    if (pending) notice = pending
  })

  // A BillBoard proposal link lands on the exact Decision row in this panel.
  $effect(() => {
    const nonce = billboard.focusNonce
    const id = billboard.focusDecisionId
    if (!nonce || !id) return
    let cancelled = false
    void (async () => {
      await tick()
      if (cancelled) return
      if (!all.some((item) => item.id === id)) await refresh()
      if (cancelled) return
      if (!all.some((item) => item.id === id)) return
      selectedId = id
      await tick()
      if (cancelled) return
      const rows = [...document.querySelectorAll<HTMLElement>('tr[data-decision]')]
      const row = rows.find((element) => element.dataset.decision === id)
      row?.scrollIntoView({ block: 'center', behavior: 'smooth' })
      if (billboard.focusDecisionId === id) billboard.focusDecisionId = null
    })()
    return () => {
      cancelled = true
    }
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
      editingId = null
      composerWhat = draft
      composerWhy = ''
      composerDetails = ''
      composerValues = []
      composerAction = ''
      composerParameters = '{}'
      composerSigned = false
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

  function signCardTitle(item: Decision): string | null {
    try {
      const parsed = JSON.parse(item.parameters ?? '{}')
      return typeof parsed?.card === 'string' && parsed.card.trim()
        ? parsed.card.trim()
        : null
    } catch {
      return null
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
      if (status === 'SIGNED' && decision.action === 'sign_card') {
        const title = signCardTitle(decision)
        if (title) {
          // A conflicted card must not be signed: write the prefilled
          // resolution draft into ScratchPad instead of signing.
          const report = await billboard.checkSign(chapter.path, title)
          if (!report) {
            actionError = 'A conflict scan is already running.'
            return
          }
          if (!report.clean) {
            billboard.openConflictDraft(report)
            return
          }
        }
      }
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

  $effect(() => {
    if (panels.take('decisions')) openAgentConsole()
  })

  async function startQueue(ids: string[]): Promise<void> {
    if (locked || agentStarting || ids.length === 0) return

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

  async function executeQueue(): Promise<void> {
    if (locked || agentStarting) return
    await startQueue(
      queue.map((item) => item.id).filter((id): id is string => Boolean(id)),
    )
  }

  /** Run one decision again after a failed attempt. */
  async function markCompleted(item: Decision): Promise<void> {
    if (!item.id || locked) return
    busy = item.id
    actionError = null
    notice = null
    try {
      await completeDecision(chapter.path, item.id, '')
      await reloadLog()
      notice = `Marked ${short(item.id)} completed; the decision stays signed.`
    } catch (cause) {
      actionError = describeError(cause)
    } finally {
      busy = null
    }
  }

  async function retry(item: Decision): Promise<void> {
    if (!item.id || locked || agentStarting) return
    await startQueue([item.id])
  }

  async function saveHost(): Promise<void> {
    if (!hostTarget?.id || savingHost) return
    const target = chapter
    const id = hostTarget.id
    const host = hostValue.trim()
    if (!host) {
      actionError = 'Write the ssh host first, e.g. prod.'
      return
    }
    savingHost = true
    actionError = null
    try {
      await jobSetHost(target.path, id, host)
      if (chapter.path !== target.path) return
      hostTarget = null
      await reloadLog()
      notice = `Host set to ${host} — Poke can ask the cluster now.`
    } catch (cause) {
      if (chapter.path === target.path) actionError = describeError(cause)
    } finally {
      savingHost = false
    }
  }

  /** Ask the cluster for a submitted job's state; the only post-submit call. */
  async function poke(item: Decision): Promise<void> {
    if (!item.id || locked || poking === item.id) return
    const target = chapter
    const id = item.id
    poking = id
    actionError = null
    notice = null
    try {
      const state = await jobStatus(target.path, id)
      if (chapter.path !== target.path) return
      await reloadLog()
      notice = `Job ${state.jobId} on ${state.host}: ${state.state}`
    } catch (cause) {
      if (chapter.path === target.path) actionError = describeError(cause)
    } finally {
      poking = null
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
    details: string,
    values: ValuePair[],
    action: string,
    parameters: string,
  ): Promise<void> {
    if (!what.trim() || appendLocked) return

    composing = true
    composeError = null
    composeNotice = null
    try {
      const decision = await proposeEntry(
        chapter.path,
        kind,
        what,
        why,
        action,
        parameters,
        details,
        values,
      )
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

<div class="decisions-stage" class:compact bind:clientWidth={stageWidth}>
  <section class="entries" class:expanded={expandedId !== null}>
    <header class="panel-head">
      <h3>Decisions</h3>
      <span class="count">{all.length}</span>
      <span class="spacer"></span>
      <span class="hint">{queueHint}</span>
      <span class="graph-toggle">
        <button
          type="button"
          data-mode="table"
          class:active={viewMode === 'table'}
          title="One row per decision"
          onclick={() => (viewMode = 'table')}
        >Table</button>
        <button
          type="button"
          data-mode="ledger"
          class:active={viewMode === 'ledger'}
          title="Every parameter, its current value and its history"
          onclick={() => (viewMode = 'ledger')}
        >Ledger</button>
      </span>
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
        title="Run the signed build decisions and check the jobs that are still queued or running"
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

    <ScanBanner />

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
    {:else if viewMode === 'ledger'}
      <ParameterLedger chapterPath={chapter.path} onopen={(id) => (viewingId = id)} />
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
                      <th title="set when the decision is signed, rejected or deferred">Decision time</th>
                      <th>What</th>
                      <th>Status</th>
                      <th>Exec</th>
                      <th>Actions</th>
                    </tr>
                  </thead>
                  <tbody>
                    {#each group.rows as item (item.id ?? item.line)}
                      <!-- The row is the selection surface for Run cmd / Submit.
                           Every real control inside it is a button, so a click
                           here only catches the background and the What text. -->
                      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
                      <!-- svelte-ignore a11y_click_events_have_key_events -->
                      <tr
                        class:selected={selectedId === item.id}
                        data-decision={item.id}
                        tabindex="0"
                        onclick={() => (selectedId = item.id)}
                        onkeydown={(event) => {
                          if (event.key !== 'Enter' && event.key !== ' ') return
                          event.preventDefault()
                          selectedId = item.id
                        }}
                      >
                        <td class="mono">{item.timestamp ?? '—'}</td>
                        <td class="entry"><button type="button" class="what" title="Open this decision" onclick={() => (viewingId = item.id)}>{item.what ?? item.action ?? item.heading}</button></td>
                        <td>
                          {#if latestJob(item)}
                            {@const job = latestJob(item)}
                            <span
                              class="status {jobClass(job?.status ?? '')}"
                              title="the job's last known Slurm state"
                            >{jobLabel(job?.status ?? '')}</span>
                          {:else}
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
                            {#if isCompleted(item)}
                              <span class="completed" title="marked completed; the decision stays signed">completed</span>
                            {:else if isExecuted(item)}
                              <span class="executed" title="executed by the build agent">executed</span>
                            {/if}
                          {/if}
                          {#if item.verified}
                            <span class="tick" title="signature verified">✓</span>
                          {/if}
                          {#if isFailed(item)}
                            <span class="failed" title="the last run did not succeed">failed</span>
                          {/if}
                          {#if item.historyCount > 1}
                            <span class="history" title="append-only transitions">{item.historyCount}</span>
                          {/if}
                        </td>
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
                          {#if item.status === 'SIGNED' && !isCompleted(item)}
                            <button
                              type="button"
                              class="complete"
                              disabled={locked || busy === item.id}
                              title="Record that this decision's work is done; the decision stays signed"
                              onclick={() => void markCompleted(item)}
                            >{busy === item.id ? 'Completing…' : 'Complete'}</button>
                          {/if}
                          {#if isFailed(item)}
                            <button
                              type="button"
                              class="retry"
                              disabled={locked || agentStarting}
                              title="Run this decision again; it stays out of the queue until you retry it"
                              onclick={() => void retry(item)}
                            >Retry</button>
                          {/if}
                          {#if latestJob(item)}
                            <button
                              type="button"
                              class="poke"
                              disabled={locked || poking === item.id}
                              title="Ask the cluster for this job's current state; nothing polls on its own"
                              onclick={() => void poke(item)}
                            >{poking === item.id ? 'Poking…' : 'Poke'}</button>
                          {/if}
                          {#if needsHost(item)}
                            <button
                              type="button"
                              class="host"
                              disabled={locked || savingHost}
                              title="Record the ssh host for this job so Poke can ask the cluster"
                              onclick={() => {
                                hostTarget = item
                                hostValue = ''
                              }}
                            >Set host</button>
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
                          <td colspan="5">
                            <ExecutionList entries={executionsFor(item.id)} chapterId={chapter.id} />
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
      onclick={() => startCompose('surprise')}
    >New surprise</button>
    <button
      type="button"
      class="primary"
      disabled={appendLocked}
      title="Propose a decision in the editor"
      onclick={() => startDraft()}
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

{#if hostTarget}
  <div
    class="log-backdrop"
    role="presentation"
    onclick={(event) => {
      if (event.target === event.currentTarget) hostTarget = null
    }}
  >
    <div class="log-dialog host-dialog" role="dialog" aria-modal="true" aria-label="Set the job host">
      <header>
        <h2>Set the job host</h2>
        <span class="spacer"></span>
        <button type="button" class="ghost" onclick={() => (hostTarget = null)}>✕</button>
      </header>
      <p class="hint">
        Job {latestJob(hostTarget)?.jobId ?? ''} has no ssh host in its record.
        Give the host that can run <code>squeue</code>, for example
        <code>prod</code>.
      </p>
      <input
        type="text"
        bind:value={hostValue}
        placeholder="prod"
        spellcheck="false"
        aria-label="ssh host"
      />
      <div class="host-actions">
        <button type="button" class="ghost" onclick={() => (hostTarget = null)}>Cancel</button>
        <button
          type="button"
          class="primary"
          disabled={savingHost || !hostValue.trim()}
          onclick={() => void saveHost()}
        >{savingHost ? 'Saving…' : 'Save'}</button>
      </div>
    </div>
  </div>
{/if}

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
          {#if viewed.details}
            <h3>Details</h3>
            <p class="why">{viewed.details}</p>
          {/if}
          <h3>Outcome</h3>
          <p class="why">{viewed.outcome ?? '—'}</p>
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
  initialWhat={composerWhat}
  initialWhy={composerWhy}
  initialDetails={composerDetails}
  initialValues={composerValues}
  initialAction={composerAction}
  initialParameters={composerParameters}
  busy={composing}
  error={composeError}
  heading={editingId ? 'Edit decision' : 'Propose an entry'}
  submitLabel={editingId ? 'Save' : 'Add proposal'}
  onadd={(kind, what, why, details, values, action, parameters) => {
    if (editingId) void saveEdit(editingId, what, why, details, values, action, parameters)
    else void add(kind, what, why, details, values, action, parameters)
  }}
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

  .graph-toggle {
    display: inline-flex;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    overflow: hidden;
  }

  .graph-toggle button {
    font: inherit;
    font-size: 0.7rem;
    color: var(--muted);
    background: none;
    border: none;
    padding: 0.14rem 0.5rem;
    cursor: pointer;
  }

  .graph-toggle button:hover {
    background: var(--hover);
  }

  .graph-toggle button.active {
    color: var(--text);
    background: var(--selected);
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

  .banner.warn {
    color: var(--warn);
    background: color-mix(in srgb, var(--warn) 11%, var(--panel));
  }

  .table-wrap {
    overflow-x: auto;
    min-height: 0;
  }

  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.76rem;
    table-layout: fixed;
  }

  thead th:nth-child(1) {
    width: 11.5rem;
  }

  thead th:nth-child(3) {
    width: 11.5rem;
  }

  thead th:nth-child(4) {
    width: 6.5rem;
  }

  thead th:nth-child(5) {
    width: 16rem;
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

  tbody tr {
    cursor: default;
  }

  tbody tr:hover td {
    background: var(--hover);
  }

  tbody tr:focus-visible {
    outline: 1px solid var(--accent);
    outline-offset: -1px;
  }

  tr.selected td {
    background: var(--selected);
  }

  td.entry {
    white-space: normal;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .what {
    display: block;
    width: 100%;
    margin: 0;
    padding: 0;
    border: none;
    background: none;
    color: var(--text);
    font: inherit;
    line-height: 1.45;
    text-align: left;
    white-space: normal;
    overflow-wrap: anywhere;
    cursor: pointer;
  }

  .what:hover {
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  td:nth-child(3) {
    white-space: normal;
  }

  .mono {
    font-family: var(--mono);
    font-size: 0.72rem;
    color: var(--muted);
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

  .completed {
    font-size: 0.6rem;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--ok);
    border: 1px solid color-mix(in srgb, var(--ok) 40%, var(--border));
    border-radius: 999px;
    padding: 0 0.3rem;
    margin-left: 0.25rem;
  }

  .failed {
    font-size: 0.6rem;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--danger);
    border: 1px solid color-mix(in srgb, var(--danger) 40%, var(--border));
    border-radius: 999px;
    padding: 0 0.3rem;
    margin-left: 0.25rem;
  }

  .job {
    font-size: 0.6rem;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--muted);
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    padding: 0 0.3rem;
    margin-left: 0.25rem;
  }

  .job-pending {
    color: var(--warn);
    border-color: color-mix(in srgb, var(--warn) 40%, var(--border));
  }

  .job-running {
    color: var(--accent);
    border-color: color-mix(in srgb, var(--accent) 40%, var(--border));
  }

  .job-done {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 40%, var(--border));
  }

  .job-failed {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 40%, var(--border));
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
    flex-wrap: wrap;
    align-items: flex-start;
    gap: 0.25rem;
    white-space: normal;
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

  .actions button.retry {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 35%, var(--border-strong));
  }

  .actions button.complete {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 35%, var(--border-strong));
  }

  .actions button.poke {
    color: var(--accent);
    border-color: color-mix(in srgb, var(--accent) 35%, var(--border-strong));
  }

  .actions button.host {
    color: var(--warn);
    border-color: color-mix(in srgb, var(--warn) 35%, var(--border-strong));
  }

  .host-dialog {
    padding: 0 0.9rem 0.9rem;
  }

  .host-dialog .hint {
    margin: 0.4rem 0 0.5rem;
    font-size: 0.75rem;
    line-height: 1.45;
    color: var(--muted);
  }

  .host-dialog input {
    width: 100%;
    font: inherit;
    font-size: 0.85rem;
    color: var(--text);
    background: var(--panel-alt);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.3rem 0.45rem;
  }

  .host-actions {
    display: flex;
    justify-content: flex-end;
    gap: 0.4rem;
    margin-top: 0.7rem;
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

  /* Narrow/rotated panel: each decision becomes a self-contained block so
     Action buttons wrap into view instead of sitting off the right edge. */
  .decisions-stage.compact .table-wrap {
    overflow-x: visible;
  }

  .decisions-stage.compact table,
  .decisions-stage.compact tbody {
    display: block;
    width: 100%;
  }

  .decisions-stage.compact thead {
    display: none;
  }

  .decisions-stage.compact tbody tr[data-decision] {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    grid-template-areas:
      'time status exec'
      'what what what'
      'actions actions actions';
    align-items: center;
    gap: 0.35rem 0.6rem;
    padding: 0.55rem 0.7rem;
    border-bottom: 1px solid var(--border);
  }

  .decisions-stage.compact tbody tr[data-decision] > td {
    width: auto;
    padding: 0;
    border-bottom: none;
    white-space: normal;
    min-width: 0;
  }

  .decisions-stage.compact tbody tr[data-decision] > td:nth-child(1) {
    grid-area: time;
    white-space: nowrap;
  }

  .decisions-stage.compact tbody tr[data-decision] > td.entry {
    grid-area: what;
  }

  .decisions-stage.compact tbody tr[data-decision] > td:nth-child(3) {
    grid-area: status;
  }

  .decisions-stage.compact tbody tr[data-decision] > td.exec {
    grid-area: exec;
  }

  .decisions-stage.compact tbody tr[data-decision] > td.actions {
    grid-area: actions;
    padding-top: 0.15rem;
  }

  .decisions-stage.compact tbody tr[data-decision] > td.actions button {
    padding: 0.16rem 0.45rem;
  }

  .decisions-stage.compact .exec-row {
    display: block;
    border-bottom: 1px solid var(--border-strong);
  }

  .decisions-stage.compact .exec-row td {
    display: block;
    width: auto;
    padding: 0;
    white-space: normal;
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

  .compose-bar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.5rem;
    padding: 0.45rem 0.6rem;
    border-top: 1px solid var(--border);
    background: var(--panel-alt);
    flex: none;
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
