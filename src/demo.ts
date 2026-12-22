// Dev-only UI harness.
//
// Mounts the real `App` against a fake Tauri IPC backend built from the real
// sample study, so every state — editor, preview, save flow, decisions table,
// append-only log, plots — can be inspected in a plain browser.
//
//   npm run dev → http://localhost:1420/demo.html?chapter=chapter-01&stage=draft
//
// The fake backend answers the same commands as `src-tauri/src/commands.rs`
// with the same payload shapes (`samples/demo-index.json` and
// `samples/demo-decisions.json` are produced by the Rust examples).
//
// `demo.html` is not an input of the production build; it never ships.

import { mount } from 'svelte'
import 'katex/dist/katex.min.css'
import './app.css'
import App from './App.svelte'
import type {
  AgentRun,
  AgentRunView,
  BillboardCard,
  BillboardSection,
  BillboardView,
  CardConflictReport,
  CardMandate,
  CardProposal,
  CardProposalResult,
  CardRetireResult,
  CardRow,
  CodeConflict,
  ChatTurn,
  Decision,
  ExecutionEntry,
  InsertView,
  PlotEntry,
  PresentDeck,
  PresentRunView,
  PresentSlide,
  IndexStatus,
  ParameterEntry,
  ParameterIndex,
  ParameterValue,
  ProseConflict,
  ProvenanceReport,
  StageFile,
  StudyIndex,
  ValuePair,
} from './lib/api'
import { cardValueErrors, valueFormulaError } from './lib/cardValues'
import { docs } from './lib/docs.svelte'
import type { Stage } from './lib/stages'
import { study } from './lib/study.svelte'
import decisionsFixture from '../samples/demo-decisions.json'
import provenanceFixture from '../samples/demo-provenance.json'
import fixture from '../samples/demo-index.json'

import draft01 from '../samples/demo-study/chapter-01/draft.qmd?raw'
import instruct01 from '../samples/demo-study/chapter-01/instruct.qmd?raw'
import present01 from '../samples/demo-study/chapter-01/present.qmd?raw'
import publish01 from '../samples/demo-study/chapter-01/publish.qmd?raw'
import results01 from '../samples/demo-study/chapter-01/results.qmd?raw'
import decisions01 from '../samples/demo-study/chapter-01/decisions.qmd?raw'
import scratchpad01 from '../samples/demo-study/chapter-01/scratchpad.qmd?raw'
import instruct02 from '../samples/demo-study/chapter-02/instruct.qmd?raw'
import decisions02 from '../samples/demo-study/chapter-02/decisions.qmd?raw'
import scratchpad02 from '../samples/demo-study/chapter-02/scratchpad.qmd?raw'

const index = fixture as unknown as StudyIndex

// The real backend counts UTF-8 bytes, not UTF-16 units.
const byteLength = (text: string) => new TextEncoder().encode(text).length

function chapterIdOf(path: string): string {
  return path.split('/').filter(Boolean).pop() ?? ''
}

function fail(code: string, message: string): never {
  throw { code, message }
}

const sources: Record<string, string> = {
  'chapter-01::instruct': instruct01,
  'chapter-01::decisions': decisions01,
  'chapter-01::scratchpad': scratchpad01,
  'chapter-01::results': results01,
  'chapter-01::draft': draft01,
  'chapter-01::publish': publish01,
  'chapter-01::present': present01,
  'chapter-02::instruct': instruct02,
  'chapter-02::decisions': decisions02,
  'chapter-02::scratchpad': scratchpad02,
}

const files = new Map<string, StageFile>()
for (const [key, text] of Object.entries(sources)) {
  const [chapterId, stage] = key.split('::') as [string, Stage]
  const chapter = index.chapters.find((entry) => entry.id === chapterId)
  if (!chapter) continue
  files.set(key, {
    path: `${chapter.path}/${stage}.qmd`,
    stage,
    text,
    bytes: byteLength(text),
    modifiedAtMs: Date.now(),
    fingerprint: `demo-${key}`,
  })
}

function nextFingerprint(): string {
  return `demo-${Math.random().toString(16).slice(2)}`
}

// The harness keeps mutable copies so Sign/RUN actually change the demo state.
const decisionsState = structuredClone(decisionsFixture) as Decision[]

// Every block of `decisions.qmd` in file order: the demo's mirror of the real
// `list_decision_blocks`. `decisionsState` holds one entry per id, while the log
// appends a block per transition, so the two are kept in step by hand.
let decisionBlocksState = structuredClone(decisionsFixture) as Decision[]

// Read-only chat transcript, kept per chapter. The real backend rebuilds this
// from `### Chat …` blocks in decisions.qmd.
const chatState = new Map<string, { sessionId: string | null; turns: ChatTurn[] }>()

// The embedded OpenCode web UI is a real backend service, so the demo points
// the iframe at a static mock and answers the promotion commands with a
// canned reply. This keeps the split and the two promotion buttons testable
// in a plain browser.
const demoChatSessions = new Map<string, string>()
const demoChatReplies = new Map<string, string>()
const demoChatProfiles = new Map<string, string>()
const demoRevealedPlots: string[] = []

/** Synthetic source files under code/, keyed chapterId::code/...; used by QA
 *  to exercise the semantic code-conflict scan and its clean re-scan. */
const demoCodeFiles = new Map<string, string>()

/** Simulated code-scan latency and cache for the sign-conflict QA. */
let demoCodeScanDelayMs = 0
let demoCodeScanCount = 0
const demoCodeScanCache = new Map<string, CodeConflict[]>()

/** Audit blocks the pane asked the backend to append, in order. */
const demoAudits: Array<{
  chapterId: string
  stage: string
  session: string
  before: string
  after: string
}> = []
const DEMO_CHAT_REPLY =
  'The chapter brief describes eight stage files and two plots. The current baseline is the Re_tau = 395 run on the M2 mesh; compare the mean profile before changing the domain length.'

// Post-execute records, in log order. The real backend parses them from
// `### Agent`, `### Run`, `### Chat` and `### Job` blocks.
type DemoInsert = { id: string; startedAt: number; cancelled: boolean }

let demoInsert: DemoInsert | null = null

const DEMO_INSERT_TEXT =
  '## Why $Re_\\tau = 180$\n\n' +
  'The friction Reynolds number $Re_\\tau = u_\\tau \\delta / \\nu$ sets the scale separation of the channel. ' +
  'At $Re_\\tau = 180$ the near-wall cycle is resolved by the M2 mesh: the first cell stays inside $y^+ < 1$ while the run stays cheap enough to repeat.\n\n' +
  'The reference profiles come from `data/re180-profile.csv`, digitised from Moser, Kim & Mansour (1999).'

function demoInsertView(): InsertView {
  if (!demoInsert) {
    return {
      chapterPath: '',
      status: 'idle',
      phase: 'Idle',
      decisionId: null,
      sessionId: null,
      elapsedMs: 0,
      reasoning: '',
      text: '',
      cleaned: null,
      chars: 0,
      error: null,
      canCancel: false,
    }
  }
  const elapsed = Date.now() - demoInsert.startedAt
  const reasoning =
    'The instruction asks for a paragraph. Reading instruct.qmd and results.qmd for the notation, then writing it.'
  const base = {
    chapterPath: '/demo/chapter-01',
    decisionId: demoInsert.id,
    sessionId: `ses_demo_${demoInsert.id}`,
    elapsedMs: elapsed,
    reasoning,
    error: null as string | null,
  }
  if (demoInsert.cancelled) {
    return {
      ...base,
      status: 'cancelled',
      phase: 'Cancelled',
      text: '',
      cleaned: null,
      chars: 0,
      canCancel: false,
    }
  }
  if (elapsed < 700) {
    return { ...base, status: 'running', phase: 'Thinking', text: '', cleaned: null, chars: 0, canCancel: true }
  }
  if (elapsed < 2600) {
    const chars = Math.min(DEMO_INSERT_TEXT.length, Math.floor((elapsed - 700) * 0.06))
    return {
      ...base,
      status: 'running',
      phase: 'Writing',
      text: DEMO_INSERT_TEXT.slice(0, chars),
      cleaned: null,
      chars,
      canCancel: true,
    }
  }
  return {
    ...base,
    status: 'done',
    phase: 'Done',
    text: DEMO_INSERT_TEXT,
    cleaned: DEMO_INSERT_TEXT,
    chars: DEMO_INSERT_TEXT.length,
    canCancel: false,
  }
}

const executionsState: ExecutionEntry[] = [
  {
    kind: 'agent',
    timestamp: '2026-12-04T09:30:00Z',
    status: 'ok',
    decisionId: '9c4e2a11',
    line: 0,
    agent: 'opencode',
    model: 'demo',
    task: 'The inlet profile was flipped in the first Re_tau run',
    command: null,
    exitCode: 0,
    durationMs: 62_000,
    cost: null,
    toolCalls: [],
    output: 'The inlet profile was corrected and the run completed.',
    stderr: '',
  },
]

// Present is generated under _site by the real backend. The harness keeps a
// canned deck so the slide list, fast slide preview and full-deck iframe can
// be inspected without a model call.
let demoPresent: PresentDeck | null = null
let demoPresentFull: {
  url: string
  builtAtMs: number
  stale: boolean
} | null = null
let demoPresentBuilds = 0
let demoPresentRun: PresentRunView | null = null
let demoPresentCancelled = false
let demoPresentReject: ((reason: unknown) => void) | null = null

function demoIdlePresentRun(chapterPath: string): PresentRunView {
  return {
    chapterPath,
    status: 'idle',
    phase: '',
    sessionId: null,
    startedAtMs: 0,
    elapsedMs: 0,
    events: [],
    reasoning: '',
    text: '',
    toolCalls: [],
    turns: [],
    deck: null,
    error: null,
    warning: null,
    canCancel: false,
  }
}

function demoBeginPresentRun(chapterPath: string, phase: string, intro: string): void {
  const now = Date.now()
  demoPresentRun = {
    chapterPath,
    status: 'running',
    phase,
    sessionId: `ses_demo_present_${Math.random().toString(16).slice(2, 10)}`,
    startedAtMs: now,
    elapsedMs: 0,
    events: [],
    reasoning: '',
    text: '',
    toolCalls: [],
    turns: [
      {
        role: 'system',
        text: intro,
        atMs: now,
        kind: 'build',
        toolCalls: [],
        durationMs: 0,
        cost: null,
      },
    ],
    deck: demoPresent ? structuredClone(demoPresent) : null,
    error: null,
    warning: null,
    canCancel: true,
  }
  demoPresentCancelled = false
}

function demoPushPresent(
  kind: string,
  label: string,
  detail = '',
): void {
  if (!demoPresentRun) return
  demoPresentRun.events.push({
    seq: demoPresentRun.events.length + 1,
    atMs: Date.now(),
    kind,
    label,
    detail,
  })
  if (demoPresentRun.startedAtMs) {
    demoPresentRun.elapsedMs = Date.now() - demoPresentRun.startedAtMs
  }
}

function demoReasonPresent(delta: string): void {
  if (!demoPresentRun) return
  demoPresentRun.reasoning += delta
  if (demoPresentRun.startedAtMs) {
    demoPresentRun.elapsedMs = Date.now() - demoPresentRun.startedAtMs
  }
}

function demoFinishPresentRun(status: string, phase: string): void {
  if (!demoPresentRun) return
  demoPresentRun.status = status
  demoPresentRun.phase = phase
  demoPresentRun.canCancel = false
  demoPresentRun.elapsedMs = demoPresentRun.startedAtMs
    ? Date.now() - demoPresentRun.startedAtMs
    : 0
}

function demoWaitPresent(ms: number): Promise<void> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      demoPresentReject = null
      resolve()
    }, ms)
    demoPresentReject = (reason) => {
      clearTimeout(timer)
      demoPresentReject = null
      reject(reason)
    }
  })
}

function demoCancelPresent(): boolean {
  if (!demoPresentRun || demoPresentRun.status !== 'running') return false
  demoPresentCancelled = true
  demoPushPresent('status', 'Cancelled', 'the run was stopped')
  demoFinishPresentRun('cancelled', 'Cancelled')
  demoPresentReject?.({
    code: 'cancelled',
    message: 'the Present run was cancelled',
  })
  return true
}

// Execute is a live run too. The harness keeps a canned queue so the
// reasoning, tool-call and conversation panels can be inspected without a
// model call.
let demoAgentRun: AgentRunView | null = null
let demoAgentCancelled = false

function demoIdleAgentRun(chapterPath: string): AgentRunView {
  return {
    chapterPath,
    status: 'idle',
    phase: '',
    sessionId: null,
    startedAtMs: 0,
    elapsedMs: 0,
    timeoutMs: null,
    events: [],
    timeline: [],
    reasoning: '',
    text: '',
    stderr: '',
    toolCalls: [],
    turns: [],
    queue: [],
    brief: [],
    queueTotal: 0,
    queueDone: 0,
    currentDecision: null,
    currentTask: null,
    model: null,
    cost: null,
    error: null,
    warning: null,
    canCancel: false,
  }
}

function demoBeginAgentRun(
  chapterPath: string,
  decisions: Decision[],
  intro: string,
): void {
  const now = Date.now()
  demoAgentRun = {
    chapterPath,
    status: 'running',
    phase: 'Starting',
    sessionId: `ses_demo_build_${Math.random().toString(16).slice(2, 10)}`,
    startedAtMs: now,
    elapsedMs: 0,
    timeoutMs: null,
    events: [],
    timeline: [],
    reasoning: '',
    text: '',
    stderr: '',
    toolCalls: [],
    turns: [
      {
        role: 'system',
        text: intro,
        atMs: now,
        kind: 'queue',
        toolCalls: [],
        durationMs: 0,
        cost: null,
      },
    ],
    queue: decisions.map((decision) => ({
      id: decision.id ?? '',
      task: decision.action ?? 'Run the decision',
      status: 'pending',
      timestamp: decision.timestamp,
    })),
    brief: [
      { file: 'instruct.qmd', bytes: 34074, total: 34074 },
      { file: 'scratchpad.qmd', bytes: 371027, total: 371027 },
      { file: 'results.qmd', bytes: 507, total: 507 },
      { file: 'draft.qmd', bytes: 0, total: 0 },
      { file: 'publish.qmd', bytes: 464, total: 464 },
      { file: 'present.qmd', bytes: 5836, total: 5836 },
    ],
    queueTotal: decisions.length,
    queueDone: 0,
    currentDecision: null,
    currentTask: null,
    model: 'demo/opencode',
    cost: null,
    error: null,
    warning: null,
    canCancel: true,
  }
  demoAgentCancelled = false
}

function demoPushAgent(kind: string, label: string, detail = ''): void {
  if (!demoAgentRun) return
  demoAgentRun.events.push({
    seq: demoAgentRun.events.length + 1,
    atMs: Date.now(),
    kind,
    label,
    detail,
  })
  // The stream keeps the same order as the events; reasoning and tool calls
  // are added by their own helpers so they keep their full text.
  if (kind === 'reasoning') {
    demoStreamAgent('reasoning', detail || label)
  } else if (kind === 'text') {
    demoStreamAgent('text', detail || label)
  } else if (kind !== 'tool') {
    demoAgentRun.timeline.push({
      kind,
      atMs: Date.now(),
      text: detail ? `${label} · ${detail}` : label,
      tool: null,
    })
  }
  demoAgentRun.elapsedMs = demoAgentRun.startedAtMs
    ? Date.now() - demoAgentRun.startedAtMs
    : 0
}

/** Appends to the demo stream, merging consecutive blocks of the same kind. */
function demoStreamAgent(kind: 'reasoning' | 'text', text: string): void {
  if (!demoAgentRun) return
  const last = demoAgentRun.timeline.at(-1)
  if (last && last.kind === kind && !last.tool) {
    last.text += (kind === 'text' ? '\n' : '\n\n') + text
    return
  }
  demoAgentRun.timeline.push({ kind, atMs: Date.now(), text, tool: null })
}

/** Records a tool call in the stream and in the flat list. */
function demoToolAgent(call: { tool: string; status: string; input: string; output: string }): void {
  if (!demoAgentRun) return
  demoAgentRun.timeline.push({
    kind: 'tool',
    atMs: Date.now(),
    text: '',
    tool: { ...call },
  })
  demoAgentRun.toolCalls.push({ ...call })
}

function demoReasonAgent(delta: string): void {
  if (!demoAgentRun) return
  demoStreamAgent('reasoning', delta.trim())
  demoAgentRun.reasoning += delta
  demoAgentRun.phase = 'Thinking'
  demoAgentRun.elapsedMs = demoAgentRun.startedAtMs
    ? Date.now() - demoAgentRun.startedAtMs
    : 0
}

function demoFinishAgent(status: string, phase: string): void {
  if (!demoAgentRun) return
  demoAgentRun.status = status
  demoAgentRun.phase = phase
  demoAgentRun.canCancel = false
  demoAgentRun.elapsedMs = demoAgentRun.startedAtMs
    ? Date.now() - demoAgentRun.startedAtMs
    : 0
}

function demoCancelAgent(): boolean {
  if (!demoAgentRun || demoAgentRun.status !== 'running') return false
  demoAgentCancelled = true
  demoPushAgent('status', 'Cancelled', 'the run was stopped')
  demoFinishAgent('cancelled', 'Cancelled')
  return true
}

function demoAgentDecision(mode: string, action: string, task: string): Decision {
  const stamp = demoStamp()
  const id = Math.random().toString(16).slice(2, 10)
  const parameters = JSON.stringify({
    agent: 'opencode',
    mode,
    task,
    timeout_seconds: 900,
  })
  return {
    kind: 'decision',
    id,
    heading: `## Decision ${stamp} [SIGNED]`,
    timestamp: stamp,
    status: 'SIGNED',
    action,
    parameters,
    what: action,
    why: null,
    details: null,
    outcome: null,
    values: [],
    signature: `demo-${id}`,
    signedBy: 'demo',
    signedAt: stamp,
    line: 0,
    raw: '',
    verified: true,
    historyCount: 1,
  }
}

function demoPresentDecision(mode: string, action: string): Decision {
  const stamp = demoStamp()
  return {
    kind: 'decision',
    id: `demo-present-${mode}`,
    heading: `Decision ${stamp} [SIGNED]`,
    timestamp: stamp,
    status: 'SIGNED',
    action,
    what: action,
    why: null,
    details: null,
    outcome: null,
    values: [],
    parameters: JSON.stringify({
      mode,
      agent: 'demo',
      task: action,
      timeout_seconds: 300,
    }),
    signature: 'demo',
    signedBy: 'demo',
    signedAt: stamp,
    line: 0,
    raw: '',
    verified: true,
    historyCount: 1,
  }
}

function demoPresentAgentRun(decisionId: string, task: string): AgentRun {
  return {
    decisionId,
    agent: 'demo',
    model: 'demo',
    task,
    exitCode: 0,
    timedOut: false,
    durationMs: 1,
    toolCalls: [],
    output: 'demo',
    stderr: '',
    cost: null,
    truncated: false,
  }
}

function demoBuildPresent(): PresentDeck {
  const source = files.get('chapter-01::present')?.text ?? '# Present\n'
  const lines = source
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean)
  const title =
    lines.find((line) => line.startsWith('#'))?.replace(/^#+\s*/, '') ||
    'Present'
  const body = lines.filter((line) => !line.startsWith('#'))
  const template = 'format: revealjs\nembed-resources: false\nslide-number: true'
  const complete = (slideBody: string): string =>
    `---\n${template}\n---\n\n${slideBody.trim()}\n`
  const previous = demoPresent
  const slide = (
    file: string,
    slideTitle: string,
    slideBody: string,
  ): PresentSlide => {
    const old = previous?.slides.find((item) => item.file === file)
    return {
      file,
      title: slideTitle,
      qmd: complete(slideBody),
      render: old?.render ?? true,
      preview: old?.preview
        ? { ...old.preview, stale: true, embedded: false }
        : null,
    }
  }
  const slides: PresentSlide[] = [
    slide(
      'present-slides-1.qmd',
      'Overview',
      `## Overview\n\n${body.slice(0, 4).join('\n\n') || 'A generated deck.'}`,
    ),
    slide(
      'present-slides-2.qmd',
      'Details',
      `## Details\n\n${body.slice(4, 8).join('\n\n') || 'Generated from present.qmd.'}`,
    ),
    slide('present-slides-3.qmd', 'Thank you', '## Thank you\n\nCERFACS'),
  ]
  const masterBody = slides
    .map((slide) => slide.qmd.replace(/^---\n[\s\S]*?\n---\n*/, '').trim())
    .join('\n\n')
  const master = `---\ntitle: "${title}"\n${template}\n---\n\n${masterBody}\n`
  demoPresentFull = null
  return {
    title,
    master,
    masterPath: `${index.root}/_site/chapter-01/present-master.qmd`,
    slides,
    builtAtMs: Date.now(),
    full: demoPresentFull,
  }
}

function demoStripFrontmatter(text: string): string {
  return text.replace(/^---\r?\n[\s\S]*?\r?\n---\r?\n?/, '')
}

function demoSplitFrontmatter(text: string): { fm: string; body: string } {
  const match = text.match(/^---\r?\n([\s\S]*?)\r?\n---\r?\n?([\s\S]*)$/)
  if (!match) return { fm: '', body: text }
  return { fm: match[1], body: match[2] }
}

interface DemoSection {
  level: number
  title: string
  text: string
}

function demoParseSections(body: string): DemoSection[] {
  const lines = body.split('\n')
  const sections: DemoSection[] = []
  let current: string[] = []
  let level = 0
  let title = ''
  const flush = () => {
    const text = current.join('\n').trim()
    if (text) sections.push({ level, title, text })
    current = []
  }
  for (const line of lines) {
    const match = /^(#{1,6})\s+(.*)$/.exec(line.trimStart())
    if (match) {
      flush()
      level = match[1].length
      title = match[2].replace(/\s*\{[^}]*\}\s*$/, '').trim()
      current.push(line)
    } else {
      current.push(line)
    }
  }
  flush()
  return sections
}

function demoPresentSource() {
  if (!demoPresent) return null
  const { fm, body } = demoSplitFrontmatter(demoPresent.master)
  const templateLines = fm
    .split('\n')
    .filter((line) => !/^(title|subtitle|author|institute|date):/.test(line))
  const template = templateLines.join('\n')
  const titleFm = fm
    .split('\n')
    .filter((line) => /^(title|subtitle|author|institute|date):/.test(line))
  const files: Array<{
    id: string
    title: string
    kind: string
    slide: string | null
    qmd: string
  }> = [
    {
      id: 'master',
      title: 'present-master.qmd',
      kind: 'master',
      slide: null,
      qmd: demoPresent.master,
    },
    {
      id: 'title',
      title: 'Title slide',
      kind: 'title',
      slide: null,
      qmd: `---\n${titleFm.join('\n')}\n---\n`,
    },
  ]
  const sections = demoParseSections(body)
  const used = new Set<string>()
  sections.forEach((section, index) => {
    const slide = demoPresent?.slides.find(
      (item) => !used.has(item.file) && item.title === section.title,
    )
    if (slide) {
      used.add(slide.file)
      files.push({
        id: `slide:${slide.file}`,
        title: slide.title,
        kind: 'slide',
        slide: slide.file,
        qmd: slide.qmd,
      })
    } else {
      files.push({
        id: `section:${index}`,
        title: section.title || 'Preamble',
        kind: 'section',
        slide: null,
        qmd: `---\n${template}\n---\n\n${section.text}\n`,
      })
    }
  })
  return { master: demoPresent.master, template, files }
}

function demoSaveSource(id: string, text: string) {
  if (!demoPresent) fail('noPresent', 'build the Present deck first')
  const { fm, body } = demoSplitFrontmatter(demoPresent.master)
  let nextMaster = demoPresent.master
  if (id === 'master') {
    nextMaster = text.trimEnd() + '\n'
  } else if (id === 'title') {
    const { fm: titleFm } = demoSplitFrontmatter(text.trim())
    const keys = titleFm
      .split('\n')
      .filter((line) => /^(title|subtitle|author|institute|date):/.test(line))
    const kept = fm
      .split('\n')
      .filter((line) => !/^(title|subtitle|author|institute|date):/.test(line))
    nextMaster = `---\n${[...keys, ...kept].join('\n')}\n---\n\n${body.trim()}\n`
  } else {
    const sections = demoParseSections(body)
    const index = id.startsWith('slide:')
      ? demoPresent.slides.findIndex((item) => item.file === id.slice(6))
      : Number(id.slice(8))
    const sectionIndex = id.startsWith('slide:')
      ? sections.findIndex(
          (section) =>
            section.title === demoPresent?.slides.find((item) => item.file === id.slice(6))?.title,
        )
      : index
    if (sectionIndex >= 0) {
      const newBody = demoStripFrontmatter(text.trim()).trim()
      const rebuilt = sections.map((section, itemIndex) =>
        itemIndex === sectionIndex ? newBody : section.text,
      )
      nextMaster = `---\n${fm}\n---\n\n${rebuilt.join('\n\n')}\n`
      if (id.startsWith('slide:') && index >= 0) {
        const slide = demoPresent.slides[index]
        const slideFm = slide.qmd.match(/^---\n([\s\S]*?)\n---/)?.[1] ?? ''
        demoPresent.slides[index] = {
          ...slide,
          title: newBody.split('\n')[0].replace(/^#+\s*/, '').replace(/\s*\{[^}]*\}\s*$/, ''),
          qmd: `---\n${slideFm}\n---\n\n${newBody}\n`,
          preview: slide.preview ? { ...slide.preview, stale: true } : null,
        }
      }
    }
  }
  demoPresent = {
    ...demoPresent,
    master: nextMaster,
    builtAtMs: Date.now(),
    full: demoPresent.full ? { ...demoPresent.full, stale: true } : null,
  }
  return structuredClone(demoPresent)
}

function appendWorkbenchBlock(block: string): void {
  const key = 'chapter-01::decisions'
  const file = files.get(key)
  if (!file) return
  const separator = file.text === ''
    ? ''
    : file.text.endsWith('\n\n')
      ? ''
      : file.text.endsWith('\n')
        ? '\n'
        : '\n\n'
  const text = `${file.text}${separator}${block.trim()}\n`
  files.set(key, {
    ...file,
    text,
    bytes: byteLength(text),
    modifiedAtMs: Date.now(),
    fingerprint: nextFingerprint(),
  })
}

/**
 * The demo mirror of `decision_log::summarise`: chronological by decision time.
 * A decision time exists only once the decision is made, so proposals and
 * postponements wait at the end with no time.
 */
const DECIDED_STATUSES = new Set(['SIGNED', 'REJECTED', 'DEFERRED'])

/** The demo mirror of the cache the index agent fills in the real app. */
const demoInferred = new Map<string, { values: ValuePair[]; dependsOn: string[] }>()

/** A deterministic stand-in for the agent: reads `name = value` from the prose. */
function demoInferBlock(block: Decision): { values: ValuePair[]; dependsOn: string[] } {
  const text = [block.what, block.why, block.details, block.action]
    .filter((part): part is string => Boolean(part))
    .join('\n')
  const values: ValuePair[] = []
  const seen = new Set<string>()
  for (const match of text.matchAll(/([a-z][a-z0-9_]*(?:\.[a-z][a-z0-9_]*)+)\s*=\s*([^\n,;]+)/gi)) {
    const name = match[1].trim()
    const value = match[2].trim().replace(/[.)]+$/, '')
    if (!name || !value || seen.has(name)) continue
    seen.add(name)
    values.push({ name, value })
  }
  const dependsOn: string[] = []
  for (const match of text.matchAll(/depends on ([a-z][a-z0-9_.]*)/gi)) {
    const name = match[1].trim()
    if (name && !seen.has(name) && !dependsOn.includes(name)) dependsOn.push(name)
  }
  return { values, dependsOn }
}

function demoIndexStatus(): IndexStatus {
  const blocks = decisionBlocksState.filter((block) => block.id)
  const explicit = blocks.filter((block) => (block.values ?? []).length > 0).length
  const inferred = blocks.filter(
    (block) => (block.values ?? []).length === 0 && demoInferred.has(block.id ?? ''),
  ).length
  const pending = blocks.filter(
    (block) => (block.values ?? []).length === 0 && !demoInferred.has(block.id ?? ''),
  ).length
  return {
    total: blocks.length,
    explicit,
    indexed: inferred,
    pending,
    stale: 0,
  }
}

/** The demo mirror of `decision_log::parameter_index`. */
function demoParameterIndex(_chapterId: string): ParameterIndex {
  const blocks = decisionBlocksState.filter((block) => block.id)
  const byName = new Map<string, ParameterValue[]>()
  blocks.forEach((block, order) => {
    const recorded = block.values ?? []
    const inferred = recorded.length === 0 ? demoInferred.get(block.id ?? '') : undefined
    const values = recorded.length > 0 ? recorded : inferred?.values ?? []
    if (values.length === 0) return
    const names = values.map((pair) => pair.name)
    const settled = block.status === 'SIGNED'
    for (const pair of values) {
      const list = byName.get(pair.name) ?? []
      list.push({
        value: pair.value,
        timestamp: block.timestamp,
        order,
        status: block.status,
        settled,
        inferred: inferred !== undefined,
        decisionId: block.id ?? '',
        what: block.what,
        why: block.why,
        details: block.details,
        changedWith: names.filter((name) => name !== pair.name),
        dependsOn: inferred?.dependsOn ?? [],
      })
      byName.set(pair.name, list)
    }
  })

  const parameters: ParameterEntry[] = [...byName.entries()].map(([name, list]) => {
    const values = [...list].reverse()
    const current = values.find((entry) => entry.settled) ?? null
    const pending = current
      ? values.filter((entry) => !entry.settled && entry.order > current.order)
      : []
    return {
      name,
      category: name.split('.')[0] ?? name,
      values,
      current,
      pending,
    }
  })

  parameters.sort((left, right) => {
    if (left.category !== right.category) return left.category < right.category ? -1 : 1
    const lo = left.values[0]?.order ?? 0
    const ro = right.values[0]?.order ?? 0
    if (lo !== ro) return ro - lo
    return left.name < right.name ? -1 : 1
  })

  return {
    parameters,
    order: blocks.map((block) => ({
      timestamp: block.timestamp,
      what: block.what ?? block.action,
      status: block.status,
    })),
  }
}

function demoSummariseDecisions(): Decision[] {
  return decisionsState
    .map((entry, index) => ({
      index,
      decided: DECIDED_STATUSES.has(entry.status),
      decision: {
        ...entry,
        timestamp: DECIDED_STATUSES.has(entry.status) ? entry.timestamp : null,
      },
    }))
    .sort((left, right) => {
      if (left.decided !== right.decided) return left.decided ? -1 : 1
      const at = left.decision.timestamp ?? ''
      const bt = right.decision.timestamp ?? ''
      if (at !== bt) return at < bt ? -1 : 1
      return left.index - right.index
    })
    .map((item) => item.decision)
}

function demoStamp(): string {
  return new Date().toISOString().slice(0, 19) + 'Z'
}

// ---------------------------------------------------------------------------
// BillBoard demo backend: structured boards per chapter, resolved against the
// same Decision log the Decisions panel uses.
// ---------------------------------------------------------------------------

type DemoCard = {
  title: string
  rows: CardRow[]
  source: string | null
  error?: string | null
}

type DemoBoard = {
  exists: boolean
  sections: Array<{ title: string; cards: DemoCard[] }>
}

type DemoMandate = {
  title: string
  rows: CardRow[]
  decisionId: string | null
  signedBy: string | null
  signedAt: string | null
}

const demoBoards = new Map<string, DemoBoard>()
demoBoards.set('chapter-01', {
  exists: true,
  sections: [
    {
      title: 'Domain',
      cards: [
        {
          title: 'Domain baseline',
          rows: [
            { variable: 'Re_tau', value: '180' },
            { variable: 'domain.length', value: '25 mm' },
          ],
          source: 'instruct.qmd:14',
        },
        {
          title: 'Near-wall resolution',
          rows: [
            { variable: 'y_plus', value: '0.8' },
            { variable: 'mesh.dx', value: '1.0 mm' },
          ],
          source: 'scratchpad.qmd:32',
        },
      ],
    },
    {
      title: 'Mesh',
      cards: [
        {
          title: 'Mesh baseline draft',
          rows: [{ variable: 'mesh.dx', value: '1.5 mm' }],
          source: 'instruct.qmd:21',
        },
      ],
    },
  ],
})
demoBoards.set('chapter-02', { exists: false, sections: [] })

function demoBoard(chapterId: string): DemoBoard {
  let board = demoBoards.get(chapterId)
  if (!board) {
    board = { exists: false, sections: [] }
    demoBoards.set(chapterId, board)
  }
  return board
}

const DEMO_GREEK = [
  'alpha', 'beta', 'gamma', 'delta', 'epsilon', 'zeta', 'eta', 'theta',
  'kappa', 'lambda', 'mu', 'nu', 'xi', 'pi', 'rho', 'sigma', 'tau', 'omega',
]

function demoNormTitle(value: string): string {
  return value.trim().replace(/\s+/g, ' ').toLowerCase()
}

function demoNormVar(name: string): string {
  let text = name.trim()
  for (let i = 0; i < 4; i += 1) {
    if (
      text.length >= 2 &&
      ((text.startsWith('$') && text.endsWith('$')) ||
        (text.startsWith('`') && text.endsWith('`')) ||
        (text.startsWith('*') && text.endsWith('*')))
    ) {
      text = text.slice(1, -1).trim()
    } else break
  }
  for (const greek of DEMO_GREEK) {
    text = text.replaceAll(`\\${greek}`, greek)
  }
  text = text.replace(/[{}]/g, '')
  for (let i = 0; i < 4; i += 1) text = text.replace(/ _/g, '_').replace(/_ /g, '_')
  return text.trim().replace(/\s+/g, ' ').toLowerCase()
}

function demoNormValue(value: string): string {
  return value
    .replace(/\u2212/g, '-')
    .replace(/π/g, 'pi')
    .trim()
    .replace(/\s+/g, ' ')
}

function demoParseValue(value: string): { num: number; unit: string } | null {
  const text = demoNormValue(value)
  const match = /^([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)(.*)$/.exec(text)
  if (!match) return null
  const num = Number(match[1])
  if (!Number.isFinite(num)) return null
  return { num, unit: match[2].trim() }
}

function demoValueEquivalent(left: string, right: string): boolean {
  const a = demoNormValue(left)
  const b = demoNormValue(right)
  const pa = demoParseValue(a)
  const pb = demoParseValue(b)
  if (pa && pb) {
    if (pa.unit !== pb.unit) return false
    const scale = Math.max(Math.abs(pa.num), Math.abs(pb.num), 1)
    return Math.abs(pa.num - pb.num) <= 1e-12 * scale
  }
  if (pa || pb) return false
  return a.toLowerCase() === b.toLowerCase()
}

function demoRowsEquivalent(left: CardRow[], right: CardRow[]): boolean {
  if (left.length !== right.length) return false
  return left.every(
    (row, index) =>
      demoNormVar(row.variable) === demoNormVar(right[index].variable) &&
      demoValueEquivalent(row.value, right[index].value),
  )
}

function demoDecisionCardTitle(decision: Decision): string | null {
  try {
    const parsed = JSON.parse(decision.parameters ?? '{}')
    const card = parsed?.card
    return typeof card === 'string' && card.trim() ? card.trim() : null
  } catch {
    return null
  }
}

function demoLifecycleBlocks(): Decision[] {
  return decisionBlocksState.filter((block) => {
    const action = (block.action ?? '').trim()
    return action === 'sign_card' || action === 'retire_card'
  })
}

function demoResolvedMandates(): {
  active: Map<string, DemoMandate>
  retired: Set<string>
  proposals: Array<{
    key: string
    title: string
    action: string
    rows: CardRow[]
    decision: Decision
    line: number
  }>
} {
  const latestSigned = new Map<string, { decision: Decision; action: string; title: string }>()
  for (const block of demoLifecycleBlocks()) {
    if (block.status !== 'SIGNED') continue
    const action = (block.action ?? '').trim()
    const title = demoDecisionCardTitle(block)
    if (!title) continue
    latestSigned.set(demoNormTitle(title), { decision: block, action, title })
  }
  const active = new Map<string, DemoMandate>()
  const retired = new Set<string>()
  for (const [key, entry] of latestSigned) {
    if (entry.action === 'retire_card') {
      retired.add(key)
    } else {
      active.set(key, {
        title: entry.title,
        rows: (entry.decision.values ?? []).map((pair) => ({
          variable: pair.name,
          value: pair.value,
        })),
        decisionId: entry.decision.id,
        signedBy: entry.decision.signedBy,
        signedAt: entry.decision.signedAt,
      })
    }
  }

  const latestById = new Map<string, Decision>()
  const order: string[] = []
  for (const block of decisionBlocksState) {
    if (!block.id) continue
    if (!latestById.has(block.id)) order.push(block.id)
    latestById.set(block.id, block)
  }
  const proposals: Array<{
    key: string
    title: string
    action: string
    rows: CardRow[]
    decision: Decision
    line: number
  }> = []
  for (const id of order) {
    const decision = latestById.get(id)
    if (!decision || decision.status !== 'PROPOSED') continue
    const action = (decision.action ?? '').trim()
    if (action !== 'sign_card' && action !== 'retire_card') continue
    const title = demoDecisionCardTitle(decision)
    if (!title) continue
    proposals.push({
      key: demoNormTitle(title),
      title,
      action,
      rows: action === 'sign_card'
        ? (decision.values ?? []).map((pair) => ({ variable: pair.name, value: pair.value }))
        : [],
      decision,
      line: decision.line ?? 0,
    })
  }
  return { active, retired, proposals }
}

function demoProposalInfo(
  proposal: {
    action: string
    rows: CardRow[]
    decision: Decision
    line: number
  },
  matchesCurrent: boolean,
): CardProposal {
  return {
    decisionId: proposal.decision.id,
    action: proposal.action,
    rows: proposal.rows.map((row) => ({ ...row })),
    timestamp: proposal.decision.timestamp,
    matchesCurrent,
    line: proposal.line,
  }
}

function demoReadBillboard(chapterId: string): BillboardView {
  const board = demoBoard(chapterId)
  const { active, retired, proposals } = demoResolvedMandates()
  const seenKeys = new Set<string>()
  const counts = new Map<string, number>()
  const parseErrors: string[] = []
  const sections: BillboardSection[] = []

  for (const section of board.sections) {
    const cards: BillboardCard[] = []
    for (const card of section.cards) {
      const key = demoNormTitle(card.title)
      counts.set(key, (counts.get(key) ?? 0) + 1)
      seenKeys.add(key)
      const mandate = active.get(key)
      const latestSign = [...proposals]
        .reverse()
        .find((proposal) => proposal.key === key && proposal.action === 'sign_card')
      const latestRetire = [...proposals]
        .reverse()
        .find((proposal) => proposal.key === key && proposal.action === 'retire_card')
      const signMatches = latestSign
        ? demoRowsEquivalent(card.rows, latestSign.rows)
        : false
      const retireMatches = Boolean(latestRetire && mandate)
      const error = card.error ?? null

      let state: BillboardCard['state']
      if (error) {
        state = 'malformed'
        parseErrors.push(`${card.title}: ${error}`)
      } else if (mandate) {
        if (demoRowsEquivalent(card.rows, mandate.rows)) {
          state = retireMatches ? 'retiring' : 'signed'
        } else if (signMatches) {
          state = 'revising'
        } else {
          state = 'stale'
        }
      } else if (retired.has(key)) {
        state = signMatches ? 'awaitingSignature' : 'retired'
      } else if (signMatches) {
        state = 'awaitingSignature'
      } else {
        state = 'draft'
      }

      const proposal = mandate
        ? latestRetire
          ? demoProposalInfo(latestRetire, retireMatches)
          : latestSign
            ? demoProposalInfo(latestSign, signMatches)
            : null
        : latestSign
          ? demoProposalInfo(latestSign, signMatches)
          : latestRetire
            ? demoProposalInfo(latestRetire, false)
            : null

      cards.push({
        title: card.title,
        section: section.title,
        rows: card.rows.map((row) => ({ ...row })),
        source: card.source,
        state,
        mandate: mandate
          ? {
              title: mandate.title,
              rows: mandate.rows.map((row) => ({ ...row })),
              decisionId: mandate.decisionId,
              signedBy: mandate.signedBy,
              signedAt: mandate.signedAt,
            }
          : null,
        proposal,
        parseError: error,
        valueErrors: cardValueErrors(card.rows),
        missing: false,
      })
    }
    sections.push({ title: section.title, cards, synthetic: false })
  }

  for (const [key, count] of counts) {
    if (count > 1) {
      parseErrors.push(
        `duplicate card title: ${key} appears ${count} times; rename or remove the duplicates`,
      )
    }
  }

  const missingCards: BillboardCard[] = []
  for (const [key, mandate] of active) {
    if (seenKeys.has(key)) continue
    const latestRetire = [...proposals]
      .reverse()
      .find((proposal) => proposal.key === key && proposal.action === 'retire_card')
    missingCards.push({
      title: mandate.title,
      section: 'Signed mandates not on board',
      rows: mandate.rows.map((row) => ({ ...row })),
      source: null,
      state: 'missing',
      mandate: { ...mandate, rows: mandate.rows.map((row) => ({ ...row })) },
      proposal: latestRetire ? demoProposalInfo(latestRetire, true) : null,
      parseError: null,
      valueErrors: cardValueErrors(mandate.rows),
      missing: true,
    })
  }
  if (missingCards.length > 0) {
    sections.unshift({
      title: 'Signed mandates not on board',
      cards: missingCards,
      synthetic: true,
    })
  }

  return { exists: board.exists, sections, parseErrors }
}

function demoCustomConflict(
  card: string,
  variable: string,
  mandated: string,
  proposed: string,
): never {
  fail(
    'mandateConflict',
    `BillBoard card "${card}" mandates ${variable} = ${mandated}; this request has ${proposed}. Update the signed card first or use the mandated value.`,
  )
}

function demoCheckValues(rows: ValuePair[] | CardRow[], active: Map<string, DemoMandate>) {
  for (const row of rows) {
    const name = 'variable' in row ? row.variable : row.name
    const value = row.value
    const key = demoNormVar(name)
    for (const mandate of active.values()) {
      const match = mandate.rows.find((item) => demoNormVar(item.variable) === key)
      if (match && !demoValueEquivalent(value, match.value)) {
        demoCustomConflict(mandate.title, match.variable, match.value, value)
      }
    }
  }
}

function demoWalkParameters(
  value: unknown,
  inherited: { variable: string; card: string; mandated: string } | null,
  active: Map<string, DemoMandate>,
  state: { active: Map<string, DemoMandate> },
): void {
  if (Array.isArray(value)) {
    for (const item of value) demoWalkParameters(item, inherited, active, state)
    return
  }
  if (value && typeof value === 'object') {
    for (const [key, item] of Object.entries(value as Record<string, unknown>)) {
      const keyNorm = demoNormVar(key)
      let match: { variable: string; card: string; mandated: string } | null = null
      for (const mandate of state.active.values()) {
        const row = mandate.rows.find((candidate) => demoNormVar(candidate.variable) === keyNorm)
        if (row) {
          match = { variable: row.variable, card: mandate.title, mandated: row.value }
          break
        }
      }
      if (item !== null && typeof item !== 'object') {
        if (match && (typeof item === 'string' || typeof item === 'number' || typeof item === 'boolean')) {
          if (!demoValueEquivalent(String(item), match.mandated)) {
            demoCustomConflict(match.card, match.variable, match.mandated, String(item))
          }
        }
      } else {
        demoWalkParameters(item, match ?? inherited, active, state)
      }
    }
    return
  }
  if (inherited && (typeof value === 'string' || typeof value === 'number' || typeof value === 'boolean')) {
    if (!demoValueEquivalent(String(value), inherited.mandated)) {
      demoCustomConflict(inherited.card, inherited.variable, inherited.mandated, String(value))
    }
  }
}

function demoActiveRows(chapterId: string): Array<{
  card: string
  key: string
  variable: string
  value: string
}> {
  const { active } = demoResolvedMandates()
  const rows: Array<{ card: string; key: string; variable: string; value: string }> = []
  for (const mandate of active.values()) {
    for (const row of mandate.rows) {
      rows.push({
        card: mandate.title,
        key: demoNormVar(row.variable),
        variable: row.variable,
        value: row.value,
      })
    }
  }
  void chapterId
  return rows
}

function demoCaptureToken(rest: string, mandated: string): string | null {
  let text = rest.trimStart()
  while (text.startsWith('$') || text.startsWith('`') || text.startsWith('*')) {
    text = text.slice(1).trimStart()
  }
  if (!text) return null
  const numeric = /^([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)(.*)$/.exec(text)
  const mandatedUnit = demoParseValue(mandated)?.unit ?? ''
  if (numeric) {
    let captured = numeric[1]
    const trailing = numeric[2].trimStart()
    if (mandatedUnit && trailing) {
      const unit = /^([A-Za-zµ°%/π][A-Za-zµ°%/^0-9π]*)/.exec(trailing)
      if (unit) captured += ` ${unit[1]}`
    }
    return captured.replace(/[.,;)\]]+$/, '')
  }
  const token = /^[^\s,;)\]$`*]+/.exec(text)?.[0] ?? ''
  const clean = token.replace(/[.,;)\]]+$/, '')
  return clean || null
}

function demoVarVariants(raw: string): string[] {
  const variants = [raw]
  const braces = raw.replace(/\\/g, '')
  if (braces !== raw) variants.push(braces)
  const greekFree = raw.replace(/\\([a-z]+)/g, '$1')
  if (greekFree !== raw) variants.push(greekFree)
  const suffix = /^(.*)_([A-Za-z]+)$/.exec(raw)
  if (suffix && DEMO_GREEK.includes(suffix[2])) {
    variants.push(`${suffix[1]}_\\${suffix[2]}`, `${suffix[1]}_{\\${suffix[2]}}`)
  }
  return [...new Set(variants)]
}

function demoScanText(
  chapterId: string,
  text: string,
  file: string,
  only?: CardRow[],
  latestOnly = false,
): ProseConflict[] {
  const active = demoActiveRows(chapterId)
  const rows = only
    ? only.map((row) => ({
        card: '',
        key: demoNormVar(row.variable),
        variable: row.variable,
        value: row.value,
      }))
    : active
  const conflicts: ProseConflict[] = []
  const seen = new Set<string>()
  const latest = new Map<string, number>()
  const lines = text.split('\n')
  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index]
    const lineNumber = index + 1
    if (line.includes('|')) {
      const cells = line.trim().replace(/^\|/, '').replace(/\|$/, '').split('|').map((cell) => cell.trim())
      for (let i = 0; i + 1 < cells.length; i += 1) {
        const key = demoNormVar(cells[i])
        const row = rows.find((candidate) => candidate.key === key)
        if (!row) continue
        latest.set(row.key, lineNumber)
        const found = cells[i + 1].replace(/^[`$*]+|[`$*]+$/g, '').trim()
        const symbolicDefinition = demoParseValue(found) === null && demoParseValue(row.value) !== null
        if (found && !symbolicDefinition && !/^[-: ]+$/.test(found) && !demoValueEquivalent(found, row.value)) {
          const id = `${lineNumber}:${row.key}`
          if (!seen.has(id)) {
            seen.add(id)
            conflicts.push({
              file,
              line: lineNumber,
              card: row.card || 'card',
              variable: row.variable,
              mandated: row.value,
              found,
            })
          }
        }
      }
    }
    const lower = line.toLowerCase()
    const marker = '[`$*]*'
    for (const row of rows) {
      for (const variant of demoVarVariants(row.variable.trim())) {
        if (!variant) continue
        const escaped = variant.replace(/[.*+?^${}()|[\]\\]/g, '\\$&').toLowerCase()
        const pattern = new RegExp(
          `(^|[^a-z0-9_])${escaped}${marker}\\s*(?::=|=>|→|->|=|is set to)\\s*([^\\n]+)`,
          'i',
        )
        const match = pattern.exec(lower)
        if (!match) continue
        const offset = match.index + match[1].length + escaped.length
        let rest = line.slice(offset)
        rest = rest.replace(/^[`$*]+/, '').trimStart()
        const opMatch = /^(?::=|=>|→|->|=|is set to)\s*/i.exec(rest)
        if (!opMatch) continue
        const found = demoCaptureToken(rest.slice(opMatch[0].length), row.value)
        if (!found) continue
        latest.set(row.key, lineNumber)
        const symbolicDefinition = demoParseValue(found) === null && demoParseValue(row.value) !== null
        if (!symbolicDefinition && !demoValueEquivalent(found, row.value)) {
          const id = `${lineNumber}:${row.key}`
          if (!seen.has(id)) {
            seen.add(id)
            conflicts.push({
              file,
              line: lineNumber,
              card: row.card || 'card',
              variable: row.variable,
              mandated: row.value,
              found,
            })
          }
        }
        break
      }
    }
  }
  if (latestOnly) {
    return conflicts.filter(
      (conflict) => latest.get(demoNormVar(conflict.variable)) === conflict.line,
    )
  }
  return conflicts
}

function demoBlockingProseConflicts(
  chapterId: string,
  title: string,
  rows: CardRow[],
): ProseConflict[] {
  const conflicts: ProseConflict[] = []
  for (const stage of ['instruct', 'results', 'draft', 'publish', 'present']) {
    const text = files.get(`${chapterId}::${stage}`)?.text ?? ''
    if (!text) continue
    conflicts.push(...demoScanText(chapterId, text, `${stage}.qmd`, rows))
  }
  const scratch = files.get(`${chapterId}::scratchpad`)?.text ?? ''
  if (scratch) {
    conflicts.push(...demoScanText(chapterId, scratch, 'scratchpad.qmd', rows, true))
  }
  for (const conflict of conflicts) conflict.card = title
  return conflicts
}

function demoCodeConflicts(
  chapterId: string,
  title: string,
  rows: CardRow[],
): CodeConflict[] {
  const conflicts: CodeConflict[] = []
  const prefix = `${chapterId}::`
  for (const [key, text] of demoCodeFiles.entries()) {
    if (!key.startsWith(prefix)) continue
    const file = key.slice(prefix.length)
    for (const found of demoScanText(chapterId, text, file, rows)) {
      conflicts.push({
        file,
        line: found.line,
        variable: found.variable,
        mandated: found.mandated,
        found: found.found,
        detail: `code sets ${found.variable} = ${found.found}`,
      })
    }
  }
  void title
  return conflicts
}

function demoCodeScanCacheKey(chapterId: string, title: string, rows: CardRow[]): string {
  const prefix = `${chapterId}::`
  const code = [...demoCodeFiles.entries()]
    .filter(([key]) => key.startsWith(prefix))
    .sort(([left], [right]) => left.localeCompare(right))
    .map(([key, text]) => `${key}\u0000${text}`)
    .join('\u0001')
  return JSON.stringify([
    demoNormTitle(title),
    rows.map((row) => [demoNormVar(row.variable), row.value.trim().replace(/\s+/g, ' ')]),
    code,
  ])
}

function demoConflictMessage(title: string, conflicts: ProseConflict[]): string {
  const lines = conflicts.slice(0, 4).map(
    (conflict) =>
      `\n- ${conflict.file}:${conflict.line} — ${conflict.variable} = ${conflict.found} (card expects ${conflict.mandated})`,
  )
  const more = conflicts.length > 4 ? `\n- …and ${conflicts.length - 4} more` : ''
  return `BillBoard card "${title}" conflicts with ${conflicts.length} value${conflicts.length === 1 ? '' : 's'} in the chapter:${lines.join('')}${more}\nResolve the conflicts, then re-scan and sign the card.`
}

function demoResolutionDraft(
  title: string,
  rows: CardRow[],
  prose: ProseConflict[],
  code: CodeConflict[],
): string {
  const count = prose.length + code.length
  let out = `\n\n## Decision draft\n\n### What\n\nResolve BillBoard conflicts for "${title}"\n\n`
  out += `### Why\n\nSigning this BillBoard card is blocked by ${count} conflict${count === 1 ? '' : 's'} between the card's values and the chapter. Update the conflicting code, ScratchPad, Instructions or card so every value agrees, then re-scan and sign the card.\n\n`
  out += `### Details\n\nCard: "${title}"\n\n`
  if (rows.length > 0) {
    out += `Card values:\n${rows.map((row) => `- ${row.variable} = ${row.value}`).join('\n')}\n\n`
  }
  if (prose.length > 0) {
    out += `Prose conflicts:\n${prose
      .map(
        (conflict) =>
          `- ${conflict.file}:${conflict.line} — ${conflict.variable} = ${conflict.found} (card expects ${conflict.mandated})`,
      )
      .join('\n')}\n\n`
  }
  if (code.length > 0) {
    out += `Code conflicts:\n${code
      .map((conflict) => {
        const line = conflict.line ? `:${conflict.line}` : ''
        const detail = conflict.detail.trim() ? ` — ${conflict.detail.trim()}` : ''
        return `- ${conflict.file}${line} — ${conflict.variable} = ${conflict.found} (card expects ${conflict.mandated})${detail}`
      })
      .join('\n')}\n\n`
  }
  out +=
    'Update only what is needed: change the code, the Instructions, the ScratchPad (append a correction rather than rewriting history), or the card so the values agree with this card. Do not edit `decisions.qmd`. If a card value itself is wrong, revise the card in BillBoard instead. When the edits are complete, re-scan and sign the card.\n'
  return out
}

let demoBillboardSeedId = 0

function demoSeedCardDecision(
  action: 'sign_card' | 'retire_card',
  title: string,
  rows: CardRow[],
  stamp: string,
): Decision {
  demoBillboardSeedId += 1
  const id = `mc-bb-${demoBillboardSeedId}`
  const values: ValuePair[] = rows.map((row) => ({ name: row.variable, value: row.value }))
  const what = action === 'sign_card'
    ? `Sign BillBoard card "${title}"`
    : `Retire BillBoard card "${title}"`
  const why = 'Seeded BillBoard demo mandate.'
  const block = `## Decision ${stamp} [SIGNED]\n- kind: decision\n- id: ${id}\n- action: ${action}\n- parameters: ${JSON.stringify({ card: title })}\n- signature: demo-${id}\n- signed-by: roymurali\n- signed-at: ${stamp}\n\n### What\n\n${what}\n\n### Why\n\n${why}${
    values.length > 0
      ? `\n\n### Values\n\n${values.map((pair) => `- ${pair.name} = ${pair.value}`).join('\n')}`
      : ''
  }`
  const decision: Decision = {
    kind: 'decision',
    id,
    heading: `## Decision ${stamp} [SIGNED]`,
    timestamp: stamp,
    status: 'SIGNED',
    action,
    parameters: JSON.stringify({ card: title }),
    what,
    why,
    details: null,
    outcome: null,
    values,
    signature: `demo-${id}`,
    signedBy: 'roymurali',
    signedAt: stamp,
    line: 0,
    raw: block,
    verified: true,
    historyCount: 1,
  }
  decisionsState.push(decision)
  decisionBlocksState.push({ ...decision })
  return decision
}

demoSeedCardDecision(
  'sign_card',
  'Domain baseline',
  [
    { variable: 'Re_tau', value: '180' },
    { variable: 'domain.length', value: '25 mm' },
  ],
  '2026-12-20T09:00:00Z',
)
demoSeedCardDecision(
  'sign_card',
  'Legacy calibration',
  [{ variable: 'C0', value: '347.19' }],
  '2026-12-20T09:05:00Z',
)

function demoLifecycleProposal(
  action: 'sign_card' | 'retire_card',
  title: string,
  rows: CardRow[],
  why: string,
): Decision {
  const id = Math.random().toString(16).slice(2, 10)
  const stamp = demoStamp()
  const values: ValuePair[] = rows.map((row) => ({ name: row.variable, value: row.value }))
  const parameters = JSON.stringify({ card: title })
  const what = action === 'sign_card'
    ? `Sign BillBoard card "${title}"`
    : `Retire BillBoard card "${title}"`
  const block = `## Decision ${stamp} [PROPOSED]\n- kind: decision\n- id: ${id}\n- action: ${action}\n- parameters: ${parameters}\n\n### What\n\n${what}\n\n### Why\n\n${why}${
    values.length > 0
      ? `\n\n### Values\n\n${values.map((pair) => `- ${pair.name} = ${pair.value}`).join('\n')}`
      : ''
  }`
  const decision: Decision = {
    kind: 'decision',
    id,
    heading: `## Decision ${stamp} [PROPOSED]`,
    timestamp: stamp,
    status: 'PROPOSED',
    action,
    parameters,
    what,
    why,
    details: null,
    outcome: null,
    values,
    signature: null,
    signedBy: null,
    signedAt: null,
    line: 0,
    raw: block,
    verified: false,
    historyCount: 1,
  }
  decisionsState.push(decision)
  decisionBlocksState.push({ ...decision })
  appendWorkbenchBlock(block)
  return decision
}

function demoFindCard(
  chapterId: string,
  title: string,
): { section: { title: string; cards: DemoCard[] }; card: DemoCard; index: number; key: string } | null {
  const key = demoNormTitle(title)
  const board = demoBoard(chapterId)
  let found: { section: { title: string; cards: DemoCard[] }; card: DemoCard; index: number; key: string } | null = null
  for (const section of board.sections) {
    for (let index = 0; index < section.cards.length; index += 1) {
      const card = section.cards[index]
      if (demoNormTitle(card.title) === key) {
        if (found) fail('duplicateCardTitle', `more than one BillBoard card is titled "${title}"`)
        found = { section, card, index, key }
      }
    }
  }
  return found
}

function demoEnsureSection(chapterId: string, title: string): { title: string; cards: DemoCard[] } {
  const board = demoBoard(chapterId)
  const clean = title.trim() || 'General'
  const key = demoNormTitle(clean)
  let section = board.sections.find((item) => demoNormTitle(item.title) === key)
  if (!section) {
    section = { title: clean, cards: [] }
    board.sections.push(section)
  }
  return section
}

function demoCleanRows(input: unknown): CardRow[] {
  if (!Array.isArray(input)) fail('emptyCard', 'a BillBoard card needs at least one variable/value row')
  const rows: CardRow[] = []
  for (const item of input) {
    const record = item as { variable?: unknown; value?: unknown }
    const variable = String(record?.variable ?? '').trim()
    const value = String(record?.value ?? '').trim()
    if (!variable || !value) {
      fail('emptyRow', 'every BillBoard row needs a variable and a value')
    }
    const reason = valueFormulaError(value)
    if (reason) {
      fail(
        'formulaValue',
        `BillBoard rows hold values only: "${variable}" = "${value}" ${reason}. Use a concrete value (units and a short parenthetical note are allowed), not a formula or equation.`,
      )
    }
    rows.push({ variable, value })
  }
  if (rows.length === 0) fail('emptyCard', 'a BillBoard card needs at least one variable/value row')
  return rows
}

function demoValidateDecisionForSign(chapterId: string, decision: Decision): void {
  const action = (decision.action ?? '').trim()
  const resolved = demoResolvedMandates()
  if (action === 'sign_card') {
    const title = demoDecisionCardTitle(decision)
    if (!title) fail('badCardProposal', 'a sign_card decision needs a card title in its parameters')
    const found = demoFindCard(chapterId, title)
    if (!found) {
      fail('cardChanged', `BillBoard card "${title}" is no longer on the board; propose the signature again.`)
    }
    const values: CardRow[] = (decision.values ?? []).map((pair) => ({
      variable: pair.name,
      value: pair.value,
    }))
    if (values.length === 0) fail('emptyCard', 'a BillBoard card needs at least one variable/value row')
    if (!demoRowsEquivalent(found.card.rows, values)) {
      fail(
        'cardChanged',
        `BillBoard card "${title}" changed after the signature was proposed; delete the proposal and propose it again.`,
      )
    }
    const others = new Map(resolved.active)
    others.delete(found.key)
    for (const row of values) {
      const key = demoNormVar(row.variable)
      for (const mandate of others.values()) {
        const match = mandate.rows.find((item) => demoNormVar(item.variable) === key)
        if (match && !demoValueEquivalent(row.value, match.value)) {
          demoCustomConflict(mandate.title, match.variable, match.value, row.value)
        }
      }
    }
    demoCleanRows(values)
    const prose = demoBlockingProseConflicts(chapterId, title, values)
    if (prose.length > 0) fail('billboardConflict', demoConflictMessage(title, prose))
    const code = demoCodeConflicts(chapterId, title, values)
    if (code.length > 0) {
      fail(
        'billboardConflict',
        `BillBoard card "${title}" conflicts with ${code.length} code value${code.length === 1 ? '' : 's'}: ${code[0].file}${code[0].line ? `:${code[0].line}` : ''} — ${code[0].variable} = ${code[0].found} (card expects ${code[0].mandated}). Resolve the conflicts, then re-scan and sign the card.`,
      )
    }
    return
  }
  if (action === 'retire_card') {
    const title = demoDecisionCardTitle(decision)
    if (!title) fail('badCardProposal', 'a retire_card decision needs a card title in its parameters')
    if (!resolved.active.has(demoNormTitle(title))) {
      fail('cardChanged', `BillBoard card "${title}" has no active mandate to retire.`)
    }
    return
  }
  if (resolved.active.size === 0) return
  demoCheckValues(decision.values ?? [], resolved.active)
  const parameters = decision.parameters ?? '{}'
  try {
    const parsed = JSON.parse(parameters)
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
      demoWalkParameters(parsed, null, resolved.active, { active: resolved.active })
    } else {
      const conflict = demoScanText(chapterId, parameters, 'parameters')[0]
      if (conflict) demoCustomConflict(conflict.card, conflict.variable, conflict.mandated, conflict.found)
    }
  } catch {
    const conflict = demoScanText(chapterId, parameters, 'parameters')[0]
    if (conflict) demoCustomConflict(conflict.card, conflict.variable, conflict.mandated, conflict.found)
  }
}

// A fake `window.__TAURI_INTERNALS__.invoke`, which is all `invoke()` needs.
;(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
  async invoke(command: string, args: Record<string, unknown> = {}) {
    switch (command) {
      case 'open_study':
        return index
      case 'create_chapter': {
        const root = String(args.root ?? index.root).replace(/\/$/, '')
        const requested = args.folder == null ? '' : String(args.folder).trim()
        let id = requested
        if (!id) {
          let max = 0
          for (const chapter of index.chapters) {
            const match = /(\d+)$/.exec(chapter.id)
            if (match) max = Math.max(max, Number(match[1]))
          }
          id = `chapter-${String(max + 1).padStart(2, '0')}`
        }
        if (
          id.startsWith('.') ||
          id === '_site' ||
          id.includes('/') ||
          id.includes('\\')
        ) {
          fail('badChapterName', 'The chapter folder name must be a single non-hidden folder name.')
        }
        if (index.chapters.some((chapter) => chapter.id === id)) {
          fail('chapterExists', `A folder named ${id} already exists in this study.`)
        }
        const title =
          args.title == null || String(args.title).trim() === ''
            ? id
            : String(args.title).trim()
        const match = /(\d+)$/.exec(id)
        const entry = {
          id,
          ordinal: match ? Number(match[1]) : index.chapters.length + 1,
          path: `${root}/${id}`,
          title,
          status: { state: 'valid' as const },
        }
        index.chapters.push(entry)
        index.chapters.sort((a, b) => a.ordinal - b.ordinal || a.id.localeCompare(b.id))
        const templates: Record<string, string> = {
          instruct: `---\ntitle: "${title}"\n---\n\n# Instructions\n\nWrite the chapter instructions here.\n`,
          decisions: '',
          scratchpad: '# ScratchPad\n\n',
          results: '# Results\n\n',
          draft: '# Draft\n\n',
          publish: '# Publish\n\n',
          present: '# Present\n\n',
        }
        for (const [stage, text] of Object.entries(templates) as [Stage, string][]) {
          files.set(`${id}::${stage}`, {
            path: `${entry.path}/${stage}.qmd`,
            stage,
            text,
            bytes: byteLength(text),
            modifiedAtMs: Date.now(),
            fingerprint: `demo-${id}-${stage}`,
          })
        }
        return structuredClone(entry)
      }
      case 'initial_study':
        return null
      case 'app_info':
        return { name: 'NumTacStudio', version: '0.1.0', schemaVersion: '1' }
      case 'start_preview_server':
        // Empty base URL: the Vite dev server mirrors the Rust plot routes.
        return { port: 0, baseUrl: '' }
      case 'stop_preview_server':
        return null

      case 'read_stage_file': {
        const key = `${chapterIdOf(String(args.chapterPath))}::${String(args.stage)}`
        const file = files.get(key)
        if (!file) fail('notFound', `the demo backend has no fixture for ${key}`)
        return { ...file }
      }

      case 'audit_web_edit': {
        // Deliberately slow: the QA must be able to switch stages while an
        // audit is in flight, which is when a duplicate block could appear.
        await new Promise((resolve) => setTimeout(resolve, 250))
        const chapterId = chapterIdOf(String(args.chapterPath))
        const beforeText = String(args.before ?? '')
        const afterText = String(args.after ?? '')
        demoAudits.push({
          chapterId,
          stage: String(args.stage),
          session: String(args.session),
          before: beforeText,
          after: afterText,
        })
        const splitLines = (text: string) => {
          if (!text) return [] as string[]
          const out = text.split('\n')
          if (text.endsWith('\n')) out.pop()
          return out
        }
        const old = splitLines(beforeText)
        const next = splitLines(afterText)
        let prefix = 0
        while (prefix < old.length && prefix < next.length && old[prefix] === next[prefix]) prefix += 1
        let suffix = 0
        while (
          suffix < old.length - prefix &&
          suffix < next.length - prefix &&
          old[old.length - 1 - suffix] === next[next.length - 1 - suffix]
        ) suffix += 1
        const changed = next.slice(prefix, next.length - suffix).join('\n')
        const conflicts = demoScanText(chapterId, changed, `${String(args.stage)}.qmd`)
        for (const conflict of conflicts) conflict.line += prefix
        return {
          block: '### Agent demo [web edit]',
          fingerprint: nextFingerprint(),
          conflicts,
        }
      }

      case 'billboard_read':
        return demoReadBillboard(chapterIdOf(String(args.chapterPath)))

      case 'billboard_add_card': {
        const chapterId = chapterIdOf(String(args.chapterPath))
        const board = demoBoard(chapterId)
        const title = String(args.title ?? '').trim()
        if (!title) fail('emptyTitle', 'a BillBoard card needs a title')
        const rows = demoCleanRows(args.rows)
        const key = demoNormTitle(title)
        for (const section of board.sections) {
          for (const card of section.cards) {
            if (demoNormTitle(card.title) === key) {
              fail('duplicateCardTitle', `a BillBoard card titled "${title}" already exists`)
            }
          }
        }
        const section = demoEnsureSection(chapterId, String(args.section ?? 'General'))
        const source = args.source == null ? null : String(args.source).trim() || null
        section.cards.push({ title, rows, source })
        board.exists = true
        return demoReadBillboard(chapterId)
      }

      case 'billboard_update_card': {
        const chapterId = chapterIdOf(String(args.chapterPath))
        const title = String(args.title ?? '').trim()
        const rows = demoCleanRows(args.rows)
        const found = demoFindCard(chapterId, title)
        if (!found) fail('unknownCard', `no BillBoard card titled "${title}"`)
        if (found.card.error) fail('malformedCard', found.card.error)
        const revise = Boolean(args.revise)
        const { active } = demoResolvedMandates()
        const signed = active.has(found.key)
        if (signed && !revise) {
          fail(
            'cardSigned',
            'this card has a signed mandate; use Revise to change its rows and propose a new signature',
          )
        }
        const requestedTitle = args.newTitle == null ? '' : String(args.newTitle).trim()
        if (requestedTitle && demoNormTitle(requestedTitle) !== found.key) {
          if (signed) {
            fail(
              'cardSigned',
              "a signed card's title is its identity; retire it and create a new card to change the title",
            )
          }
          const newKey = demoNormTitle(requestedTitle)
          for (const section of demoBoard(chapterId).sections) {
            for (const card of section.cards) {
              if (card === found.card) continue
              if (demoNormTitle(card.title) === newKey) {
                fail('duplicateCardTitle', `a BillBoard card titled "${requestedTitle}" already exists`)
              }
            }
          }
          found.card.title = requestedTitle
        }
        found.card.rows = rows
        return demoReadBillboard(chapterId)
      }

      case 'billboard_remove_card': {
        const chapterId = chapterIdOf(String(args.chapterPath))
        const title = String(args.title ?? '').trim()
        const found = demoFindCard(chapterId, title)
        if (!found) fail('unknownCard', `no BillBoard card titled "${title}"`)
        const { active } = demoResolvedMandates()
        if (active.has(found.key)) {
          fail(
            'cardMandated',
            'this card has an active mandate; retire it through a Decision before removing it',
          )
        }
        found.section.cards.splice(found.index, 1)
        return demoReadBillboard(chapterId)
      }

      case 'billboard_restore_card': {
        const chapterId = chapterIdOf(String(args.chapterPath))
        const title = String(args.title ?? '').trim()
        const { active } = demoResolvedMandates()
        const mandate = active.get(demoNormTitle(title))
        if (!mandate) {
          fail('noMandate', `BillBoard card "${title}" has no active mandate to restore`)
        }
        const found = demoFindCard(chapterId, title)
        if (found) {
          found.card.title = mandate.title
          found.card.rows = mandate.rows.map((row) => ({ ...row }))
          found.card.error = null
        } else {
          const section = demoEnsureSection(chapterId, 'Recovered')
          section.cards.push({
            title: mandate.title,
            rows: mandate.rows.map((row) => ({ ...row })),
            source: null,
          })
        }
        return demoReadBillboard(chapterId)
      }

      case 'billboard_move_card': {
        const chapterId = chapterIdOf(String(args.chapterPath))
        const title = String(args.title ?? '').trim()
        const found = demoFindCard(chapterId, title)
        if (!found) fail('unknownCard', `no BillBoard card titled "${title}"`)
        found.section.cards.splice(found.index, 1)
        const target = demoEnsureSection(chapterId, String(args.section ?? 'General'))
        const index = Math.max(0, Math.min(Number(args.index ?? 0), target.cards.length))
        target.cards.splice(index, 0, found.card)
        return demoReadBillboard(chapterId)
      }

      case 'billboard_move_section': {
        const chapterId = chapterIdOf(String(args.chapterPath))
        const board = demoBoard(chapterId)
        const key = demoNormTitle(String(args.title ?? ''))
        const from = board.sections.findIndex((section) => demoNormTitle(section.title) === key)
        if (from < 0) fail('unknownSection', `no BillBoard section "${String(args.title ?? '')}"`)
        const [section] = board.sections.splice(from, 1)
        const to = Math.max(0, Math.min(Number(args.index ?? 0), board.sections.length))
        board.sections.splice(to, 0, section)
        return demoReadBillboard(chapterId)
      }

      case 'billboard_propose_sign': {
        const chapterId = chapterIdOf(String(args.chapterPath))
        const title = String(args.title ?? '').trim()
        const found = demoFindCard(chapterId, title)
        if (!found) fail('unknownCard', `no BillBoard card titled "${title}"`)
        if (found.card.error) fail('malformedCard', found.card.error)
        const rows = demoCleanRows(found.card.rows)
        const { active } = demoResolvedMandates()
        const current = active.get(found.key)
        if (current && demoRowsEquivalent(current.rows, rows)) {
          fail('cardAlreadySigned', 'this exact card is already signed and in force')
        }
        for (const row of rows) {
          const key = demoNormVar(row.variable)
          for (const mandate of active.values()) {
            if (demoNormTitle(mandate.title) === found.key) continue
            const match = mandate.rows.find((item) => demoNormVar(item.variable) === key)
            if (match && !demoValueEquivalent(row.value, match.value)) {
              demoCustomConflict(mandate.title, match.variable, match.value, row.value)
            }
          }
        }
        const prose = demoBlockingProseConflicts(chapterId, found.card.title, rows)
        if (prose.length > 0) {
          fail('billboardConflict', demoConflictMessage(found.card.title, prose))
        }
        const code = demoCodeConflicts(chapterId, found.card.title, rows)
        if (code.length > 0) {
          fail(
            'billboardConflict',
            `BillBoard card "${found.card.title}" conflicts with ${code.length} code value${code.length === 1 ? '' : 's'}: ${code[0].file}${code[0].line ? `:${code[0].line}` : ''} — ${code[0].variable} = ${code[0].found} (card expects ${code[0].mandated}). Resolve the conflicts, then re-scan and sign the card.`,
          )
        }
        const decision = demoLifecycleProposal(
          'sign_card',
          found.card.title,
          rows,
          "Put this card's variables and values in force for every agent and run.",
        )
        return {
          decision: { ...decision },
          view: demoReadBillboard(chapterId),
        } satisfies CardProposalResult
      }

      case 'billboard_check_sign': {
        const chapterId = chapterIdOf(String(args.chapterPath))
        const title = String(args.title ?? '').trim()
        const found = demoFindCard(chapterId, title)
        if (!found) fail('unknownCard', `no BillBoard card titled "${title}"`)
        if (found.card.error) fail('malformedCard', found.card.error)
        const rows = demoCleanRows(found.card.rows)
        const prose = demoBlockingProseConflicts(chapterId, found.card.title, rows)
        const cacheKey = demoCodeScanCacheKey(chapterId, found.card.title, rows)
        let code = demoCodeScanCache.get(cacheKey)
        if (!code) {
          demoCodeScanCount += 1
          if (demoCodeScanDelayMs > 0) {
            await new Promise((resolve) => setTimeout(resolve, demoCodeScanDelayMs))
          }
          code = demoCodeConflicts(chapterId, found.card.title, rows)
          demoCodeScanCache.set(cacheKey, code)
        }
        const clean = prose.length === 0 && code.length === 0
        return {
          title: found.card.title,
          rows,
          prose,
          code,
          clean,
          draft: clean ? '' : demoResolutionDraft(found.card.title, rows, prose, code),
        } satisfies CardConflictReport
      }

      case 'billboard_propose_retire': {
        const chapterId = chapterIdOf(String(args.chapterPath))
        const title = String(args.title ?? '').trim()
        const { active } = demoResolvedMandates()
        const mandate = active.get(demoNormTitle(title))
        if (!mandate) {
          fail('noMandate', `BillBoard card "${title}" has no active mandate to retire`)
        }
        const decision = demoLifecycleProposal(
          'retire_card',
          mandate.title,
          [],
          'Take this card out of force for agents and runs.',
        )
        return {
          decision: { ...decision },
          view: demoReadBillboard(chapterId),
        } satisfies CardRetireResult
      }

      case 'billboard_mandates': {
        const { active } = demoResolvedMandates()
        const mandates: CardMandate[] = [...active.values()].map((mandate) => ({
          title: mandate.title,
          rows: mandate.rows.map((row) => ({ ...row })),
          decisionId: mandate.decisionId,
          signedBy: mandate.signedBy,
          signedAt: mandate.signedAt,
        }))
        return mandates
      }

      case 'billboard_generate_card': {
        await new Promise((resolve) => setTimeout(resolve, 220))
        const selection = String(args.selection ?? '').trim()
        if (!selection) {
          fail('emptySelection', 'select a passage or place the cursor on a line before creating a card')
        }
        const rows: CardRow[] = []
        for (const line of selection.split('\n')) {
          const cleaned = line.replace(/^[\s>*-]+/, '').trim()
          const match = /^(.+?)\s*(?::=|→|->|=|is set to)\s*(.+)$/i.exec(cleaned)
          if (!match) continue
          let variable = match[1].trim().replace(/^[`$*]+|[`$*]+$/g, '').trim()
          if (!variable || variable.length > 40) continue
          if (variable.split(/\s+/).length > 2) continue
          const rest = match[2].trim()
          const numeric = /^([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)(?:\s*([A-Za-zµ°%/π][A-Za-zµ°%/^0-9π]*))?/.exec(rest)
          const value = numeric
            ? numeric[2]
              ? `${numeric[1]} ${numeric[2]}`
              : numeric[1]
            : (rest.replace(/^[`$*]+/, '').split(/[\s,;)]/)[0] ?? '').replace(/[`$*.,;]+$/, '')
          if (!value) continue
          rows.push({ variable, value })
        }
        if (rows.length === 0) {
          fail('emptyCardDraft', 'the card agent found no variable/value pair in the selection')
        }
        return {
          title: 'Selection card',
          rows,
          source: `${String(args.stage ?? 'instruct')}.qmd`,
        }
      }

      case 'save_stage_file': {
        const key = `${chapterIdOf(String(args.chapterPath))}::${String(args.stage)}`
        const file = files.get(key)
        if (!file) fail('notFound', `the demo backend has no fixture for ${key}`)
        if (file.fingerprint !== args.expectedFingerprint) {
          fail('conflict', 'the file changed on disk since it was opened; reload it before saving')
        }
        const text = String(args.text)
        const saved: StageFile = {
          ...file,
          text,
          bytes: byteLength(text),
          modifiedAtMs: Date.now(),
          fingerprint: nextFingerprint(),
        }
        files.set(key, saved)
        return { file: { ...saved }, provenance: null }
      }

      case 'parameter_index':
        return demoParameterIndex(chapterIdOf(String(args.chapterPath)))

      case 'parameter_index_status':
        return demoIndexStatus()

      case 'index_parameters': {
        for (const block of decisionBlocksState) {
          if (!block.id || (block.values ?? []).length > 0) continue
          if (demoInferred.has(block.id)) continue
          demoInferred.set(block.id, demoInferBlock(block))
        }
        return demoIndexStatus()
      }

      case 'list_decisions':
        return demoSummariseDecisions()

      case 'list_decision_blocks':
        return structuredClone(decisionBlocksState)

      case 'list_executions':
        return structuredClone(executionsState)

      case 'complete_decision': {
        const decision = decisionsState.find((entry) => entry.id === args.id)
        if (!decision) fail('unknownDecision', `no decision with id ${String(args.id)}`)
        if (decision.status !== 'SIGNED') {
          fail('notSigned', `decision ${String(args.id)} is ${decision.status}`)
        }
        const id = decision.id ?? ''
        if (!executionsState.some((entry) => entry.decisionId === id && entry.kind === 'completed')) {
          executionsState.push({
            kind: 'completed',
            timestamp: demoStamp(),
            status: 'ok',
            decisionId: id,
            line: executionsState.length + 1,
            agent: null,
            model: null,
            task: null,
            command: null,
            exitCode: null,
            durationMs: null,
            cost: null,
            toolCalls: [],
            output: String(args.note ?? ''),
            stderr: '',
          })
        }
        return structuredClone(decision)
      }

      case 'decide': {
        const decision = decisionsState.find((entry) => entry.id === args.decisionId)
        if (!decision) fail('unknownDecision', `no decision with id ${String(args.decisionId)}`)
        const nextStatus = String(args.status)
        if (nextStatus === 'SIGNED') {
          const chapterId = chapterIdOf(String(args.chapterPath ?? '/demo/chapter-01'))
          demoValidateDecisionForSign(chapterId, decision)
        }

        const stamp = demoStamp()
        decision.status = String(args.status)
        decision.verified = true
        decision.historyCount += 1
        decision.signature = `demo-${decision.historyCount}`
        decision.signedBy = 'demo'
        decision.signedAt = stamp
        decision.timestamp = stamp
        const heading = decision.kind === 'surprise' ? 'Surprise' : 'Decision'
        appendWorkbenchBlock(
          `## ${heading} ${stamp} [${decision.status}]\n- kind: ${decision.kind}\n- id: ${decision.id}\n- action: ${decision.action ?? ''}\n- parameters: ${decision.parameters ?? '{}'}\n- signature: demo-${decision.historyCount}\n- signed-by: demo\n- signed-at: ${stamp}`,
        )
        // The log appends a new block; the old one keeps its own status.
        decisionBlocksState.push({ ...decision })
        return { ...decision }
      }

      case 'edit_decision': {
        const index = decisionsState.findIndex((entry) => entry.id === args.id)
        if (index < 0) fail('unknownDecision', `no decision with id ${String(args.id)}`)
        const decision = decisionsState[index]
        if (executionsState.some((entry) => entry.decisionId === decision.id)) {
          fail('executedDecision', 'an executed decision cannot be edited')
        }
        const oldAction = (decision.action ?? '').trim()
        if (oldAction === 'sign_card' || oldAction === 'retire_card') {
          fail(
            'mandateDecisionLocked',
            'BillBoard sign_card and retire_card decisions are locked; propose a new one from BillBoard instead.',
          )
        }
        const stamp = demoStamp()
        const heading = `## Decision ${stamp} [PROPOSED]`
        const action = String(args.action)
        const parameters = String(args.parameters)
        const text = String(args.text).trim()
        const details = String(args.details ?? '').trim()
        const values = (Array.isArray(args.values) ? args.values : [])
          .map((pair) => ({
            name: String((pair as ValuePair).name ?? '').trim(),
            value: String((pair as ValuePair).value ?? '').trim(),
          }))
          .filter((pair) => pair.name && pair.value)
        const block = `${heading}\n- kind: ${decision.kind}\n- id: ${decision.id}\n- action: ${action}\n- parameters: ${parameters}${text ? `\n\n${text}` : ''}${details ? `\n\n### Details\n\n${details}` : ''}${
            values.length > 0
              ? `\n\n### Values\n\n${values.map((pair) => `- ${pair.name} = ${pair.value}`).join('\n')}`
              : ''
          }`
        const edited: Decision = {
          ...decision,
          heading,
          timestamp: stamp,
          status: 'PROPOSED',
          action,
          parameters,
          what: String(args.what ?? action),
          why: String(args.why ?? '') || null,
          details: details || null,
          outcome: null,
          values,
          signature: null,
          signedBy: null,
          signedAt: null,
          verified: false,
          historyCount: 1,
          raw: block,
        }
        decisionsState[index] = edited
        // The backend deletes the old block and appends the rewritten one.
        demoInferred.delete(edited.id ?? '')
        decisionBlocksState = decisionBlocksState.filter((b) => b.id !== edited.id)
        decisionBlocksState.push({ ...edited })
        const key = 'chapter-01::decisions'
        const file = files.get(key)
        if (file && decision.raw) {
          const next = file.text.replace(decision.raw, block)
          files.set(key, {
            ...file,
            text: next,
            bytes: byteLength(next),
            modifiedAtMs: Date.now(),
            fingerprint: nextFingerprint(),
          })
        }
        return { ...edited }
      }

      case 'delete_entry': {
        const index = decisionsState.findIndex((entry) => entry.id === args.decisionId)
        if (index < 0) {
          fail('unknownDecision', `no decision with id ${String(args.decisionId)}`)
        }
        const decision = decisionsState[index]
        const signed =
          Boolean(decision.signature) ||
          ['SIGNED', 'REJECTED', 'DEFERRED', 'POSTPONED'].includes(decision.status)
        if (signed) {
          fail('signedDecision', 'a signed entry cannot be deleted')
        }
        if (executionsState.some((entry) => entry.decisionId === decision.id)) {
          fail('executedDecision', 'an executed entry cannot be deleted')
        }
        decisionsState.splice(index, 1)
        demoInferred.delete(decision.id ?? '')
        decisionBlocksState = decisionBlocksState.filter((b) => b.id !== decision.id)
        const key = 'chapter-01::decisions'
        const file = files.get(key)
        if (file && decision.raw) {
          const text = file.text
            .replace(`${decision.raw}\n\n`, '')
            .replace(`${decision.raw}\n`, '')
          files.set(key, {
            ...file,
            text,
            bytes: byteLength(text),
            modifiedAtMs: Date.now(),
            fingerprint: nextFingerprint(),
          })
        }
        return { ...decision }
      }

      case 'run_decision': {
        const decision = decisionsState.find((entry) => entry.id === args.decisionId)
        if (!decision) fail('unknownDecision', `no decision with id ${String(args.decisionId)}`)
        if (decision.status !== 'SIGNED' || !decision.verified) {
          fail('notSigned', 'only a verified SIGNED decision can run')
        }

        const stamp = demoStamp()
        appendWorkbenchBlock(
          `### Run ${stamp} [ok]\n- decision: ${decision.id}\n- command: bash code/echo.sh\n- exit-code: 0\n- duration-ms: 12\n- sandbox: none\n\n~~~text\nNumTacStudio smoke test\nchapter: chapter-01\n~~~`,
        )
        executionsState.push({
          kind: 'run',
          timestamp: stamp,
          status: 'ok',
          decisionId: decision.id ?? '',
          line: executionsState.length + 1,
          agent: null,
          model: null,
          task: null,
          command: 'bash code/echo.sh',
          exitCode: 0,
          durationMs: 12,
          cost: null,
          toolCalls: [],
          output: 'NumTacStudio smoke test\nchapter: chapter-01',
          stderr: '',
        })
        return {
          decisionId: decision.id,
          command: 'bash code/echo.sh',
          exitCode: 0,
          timedOut: false,
          durationMs: 12,
          stdout: 'NumTacStudio smoke test\nchapter: chapter-01\n',
          stderr: '',
          truncated: false,
          sandbox: 'none',
        }
      }

      case 'agent_insert': {
        // Keep the "Drafting…" state visible long enough to inspect it.
        await new Promise((resolve) => setTimeout(resolve, 1200))

        const instruction = String(args.instruction ?? '').trim()
        if (!instruction) fail('emptyTask', 'write an instruction for the agent first')

        const stage = String(args.stage ?? 'instruct')
        const agent = String(args.agent ?? 'opencode')
        const model = args.model ? String(args.model) : null
        const id = Math.random().toString(16).slice(2, 10)
        const stamp = demoStamp()
        const parameters = JSON.stringify({
          agent,
          model,
          mode: 'insert',
          stage,
          task: instruction,
          timeout_seconds: 300,
        })

        const decision: Decision = {
          kind: 'decision',
          id,
          heading: `## Decision ${stamp} [SIGNED]`,
          timestamp: stamp,
          status: 'SIGNED',
          action: `Insert into ${stage}: ${instruction}`,
          parameters,
          what: `Insert into ${stage}: ${instruction}`,
          why: null,
          details: null,
          outcome: null,
          values: [],
          signature: `demo-${id}`,
          signedBy: 'demo',
          signedAt: stamp,
          line: 0,
          raw: '',
          verified: true,
          historyCount: 1,
        }
        decisionsState.push(decision)
        appendWorkbenchBlock(
          `## Decision ${stamp} [SIGNED]\n- id: ${id}\n- action: ${decision.action}\n- parameters: ${parameters}\n- signature: demo-${id}\n- signed-by: demo\n- signed-at: ${stamp}`,
        )

        const insertion =
          '## Why $Re_\\tau = 180$\n\n' +
          'The friction Reynolds number $Re_\\tau = u_\\tau \\delta / \\nu$ sets the scale separation of the channel. ' +
          'At $Re_\\tau = 180$ the near-wall cycle is resolved by the M2 mesh: the first cell stays inside $y^+ < 1$ while the run remains cheap enough to repeat.\n\n' +
          'The reference profiles come from `data/re180-profile.csv`, digitised from Moser, Kim & Mansour (1999).'

        const run = {
          decisionId: id,
          agent,
          model,
          task: instruction,
          exitCode: 0,
          timedOut: false,
          durationMs: 12400,
          toolCalls: [],
          output: insertion,
          stderr: '',
          cost: 0.0086,
          truncated: false,
        }

        appendWorkbenchBlock(
          `### Agent ${stamp} [insert ok]\n- decision: ${id}\n- agent: ${agent}\n- model: ${model ?? 'default'}\n- stage: ${stage}.qmd\n- instruction: ${instruction}\n- exit-code: 0\n- duration-ms: 12400\n- chars: ${insertion.length}\n- cost: 0.0086\n\n#### Inserted at the cursor\n\n~~~markdown\n${insertion}\n~~~`,
        )

        executionsState.push({
          kind: 'agent',
          timestamp: stamp,
          status: 'insert ok',
          decisionId: id,
          line: executionsState.length + 1,
          agent,
          model,
          task: instruction,
          command: null,
          exitCode: 0,
          durationMs: 12400,
          cost: 0.0086,
          toolCalls: [],
          output: insertion,
          stderr: '',
        })

        return { decision: { ...decision }, run, insertion }
      }

      case 'insert_start': {
        const instruction = String(args.instruction ?? '').trim()
        if (!instruction) fail('emptyTask', 'write an instruction for the agent first')
        const stage = String(args.stage ?? 'instruct')
        const id = Math.random().toString(16).slice(2, 10)
        const stamp = demoStamp()
        const parameters = JSON.stringify({
          agent: 'opencode',
          model: null,
          mode: 'insert',
          stage,
          task: instruction,
          timeout_seconds: 300,
        })
        const decision: Decision = {
          kind: 'decision',
          id,
          heading: `## Decision ${stamp} [SIGNED]`,
          timestamp: stamp,
          status: 'SIGNED',
          action: `Insert into ${stage}: ${instruction}`,
          parameters,
          what: `Insert into ${stage}: ${instruction}`,
          why: null,
          details: null,
          outcome: null,
          values: [],
          signature: `demo-${id}`,
          signedBy: 'demo',
          signedAt: stamp,
          line: 0,
          raw: '',
          verified: true,
          historyCount: 1,
        }
        decisionsState.push(decision)
        decisionBlocksState.push({ ...decision })
        appendWorkbenchBlock(
          `## Decision ${stamp} [SIGNED]\n- id: ${id}\n- action: ${decision.action}\n- parameters: ${parameters}\n- signature: demo-${id}\n- signed-by: demo\n- signed-at: ${stamp}`,
        )
        demoInsert = { id, startedAt: Date.now(), cancelled: false }
        return demoInsertView()
      }

      case 'insert_run':
        return demoInsertView()

      case 'insert_cancel': {
        if (!demoInsert) return false
        demoInsert.cancelled = true
        return true
      }

      case 'dispatch_agent': {
        // Keep the spinner visible long enough to inspect it in the harness.
        await new Promise((resolve) => setTimeout(resolve, 1400))

        const text = String(args.task ?? '').trim()
        if (!text) fail('emptyTask', 'write a task for the agent first')

        const agent = String(args.agent ?? 'opencode')
        const model = args.model ? String(args.model) : null
        const id = Math.random().toString(16).slice(2, 10)
        const stamp = demoStamp()
        const parameters = JSON.stringify({
          agent,
          model,
          task: text,
          timeout_seconds: 900,
        })

        const decision: Decision = {
          kind: 'decision',
          id,
          heading: `## Decision ${stamp} [SIGNED]`,
          timestamp: stamp,
          status: 'SIGNED',
          action: text.replace(/\s+/g, ' ').slice(0, 120),
          parameters,
          what: text.replace(/\s+/g, ' ').slice(0, 120),
          why: null,
          details: null,
          outcome: null,
          values: [],
          signature: `demo-${id}`,
          signedBy: 'demo',
          signedAt: stamp,
          line: 0,
          raw: '',
          verified: true,
          historyCount: 1,
        }
        decisionsState.push(decision)
        appendWorkbenchBlock(
          `## Decision ${stamp} [SIGNED]\n- id: ${id}\n- action: ${decision.action}\n- parameters: ${parameters}\n- signature: demo-${id}\n- signed-by: demo\n- signed-at: ${stamp}`,
        )

        const toolCalls = [
          {
            tool: 'read',
            status: 'completed',
            input: 'results.qmd',
            output: '1.2 kB read',
          },
          {
            tool: 'read',
            status: 'completed',
            input: 'data/Re180.prof',
            output: '48 rows × 4 columns',
          },
          {
            tool: 'edit',
            status: 'completed',
            input: 'draft.qmd',
            output: '1 hunk applied',
          },
          {
            tool: 'shell',
            status: 'completed',
            input: 'ls -1 plots',
            output: 'velocity-profile.html',
          },
        ]

        const run = {
          decisionId: id,
          agent,
          model,
          task: text,
          exitCode: 0,
          timedOut: false,
          durationMs: 18400,
          toolCalls,
          output:
            'I read the brief and the chapter documents. results.qmd already cites data/Re180.prof and plots/velocity-profile.html. I added a draft paragraph to draft.qmd that compares the computed profile with Moser et al. (1999) and kept the existing captions intact. Nothing outside the chapter was touched.',
          stderr: '',
          cost: 0.0412,
          truncated: false,
        }

        appendWorkbenchBlock(
          `### Agent ${stamp} [ok]\n- decision: ${id}\n- agent: ${agent}\n- model: ${model ?? 'default'}\n- task: ${decision.action}\n- exit-code: 0\n- duration-ms: 18400\n- tool-calls: ${toolCalls.length}\n- cost: 0.0412\n\n#### Tool calls\n\n${toolCalls
            .map((call) => `- \`${call.tool}\` [${call.status}] ${call.input} → ${call.output}`)
            .join('\n')}\n\n#### Output\n\n~~~text\n${run.output}\n~~~`,
        )

        executionsState.push({
          kind: 'agent',
          timestamp: stamp,
          status: 'ok',
          decisionId: id,
          line: executionsState.length + 1,
          agent,
          model,
          task: decision.action,
          command: null,
          exitCode: 0,
          durationMs: 18400,
          cost: 0.0412,
          toolCalls,
          output: run.output,
          stderr: '',
        })

        return { decision: { ...decision }, run }
      }

      case 'run_agent': {
        await new Promise((resolve) => setTimeout(resolve, 1200))

        const id = String(args.decisionId ?? '')
        const decision = decisionsState.find((entry) => entry.id === id)
        if (!decision) fail('unknownDecision', `no decision with id ${id}`)
        if (decision.status !== 'SIGNED' || !decision.verified) {
          fail('notSigned', 'only a verified SIGNED decision can run')
        }

        const stamp = demoStamp()
        const task = decision.action ?? 'Run the decision'
        const toolCalls = [
          {
            tool: 'read',
            status: 'completed',
            input: 'instruct.qmd',
            output: 'chapter brief',
          },
          {
            tool: 'edit',
            status: 'completed',
            input: 'code/run.py',
            output: '1 hunk applied',
          },
        ]
        const output =
          `Updated the chapter for **${task}**.\n\n` +
          'The build agent applied the decision and recorded this post-execute entry. ' +
          'Review the diff under code/, data/ and plots/ before the next run.'

        executionsState.push({
          kind: 'agent',
          timestamp: stamp,
          status: 'ok',
          decisionId: id,
          line: executionsState.length + 1,
          agent: 'opencode',
          model: null,
          task,
          command: null,
          exitCode: 0,
          durationMs: 1200,
          cost: 0.0009,
          toolCalls,
          output,
          stderr: '',
        })

        appendWorkbenchBlock(
          `### Agent ${stamp} [ok]\n- decision: ${id}\n- agent: opencode\n- model: default\n- task: ${task}\n- exit-code: 0\n- duration-ms: 1200\n- tool-calls: 2\n- cost: 0.0009\n\n#### Tool calls\n\n- \`read\` [completed] instruct.qmd → chapter brief\n- \`edit\` [completed] code/run.py → 1 hunk applied\n\n#### Output\n\n~~~text\n${output}\n~~~`,
        )

        return {
          decisionId: id,
          agent: 'opencode',
          model: null,
          task,
          exitCode: 0,
          timedOut: false,
          durationMs: 1200,
          toolCalls,
          output,
          stderr: '',
          cost: 0.0009,
          truncated: false,
        }
      }

      case 'agent_run_view':
        return structuredClone(
          demoAgentRun ?? demoIdleAgentRun(String(args.chapterPath)),
        )

      case 'start_agent_queue': {
        const chapterPath = String(args.chapterPath)
        const ids = Array.isArray(args.decisionIds)
          ? (args.decisionIds as string[])
          : []
        const decisions = ids
          .map((id) => decisionsState.find((entry) => entry.id === id))
          .filter((entry): entry is Decision => Boolean(entry))
        if (decisions.length === 0) {
          fail('emptyQueue', 'there is no signed decision to execute')
        }

        demoBeginAgentRun(
          chapterPath,
          decisions,
          `Execute ${decisions.length} signed decision(s).`,
        )
        // A decision whose job is still queued or running is checked, not run.
        const waitingJob = [...executionsState]
          .reverse()
          .find(
            (entry) =>
              entry.kind === 'job' &&
              (entry.status === 'pending' || entry.status === 'running') &&
              decisions.some((decision) => decision.id === entry.decisionId),
          )
        if (waitingJob) {
          const laterCheck = (ms: number, fn: () => void) =>
            setTimeout(() => {
              if (!demoAgentCancelled) fn()
            }, ms)
          laterCheck(300, () => {
            if (!demoAgentRun) return
            const item = demoAgentRun.queue[0]
            if (item) item.status = 'running'
            demoAgentRun.currentDecision = waitingJob.decisionId
            demoPushAgent('phase', `Checking job ${waitingJob.jobId}`, '')
          })
          laterCheck(700, () => {
            if (!demoAgentRun) return
            const next = waitingJob.status === 'pending' ? 'running' : 'completed'
            executionsState.push({
              ...waitingJob,
              status: next,
              timestamp: demoStamp(),
              line: executionsState.length + 1,
            })
            const item = demoAgentRun.queue[0]
            if (item) item.status = next
            demoPushAgent('status', `Job ${waitingJob.jobId}: ${next}`, '')
            demoFinishAgent('done', 'Done')
          })
          return structuredClone(demoAgentRun)
        }

        if (new URLSearchParams(location.search).get('fail') === '1') {
          setTimeout(() => {
            if (!demoAgentRun) return
            demoAgentRun.error =
              `Decision ${decisions[0]?.id} failed (exit 1): ` +
              'Model unavailable: no-such-provider/no-such-model; the remaining signed decisions stay queued.'
            demoPushAgent('error', 'Execution failed', demoAgentRun.error)
            demoFinishAgent('failed', 'Failed')
          }, 500)
          return structuredClone(demoAgentRun)
        }
        const later = (ms: number, fn: () => void) =>
          setTimeout(() => {
            if (!demoAgentCancelled) fn()
          }, ms)

        later(250, () => {
          if (!demoAgentRun) return
          const first = demoAgentRun.queue[0]
          if (first) {
            first.status = 'running'
            demoAgentRun.currentDecision = first.id
            demoAgentRun.currentTask = first.task
          }
          demoAgentRun.phase = `Decision 1 of ${decisions.length}`
          demoPushAgent('phase', demoAgentRun.phase, first?.id ?? '')
        })
        later(500, () =>
          demoReasonAgent(
            'I should read the chapter documents and the decision parameters before touching code. ',
          ),
        )
        later(800, () =>
          demoReasonAgent(
            'The task needs the existing profile table and a new plot. I will reuse the chapter conventions. ',
          ),
        )
        later(1100, () => {
          demoPushAgent('tool', 'read [completed]', 'instruct.qmd → chapter brief')
          demoToolAgent({
            tool: 'read',
            status: 'completed',
            input: 'instruct.qmd',
            output: 'chapter brief',
          })
        })
        later(1400, () => {
          demoPushAgent('tool', 'shell [completed]', 'python3 code/run.py → exit 0')
          demoToolAgent({
            tool: 'shell',
            status: 'completed',
            input: 'python3 code/run.py',
            output: 'exit 0',
          })
          demoPushAgent(
            'text',
            'Writing',
            'I updated code/run.py and regenerated the plot.',
          )
          if (demoAgentRun) {
            demoAgentRun.text =
              'I read the brief and the decision. I updated code/run.py to use the correct column and regenerated plots/velocity-profile.html. The chapter documents were left untouched.'
          }
        })
        later(1750, () => {
          if (!demoAgentRun) return
          demoAgentRun.queueDone = decisions.length
          for (const item of demoAgentRun.queue) item.status = 'done'
          const stamp = demoStamp()
          const task = decisions[0]?.action ?? 'Run the decision'
          const output = demoAgentRun.text
          const toolCalls = demoAgentRun.toolCalls.map((call) => ({ ...call }))
          executionsState.push({
            kind: 'agent',
            timestamp: stamp,
            status: 'ok',
            decisionId: decisions[0]?.id ?? '',
            line: executionsState.length + 1,
            agent: 'opencode',
            model: 'demo/opencode',
            task,
            command: null,
            exitCode: 0,
            durationMs: demoAgentRun.elapsedMs,
            cost: 0.0042,
            toolCalls,
            output,
            stderr: '',
          })
          appendWorkbenchBlock(
            `### Agent ${stamp} [ok]\n- decision: ${decisions[0]?.id ?? ''}\n- agent: opencode\n- model: demo/opencode\n- task: ${task}\n- exit-code: 0\n- duration-ms: ${demoAgentRun.elapsedMs}\n- tool-calls: ${toolCalls.length}\n- cost: 0.0042\n\n#### Tool calls\n\n${toolCalls
              .map(
                (call) =>
                  `- \`${call.tool}\` [${call.status}] ${call.input} → ${call.output}`,
              )
              .join('\n')}\n\n#### Output\n\n~~~text\n${output}\n~~~`,
          )
          demoAgentRun.turns.push({
            role: 'assistant',
            text: output,
            atMs: Date.now(),
            kind: 'result',
            toolCalls,
            durationMs: demoAgentRun.elapsedMs,
            cost: 0.0042,
          })
          demoPushAgent('status', 'Done', `${decisions.length} decision(s) executed`)
          demoFinishAgent('done', 'Done')
        })

        return structuredClone(demoAgentRun)
      }

      case 'cancel_agent_run':
        return demoCancelAgent()

      case 'agent_chat': {
        const text = String(args.message ?? '').trim()
        if (!text) fail('emptyMessage', 'write a message first')
        if (!demoAgentRun?.sessionId) {
          fail(
            'noAgentSession',
            'the build agent has no session to continue; run Execute first',
          )
        }
        const decision = demoAgentDecision(
          'agent-chat',
          `Build chat: ${text.replace(/\s+/g, ' ').slice(0, 120)}`,
          text,
        )
        decisionsState.push(decision)
        demoAgentRun.status = 'running'
        demoAgentRun.phase = 'Reading the chapter'
        demoAgentRun.startedAtMs = Date.now()
        demoAgentRun.events = []
        demoAgentRun.timeline = []
        demoAgentRun.reasoning = ''
        demoAgentRun.text = ''
        demoAgentRun.stderr = ''
        demoAgentRun.toolCalls = []
        demoAgentRun.error = null
        demoAgentRun.warning = null
        demoAgentRun.canCancel = true
        demoAgentRun.currentDecision = decision.id ?? null
        demoAgentRun.currentTask = text
        demoAgentRun.turns.push({
          role: 'user',
          text,
          atMs: Date.now(),
          kind: 'chat',
          toolCalls: [],
          durationMs: 0,
          cost: null,
        })
        const later = (ms: number, fn: () => void) =>
          setTimeout(() => {
            if (!demoAgentCancelled) fn()
          }, ms)
        later(250, () => demoReasonAgent('The scientist wants a refinement. '))
        later(600, () =>
          demoReasonAgent('I will inspect the current script and make the change. '),
        )
        later(950, () => {
          demoPushAgent('tool', 'read [completed]', 'code/run.py → 64 lines')
          demoToolAgent({
            tool: 'read',
            status: 'completed',
            input: 'code/run.py',
            output: '64 lines',
          })
        })
        later(1250, () => {
          demoPushAgent('text', 'Writing', 'I changed the column and reran the plot.')
          if (demoAgentRun) {
            demoAgentRun.text =
              'I changed the column in code/run.py, reran the plot, and left the chapter documents untouched. The new plot is plots/velocity-profile.html.'
          }
        })
        later(1600, () => {
          if (!demoAgentRun) return
          const reply = demoAgentRun.text
          const stamp = demoStamp()
          const toolCalls = demoAgentRun.toolCalls.map((call) => ({ ...call }))
          demoAgentRun.turns.push({
            role: 'assistant',
            text: reply,
            atMs: Date.now(),
            kind: 'chat',
            toolCalls,
            durationMs: demoAgentRun.elapsedMs,
            cost: 0.0011,
          })
          appendWorkbenchBlock(
            `### Agent ${stamp} [chat ok]\n- decision: ${decision.id}\n- agent: opencode\n- model: demo/opencode\n- user: ${text}\n- exit-code: 0\n- duration-ms: ${demoAgentRun.elapsedMs}\n- tool-calls: ${toolCalls.length}\n- cost: 0.0011\n\n#### Output\n\n~~~text\n${reply}\n~~~`,
          )
          executionsState.push({
            kind: 'agent',
            timestamp: stamp,
            status: 'chat ok',
            decisionId: decision.id ?? '',
            line: executionsState.length + 1,
            agent: 'opencode',
            model: 'demo/opencode',
            task: text,
            command: null,
            exitCode: 0,
            durationMs: demoAgentRun.elapsedMs,
            cost: 0.0011,
            toolCalls,
            output: reply,
            stderr: '',
          })
          demoPushAgent('status', 'Reply ready', '')
          demoFinishAgent('done', 'Done')
        })
        return structuredClone(demoAgentRun)
      }

      case 'submit_job':
        fail('sshNotConfigured', 'the demo backend has no cluster to submit to')

      case 'job_set_host': {
        const id = String(args.decisionId ?? '')
        const host = String(args.host ?? '').trim()
        if (!host) fail('badParameters', 'the host must be a single plain token')
        const jobs = executionsState.filter(
          (entry) => entry.kind === 'job' && entry.decisionId === id,
        )
        if (jobs.length === 0) fail('noJob', `decision ${id} has no submitted job`)
        const last = jobs[jobs.length - 1]
        executionsState.push({
          ...last,
          host,
          timestamp: demoStamp(),
          line: executionsState.length + 1,
        })
        return null
      }

      case 'job_status': {
        const id = String(args.decisionId ?? '')
        const jobs = executionsState.filter(
          (entry) => entry.kind === 'job' && entry.decisionId === id,
        )
        if (jobs.length === 0) fail('noJob', `decision ${id} has no submitted job`)
        const last = jobs[jobs.length - 1]
        const next = last.status === 'pending' ? 'running' : 'completed'
        executionsState.push({
          ...last,
          status: next,
          timestamp: demoStamp(),
          line: executionsState.length + 1,
        })
        return {
          host: last.host ?? 'prod',
          jobId: last.jobId ?? '0',
          state: next,
          raw: next,
        }
      }

      case 'check_provenance': {
        // `?broken=1` shows the failure state of the provenance panel.
        if (new URLSearchParams(location.search).get('broken') === '1') {
          const report = structuredClone(provenanceFixture) as ProvenanceReport
          const figure = report.figures[0]
          if (figure) {
            figure.ok = false
            figure.dataRaw = null
            figure.dataFile = null
            figure.problems = ['caption does not name a data dump in data/ (write `data/<file>`)']
          }
          report.okCount = 0
          report.problemCount = report.figures.length
          return report
        }
        return provenanceFixture
      }

      case 'add_entry': {
        const kind = String(args.kind ?? 'surprise')
        if (kind !== 'surprise' && kind !== 'decision') {
          fail('unknownKind', `a block is a decision or a surprise, not ${kind}`)
        }
        const text = String(args.what ?? args.text ?? '').trim()
        if (!text) fail('emptyAction', 'a decision needs a What')

        const id = Math.random().toString(16).slice(2, 10)
        const stamp = demoStamp()
        const decision: Decision = {
          kind: kind as 'surprise' | 'decision',
          id,
          heading: `## ${kind === 'surprise' ? 'Surprise' : 'Decision'} ${stamp} [SIGNED]`,
          timestamp: stamp,
          status: 'SIGNED',
          action: text,
          parameters: '{}',
          what: text,
          why: null,
          details: null,
          outcome: null,
          values: [],
          signature: `demo-${id}`,
          signedBy: 'demo',
          signedAt: stamp,
          line: 0,
          raw: '',
          verified: true,
          historyCount: 1,
        }
        decisionsState.push(decision)
        decisionBlocksState.push({ ...decision })
        appendWorkbenchBlock(
          `## ${kind === 'surprise' ? 'Surprise' : 'Decision'} ${stamp} [SIGNED]\n- kind: ${kind}\n- id: ${id}\n- action: ${text}\n- parameters: {}\n- signature: demo-${id}\n- signed-by: demo\n- signed-at: ${stamp}`,
        )
        return { ...decision }
      }

      case 'propose_entry': {
        const kind = String(args.kind ?? 'surprise')
        if (kind !== 'surprise' && kind !== 'decision') {
          fail('unknownKind', `a block is a decision or a surprise, not ${kind}`)
        }
        const text = String(args.what ?? args.text ?? '').trim()
        const why = String(args.why ?? '')
        const details = String(args.details ?? '').trim()
        const values = (Array.isArray(args.values) ? args.values : [])
          .map((pair) => ({
            name: String((pair as ValuePair).name ?? '').trim(),
            value: String((pair as ValuePair).value ?? '').trim(),
          }))
          .filter((pair) => pair.name && pair.value)
        if (!text) fail('emptyAction', 'a decision needs a What')

        const id = Math.random().toString(16).slice(2, 10)
        const stamp = demoStamp()
        const decision: Decision = {
          kind: kind as 'surprise' | 'decision',
          id,
          heading: `## ${kind === 'surprise' ? 'Surprise' : 'Decision'} ${stamp} [PROPOSED]`,
          timestamp: stamp,
          status: 'PROPOSED',
          action: text,
          parameters: '{}',
          what: text,
          why: why || null,
          details: details || null,
          outcome: null,
          values,
          signature: null,
          signedBy: null,
          signedAt: null,
          line: 0,
          raw: '',
          verified: false,
          historyCount: 1,
        }
        decisionsState.push(decision)
        decisionBlocksState.push({ ...decision })
        appendWorkbenchBlock(
          `## ${kind === 'surprise' ? 'Surprise' : 'Decision'} ${stamp} [PROPOSED]\n- kind: ${kind}\n- id: ${id}\n- action: ${text}\n- parameters: {}${
            why ? `\n\n### Why\n\n${why}` : ''
          }${details ? `\n\n### Details\n\n${details}` : ''}${
          values.length > 0
            ? `\n\n### Values\n\n${values.map((pair) => `- ${pair.name} = ${pair.value}`).join('\n')}`
            : ''
        }`,
        )
        return { ...decision }
      }

      case 'draft_entry': {
        await new Promise((resolve) => setTimeout(resolve, 1100))

        const kind = String(args.kind ?? 'surprise')
        const instruction = String(args.instruction ?? '').trim()
        const id = Math.random().toString(16).slice(2, 10)
        const stamp = demoStamp()
        const text = kind === 'surprise'
          ? 'The first Re_tau = 395 attempt showed an inverted inlet profile; the M2 mesh is the likely cause.'
          : 'Rerun Re_tau = 395 on M2 before touching the domain length; the mesh fix is cheaper to test.'

        const decision: Decision = {
          kind: 'decision',
          id,
          heading: `## Decision ${stamp} [SIGNED]`,
          timestamp: stamp,
          status: 'SIGNED',
          action: `Draft a ${kind}: ${instruction}`,
          what: `Draft a ${kind}: ${instruction}`,
          why: null,
          details: null,
          outcome: null,
          values: [],
          parameters: JSON.stringify({ agent: 'opencode', mode: 'draft', kind, task: instruction }),
          signature: `demo-${id}`,
          signedBy: 'demo',
          signedAt: stamp,
          line: 0,
          raw: '',
          verified: true,
          historyCount: 1,
        }
        decisionsState.push(decision)
        appendWorkbenchBlock(
          `## Decision ${stamp} [SIGNED]\n- kind: decision\n- id: ${id}\n- action: ${decision.action}\n- parameters: ${decision.parameters}\n- signature: demo-${id}\n- signed-by: demo\n- signed-at: ${stamp}\n\n### Agent ${stamp} [draft ${kind} ok]\n- decision: ${id}\n- kind: ${kind}\n- instruction: ${instruction}\n\n#### Draft\n\n~~~text\n${text}\n~~~`,
        )
        return {
          decision: { ...decision },
          run: {
            decisionId: id,
            agent: 'opencode',
            model: null,
            task: instruction,
            exitCode: 0,
            timedOut: false,
            durationMs: 11000,
            toolCalls: [],
            output: text,
            stderr: '',
            cost: 0.006,
            truncated: false,
          },
          text,
        }
      }

      case 'chat_history': {
        const chapter = chapterIdOf(String(args.chapterPath))
        const state = chatState.get(chapter)
        return {
          sessionId: state?.sessionId ?? null,
          turns: state ? structuredClone(state.turns) : [],
        }
      }

      case 'chat_send': {
        // Keep the "Thinking…" state visible long enough to inspect it.
        await new Promise((resolve) => setTimeout(resolve, 1200))

        const chapter = chapterIdOf(String(args.chapterPath))
        const text = String(args.message ?? '').trim()
        if (!text) fail('emptyMessage', 'write a message first')

        const model = args.model ? String(args.model) : null
        const state = chatState.get(chapter) ?? { sessionId: null, turns: [] }
        const sessionId = state.sessionId ?? `ses_demo_${Math.random().toString(16).slice(2, 12)}`
        const id = Math.random().toString(16).slice(2, 10)
        const stamp = demoStamp()
        const parameters = JSON.stringify({
          agent: 'opencode',
          model,
          mode: 'chat-readonly',
          read_only: true,
          session: sessionId,
          task: text,
          timeout_seconds: 900,
        })

        const decision: Decision = {
          kind: 'decision',
          id,
          heading: `## Decision ${stamp} [SIGNED]`,
          timestamp: stamp,
          status: 'SIGNED',
          action: `Chat (read-only): ${text.replace(/\s+/g, ' ').slice(0, 120)}`,
          parameters,
          what: null,
          why: null,
          details: null,
          outcome: null,
          values: [],
          signature: `demo-${id}`,
          signedBy: 'demo',
          signedAt: stamp,
          line: 0,
          raw: '',
          verified: true,
          historyCount: 1,
        }
        decisionsState.push(decision)
        appendWorkbenchBlock(
          `## Decision ${stamp} [SIGNED]\n- id: ${id}\n- action: ${decision.action}\n- parameters: ${parameters}\n- signature: demo-${id}\n- signed-by: demo\n- signed-at: ${stamp}`,
        )

        const reply =
          'I am in read-only mode: I can read the chapter and discuss it, but I will not create, edit or delete a file.\n\n' +
          `The chapter has eight stage files and two plots. You asked: “${text}”. ` +
          'To apply a change, run the build agent from the Decisions panel.'

        const toolCalls = [
          {
            tool: 'read',
            status: 'completed',
            input: 'instruct.qmd',
            output: 'chapter brief',
          },
        ]

        const turn: ChatTurn = {
          decisionId: id,
          sessionId,
          timestamp: stamp,
          user: text,
          reply,
          toolCalls,
          status: 'ok',
          exitCode: 0,
          durationMs: 1200,
          cost: 0.0007,
        }
        state.sessionId = sessionId
        state.turns.push(turn)
        chatState.set(chapter, state)

        appendWorkbenchBlock(
          `### Chat ${stamp} [ok]\n- decision: ${id}\n- session: ${sessionId}\n- agent: opencode\n- model: ${model ?? 'default'}\n- user: ${text.replace(/\s+/g, ' ').slice(0, 300)}\n- exit-code: 0\n- duration-ms: 1200\n- tool-calls: 1\n- cost: 0.0007\n\n#### Tool calls\n\n- \`read\` [completed] instruct.qmd → chapter brief\n\n#### Reply\n\n~~~text\n${reply}\n~~~`,
        )

        executionsState.push({
          kind: 'chat',
          timestamp: stamp,
          status: 'ok',
          decisionId: id,
          line: executionsState.length + 1,
          agent: 'opencode',
          model,
          task: text,
          command: null,
          exitCode: 0,
          durationMs: 1200,
          cost: 0.0007,
          toolCalls,
          output: reply,
          stderr: '',
        })

        return {
          decision: { ...decision },
          run: {
            decisionId: id,
            agent: 'opencode',
            model,
            task: text,
            exitCode: 0,
            timedOut: false,
            durationMs: 1200,
            toolCalls,
            output: reply,
            stderr: '',
            cost: 0.0007,
            truncated: false,
          },
          sessionId,
        }
      }

      case 'opencode_chat_url': {
        const title = String(args.title ?? 'OpenCode')
        const fresh = Boolean(args.fresh)
        const profile = String(args.profile ?? 'read')
        let sessionId = fresh ? null : demoChatSessions.get(title)
        if (!sessionId) {
          sessionId = `ses_demo_${Math.random().toString(16).slice(2, 12)}`
          demoChatSessions.set(title, sessionId)
          demoChatReplies.set(sessionId, DEMO_CHAT_REPLY)
        }
        demoChatProfiles.set(title, profile)
        return {
          url: `/demo-chat.html?session=${encodeURIComponent(sessionId)}&title=${encodeURIComponent(title)}`,
          sessionId,
          title,
        }
      }

      case 'opencode_last_reply': {
        const sessionId = String(args.sessionId ?? '')
        const text = demoChatReplies.get(sessionId)
        return text ? { sessionId, title: 'ScratchPad demo', text } : null
      }

      case 'list_plots': {
        const chapter = chapterIdOf(String(args.chapterPath))
        const response = await fetch(`/plots/${encodeURIComponent(chapter)}/_index.json`)
        if (!response.ok) fail('plotIndexUnavailable', 'the dev server is not serving the plot index')
        return (await response.json()) as PlotEntry[]
      }

      case 'reveal_plot': {
        const chapterPath = String(args.chapterPath ?? '')
        const name = String(args.name ?? '')
        if (!name || name.split('/').includes('..')) {
          fail('notFound', `plot ${name} does not exist`)
        }
        const path = `${chapterPath.replace(/\/$/, '')}/plots/${name}`
        demoRevealedPlots.push(path)
        return path
      }

      case 'resolve_plot_artifact': {
        const chapter = chapterIdOf(String(args.chapterPath ?? ''))
        const name = String(args.name ?? '')
        const destination = String(args.destination ?? 'screen')
        const chains: Record<string, string[]> = {
          publication: ['publication'],
          slide: ['slide', 'publication'],
          screen: ['screen', 'slide', 'publication'],
          pdf: ['pdf', 'publication'],
        }
        const chain = chains[destination]
        if (!chain) fail('badDestination', `unknown plot destination ${destination}`)
        const plotUrl = (relative: string) =>
          `/plots/${encodeURIComponent(chapter)}/${relative
            .split('/')
            .map(encodeURIComponent)
            .join('/')}`
        const baseResponse = await fetch(plotUrl(name))
        if (!baseResponse.ok) fail('notFound', `publication-quality plot ${name} does not exist`)
        const candidateName = (dest: string) => {
          if (dest === 'publication') return name
          const dot = name.lastIndexOf('.')
          const stem = dot > 0 ? name.slice(0, dot) : name
          const ext = dot > 0 ? name.slice(dot) : ''
          if (dest === 'pdf') return `${stem}.pdf`
          return ext ? `${stem}.${dest}${ext}` : `${stem}.${dest}`
        }
        let chosen = candidateName('publication')
        let resolved = 'publication'
        for (const dest of chain) {
          const rel = candidateName(dest)
          const response = await fetch(plotUrl(rel))
          if (response.ok) {
            chosen = rel
            resolved = dest
            break
          }
        }
        const html = await (await fetch(plotUrl(chosen))).text()
        const block = /body[^{}]*\{([^}]*)\}/i.exec(html)?.[1] ?? ''
        const px = (property: string) => {
          const match = new RegExp(`${property}\\s*:\\s*([0-9.]+)px`, 'i').exec(block)
          const value = match ? Number(match[1]) : NaN
          return Number.isFinite(value) && value > 0 ? Math.round(value) : null
        }
        return {
          name: chosen,
          requested: destination,
          resolvedDestination: resolved,
          fallback: resolved !== destination,
          width: px('width'),
          height: px('height'),
        }
      }

      case 'plot_dimensions': {
        const chapter = chapterIdOf(String(args.chapterPath ?? ''))
        const name = String(args.name ?? '')
        const encoded = name.split('/').map(encodeURIComponent).join('/')
        const response = await fetch(`/plots/${encodeURIComponent(chapter)}/${encoded}`)
        if (!response.ok) return null
        const html = await response.text()
        const block = /body[^{}]*\{([^}]*)\}/i.exec(html)?.[1] ?? ''
        const px = (property: string) => {
          const match = new RegExp(`${property}\\s*:\\s*([0-9.]+)px`, 'i').exec(block)
          const value = match ? Number(match[1]) : NaN
          return Number.isFinite(value) && value > 0 ? Math.round(value) : null
        }
        const width = px('width')
        const height = px('height')
        return width && height ? { width, height } : null
      }

      case 'load_present':
        return demoPresent ? structuredClone(demoPresent) : null

      case 'load_present_source':
        return demoPresentSource()

      case 'save_present_source': {
        if (!demoPresent) fail('noPresent', 'build the Present deck first')
        return demoSaveSource(String(args.id), String(args.text ?? ''))
      }

      case 'render_present_slide': {
        if (!demoPresent) fail('noPresent', 'build the Present deck first')
        const index = Number(args.slideIndex ?? 0)
        const slide = demoPresent.slides[index]
        if (!slide) fail('badSlide', `slide ${index + 1} does not exist`)
        const builtAtMs = Date.now()
        const url =
          `/demo-slide.html?title=${encodeURIComponent(slide.title)}` +
          `&index=${index + 1}&count=${demoPresent.slides.length}`
        demoPresent = {
          ...demoPresent,
          slides: demoPresent.slides.map((item, itemIndex) =>
            itemIndex === index
              ? {
                  ...item,
                  preview: {
                    url,
                    builtAtMs,
                    stale: false,
                    embedded: false,
                  },
                }
              : item,
          ),
        }
        return { url, builtAtMs, embedded: false }
      }

      case 'set_present_slide_render': {
        if (!demoPresent) fail('noPresent', 'build the Present deck first')
        const file = String(args.slideFile)
        const render = Boolean(args.render)
        if (!demoPresent.slides.some((item) => item.file === file)) {
          fail('badSlide', `the deck has no slide ${file}`)
        }
        demoPresent = {
          ...demoPresent,
          slides: demoPresent.slides.map((item) =>
            item.file === file ? { ...item, render } : item,
          ),
          full: demoPresent.full
            ? { ...demoPresent.full, stale: true }
            : null,
        }
        return structuredClone(demoPresent)
      }

      case 'present_run':
        return structuredClone(
          demoPresentRun ?? demoIdlePresentRun(String(args.chapterPath)),
        )

      case 'cancel_present_run':
        return demoCancelPresent()

      case 'build_present': {
        demoPresentBuilds += 1
        const chapterPath = String(args.chapterPath)
        demoBeginPresentRun(
          chapterPath,
          'Reading present.qmd',
          'Build the Present deck from present.qmd',
        )
        const later = (ms: number, fn: () => void) =>
          setTimeout(() => {
            if (!demoPresentCancelled) fn()
          }, ms)

        later(250, () => demoPushPresent('phase', 'Reading present.qmd', ''))
        later(600, () => {
          demoPushPresent('tool', 'Calling skill', 'numtac-present')
          demoPresentRun?.toolCalls.push({
            tool: 'skill',
            status: 'completed',
            input: 'numtac-present',
            output: 'skill loaded',
          })
        })
        later(850, () =>
          demoReasonPresent(
            'The scientist wants a short reveal.js deck from these notes. ',
          ),
        )
        later(1050, () =>
          demoReasonPresent(
            'I will keep the wording and put the velocity plot on its own slide. ',
          ),
        )
        later(1250, () => {
          demoPushPresent('phase', 'Thinking', '')
          demoPushPresent('tool', 'Calling read', 'present.qmd')
          demoPresentRun?.toolCalls.push({
            tool: 'read',
            status: 'completed',
            input: 'present.qmd',
            output: 'source notes read',
          })
        })
        later(1650, () => {
          demoPushPresent('text', 'Writing…', '')
          if (demoPresentRun) {
            demoPresentRun.text =
              '{\n  "title": "Demo deck",\n  "slides": [ … ]\n}'
          }
        })
        later(2050, () => demoPushPresent('phase', 'Step finished (stop)', ''))
        later(2350, () => demoPushPresent('phase', 'Execution succeeded', ''))

        await demoWaitPresent(2600)
        if (demoPresentCancelled) {
          fail('cancelled', 'the Present build was cancelled')
        }

        const deck = demoBuildPresent()
        demoPresent = deck
        if (demoPresentRun) {
          demoPresentRun.deck = deck
          demoPushPresent('status', 'Deck ready', `${deck.slides.length} slide(s)`)
          demoPresentRun.turns.push({
            role: 'assistant',
            text: `Deck built: ${deck.slides.length} slide(s).`,
            atMs: Date.now(),
            kind: 'deck',
            toolCalls: [],
            durationMs: demoPresentRun.elapsedMs,
            cost: 0.0042,
          })
          demoFinishPresentRun('done', 'Done')
        }
        const decision = demoPresentDecision('present', 'Build the Present deck')
        const run = demoPresentRun
          ? {
              ...demoPresentAgentRun(decision.id ?? 'demo', 'Build the Present deck'),
              durationMs: demoPresentRun.elapsedMs,
              toolCalls: demoPresentRun.toolCalls,
              output: demoPresentRun.text,
              cost: 0.0042,
            }
          : demoPresentAgentRun(decision.id ?? 'demo', 'Build the Present deck')
        return { decision, run, deck }
      }

      case 'present_export_pdf': {
        if (!demoPresent) fail('noPresent', 'build the Present deck first')
        return '/tmp/untitled.pdf'
      }

      case 'render_present_full': {
        if (!demoPresent) fail('noPresent', 'build the Present deck first')
        const chapterPath = String(args.chapterPath)
        demoBeginPresentRun(
          chapterPath,
          'Checking the master',
          'Render the full Present deck',
        )
        const later = (ms: number, fn: () => void) =>
          setTimeout(() => {
            if (!demoPresentCancelled) fn()
          }, ms)
        later(250, () => demoPushPresent('phase', 'Checking the master', ''))
        later(650, () => demoPushPresent('tool', 'Calling read', 'present-master.qmd'))
        later(950, () =>
          demoReasonPresent(
            'The master includes every slide once; the order is already sensible. ',
          ),
        )
        later(1250, () => demoPushPresent('phase', 'Rendering with Quarto', ''))
        later(1550, () =>
          demoPushPresent('phase', 'Rendered present-master.html', ''),
        )

        await demoWaitPresent(1800)
        if (demoPresentCancelled) {
          fail('cancelled', 'the Present render was cancelled')
        }

        const builtAtMs = Date.now()
        demoPresentFull = {
          url: '/demo-present.html',
          builtAtMs,
          stale: false,
        }
        demoPresent = { ...demoPresent, full: demoPresentFull }
        if (demoPresentRun) {
          demoPresentRun.deck = demoPresent
          demoPushPresent('status', 'Full deck ready', 'present-master.html')
          demoPresentRun.turns.push({
            role: 'assistant',
            text: 'Full Reveal.js deck rendered.',
            atMs: Date.now(),
            kind: 'deck',
            toolCalls: [],
            durationMs: demoPresentRun.elapsedMs,
            cost: 0.0012,
          })
          demoFinishPresentRun('done', 'Done')
        }
        const decision = demoPresentDecision(
          'present-full',
          'Render the full Present deck',
        )
        const run = demoPresentRun
          ? {
              ...demoPresentAgentRun(decision.id ?? 'demo', 'Check the Present master'),
              durationMs: demoPresentRun.elapsedMs,
              output: demoPresentRun.text,
              cost: 0.0012,
            }
          : demoPresentAgentRun(decision.id ?? 'demo', 'Check the Present master')
        return {
          decision,
          run,
          url: '/demo-present.html',
          builtAtMs,
          warning: null,
        }
      }

      case 'present_chat': {
        if (!demoPresent) fail('noPresent', 'build the Present deck first')
        const text = String(args.message ?? '').trim()
        if (!text) fail('emptyMessage', 'write a message first')

        const chapterPath = String(args.chapterPath)
        demoBeginPresentRun(chapterPath, 'Reading the deck', 'Chat with the Present session')
        if (demoPresentRun) {
          demoPresentRun.turns.push({
            role: 'user',
            text,
            atMs: Date.now(),
            kind: 'chat',
            toolCalls: [],
            durationMs: 0,
            cost: null,
          })
        }
        const later = (ms: number, fn: () => void) =>
          setTimeout(() => {
            if (!demoPresentCancelled) fn()
          }, ms)
        later(200, () => demoPushPresent('phase', 'Reading the deck', ''))
        later(500, () =>
          demoReasonPresent(
            'The scientist is asking for a change to the generated deck. ',
          ),
        )
        later(800, () =>
          demoReasonPresent(
            'I will revise the affected slide and keep the rest untouched. ',
          ),
        )
        later(1100, () => demoPushPresent('text', 'Writing…', ''))

        await demoWaitPresent(1500)
        if (demoPresentCancelled) {
          fail('cancelled', 'the Present chat was cancelled')
        }

        const wantsChange =
          /(short|slide|move|add|remove|change|make|rewrite|title|plot|reorder|split)/i.test(
            text,
          )
        let deck: PresentDeck | null = null
        let reply: string
        if (wantsChange) {
          deck = structuredClone(demoPresent)
          const first = deck.slides[0]
          if (first) {
            first.title = `${first.title} (revised)`
            first.qmd = first.qmd.replace(/^## .*$/m, `## ${first.title}`)
            first.qmd += '\n\nRevised after the chat request.'
            first.preview = first.preview
              ? { ...first.preview, stale: true }
              : null
          }
          deck.builtAtMs = Date.now()
          deck.full = null
          demoPresentFull = null
          demoPresent = deck
          reply = 'Deck updated from the conversation.'
        } else {
          reply =
            `The deck currently has ${demoPresent.slides.length} slides. ` +
            'Ask for a concrete change (for example “make slide 2 shorter”) and I will return the revised deck.'
        }

        if (demoPresentRun) {
          demoPresentRun.deck = deck ?? demoPresent
          demoPresentRun.text = reply
          demoPushPresent('status', deck ? 'Deck updated' : 'Reply ready', '')
          demoPresentRun.turns.push({
            role: 'assistant',
            text: deck ? 'Deck updated from the refinement.' : reply,
            atMs: Date.now(),
            kind: deck ? 'deck' : 'chat',
            toolCalls: [],
            durationMs: demoPresentRun.elapsedMs,
            cost: 0.0009,
          })
          demoFinishPresentRun('done', 'Done')
        }

        const decision = demoPresentDecision(
          'present-chat',
          `Present chat: ${text.slice(0, 120)}`,
        )
        const run = demoPresentRun
          ? {
              ...demoPresentAgentRun(decision.id ?? 'demo', text),
              durationMs: demoPresentRun.elapsedMs,
              output: reply,
              cost: 0.0009,
            }
          : demoPresentAgentRun(decision.id ?? 'demo', text)
        return { decision, run, reply, deck, warning: null }
      }

      default:
        fail('unknownCommand', `the demo backend does not implement ${command}`)
    }
  },
}

study.index = index
// The Vite dev server mirrors the Rust plot routes (see vite.config.ts).
study.previewBaseUrl = ''

const params = new URLSearchParams(location.search)
const requestedChapter = params.get('chapter')
const requestedStage = params.get('stage')

study.selectedId =
  index.chapters.find((chapter) => chapter.id === requestedChapter)?.id ??
  index.chapters[0]?.id ??
  null

if (requestedStage) study.setStage(requestedStage as Stage)
const pane = params.get('pane')
if (pane === 'plots') study.setRightPane(pane)

// `?edit=1` simulates a keystroke so the dirty/save state can be inspected.
if (params.get('edit') === '1') {
  setTimeout(() => {
    const chapter = study.selected
    if (!chapter) return
    const entry = docs.peek(chapter.id, study.stage)
    if (!entry) return
    docs.applyEdit(
      chapter.id,
      study.stage,
      entry.buffer.replace('Mean velocity profile', 'Edited velocity profile'),
    )
  }, 700)
}

// Dev-only inspection hook for the QA driver (never shipped).
/** Simulates a write the OpenCode agent made straight to the chapter folder. */
function demoExternalEdit(chapterId: string, stage: Stage, text: string): void {
  const key = `${chapterId}::${stage}`
  const file = files.get(key)
  if (!file) throw new Error(`the demo backend has no fixture for ${key}`)
  files.set(key, {
    ...file,
    text,
    bytes: byteLength(text),
    modifiedAtMs: Date.now(),
    fingerprint: nextFingerprint(),
  })
}

;(window as unknown as { __NUMTAC_DEMO__: unknown }).__NUMTAC_DEMO__ = {
  doc: (key: string) => files.get(key)?.text ?? null,
  buffer: (chapterId: string, stage: Stage) => docs.peek(chapterId, stage)?.buffer ?? null,
  chatProfile: (title: string) => demoChatProfiles.get(title) ?? null,
  presentBuilds: () => demoPresentBuilds,
  revealedPlots: () => [...demoRevealedPlots],
  audits: (chapterId: string) =>
    demoAudits.filter((entry) => entry.chapterId === chapterId),
  externalEdit: (chapterId: string, stage: Stage, text: string) =>
    demoExternalEdit(chapterId, stage, text),
  setCodeFile: (chapterId: string, path: string, text: string | null) => {
    const key = `${chapterId}::${path}`
    if (text === null) demoCodeFiles.delete(key)
    else demoCodeFiles.set(key, text)
  },
  setCodeScanDelay: (ms: number) => {
    demoCodeScanDelayMs = Math.max(0, Number(ms) || 0)
  },
  codeScanCount: () => demoCodeScanCount,
  resetCodeScanCount: () => {
    demoCodeScanCount = 0
  },
  clearCodeScanCache: () => {
    demoCodeScanCache.clear()
  },
  appSave: async (chapterId: string, stage: Stage, text: string) => {
    docs.applyEdit(chapterId, stage, text)
    await docs.save(chapterId, stage)
  },
  seedBlocks(id: string, count: number, stamp: string | null = null) {
    const template = decisionBlocksState.find((b) => b.id === id)
    if (!template) throw new Error(`the demo backend has no block with id ${id}`)
    for (let i = 0; i < count; i += 1) {
      decisionBlocksState.push({
        ...template,
        id,
        status: i % 2 === 0 ? 'SIGNED' : 'EXECUTED',
        timestamp: stamp,
        line: 10_000 + i,
        what: `Seeded block ${i + 1}`,
      })
    }
  },
  /** Record a submitted job so the queued/executed rules can be exercised. */
  seedJob(id: string, state = 'pending', host = 'prod') {
    executionsState.push({
      kind: 'job',
      timestamp: demoStamp(),
      status: state,
      decisionId: id,
      line: executionsState.length + 1,
      agent: null,
      model: null,
      task: null,
      command: 'sbatch run.sh',
      exitCode: null,
      durationMs: null,
      cost: null,
      toolCalls: [],
      output: '',
      stderr: '',
      host,
      remoteDir: '/scratch/chapter-01',
      script: 'run.sh',
      jobId: '481223',
    })
  },
  /** Record a failed agent run so the retry rules can be exercised. */
  failExecution(id: string, status = 'failed') {
    const stamp = demoStamp()
    executionsState.push({
      kind: 'agent',
      timestamp: stamp,
      status,
      decisionId: id,
      line: executionsState.length + 1,
      agent: 'opencode',
      model: 'demo',
      task: 'Seeded failed run',
      command: null,
      exitCode: 1,
      durationMs: 1200,
      cost: null,
      toolCalls: [],
      output: '',
      stderr: 'seeded failure',
    })
  },
}

const target = document.getElementById('app')
if (!target) throw new Error('#app mount point is missing from demo.html')

mount(App, { target })
