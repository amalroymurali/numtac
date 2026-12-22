// Typed bridge to the Rust backend.
//
// Every command name and payload shape here is mirrored by a `#[tauri::command]`
// in src-tauri/src/commands.rs. Keep the two in lockstep — see
// docs/commands.md for the contract.

import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'

/** Reasons a chapter folder can fail the closed-schema check. */
export type ViolationKind =
  | 'missingFile'
  | 'missingDir'
  | 'unexpectedEntry'
  | 'wrongType'
  | 'unreadable'

export interface Violation {
  /** Path relative to the chapter root. */
  path: string
  kind: ViolationKind
  detail: string
}

export type ChapterStatus =
  | { state: 'valid' }
  | { state: 'invalid'; violations: Violation[] }

export interface ChapterEntry {
  /** Folder name, e.g. `chapter-01`. */
  id: string
  /** 1-based sort position derived from the folder name when possible. */
  ordinal: number
  path: string
  /** `title:` from the instruct.qmd YAML frontmatter, when present. */
  title: string | null
  status: ChapterStatus
}

export interface StudyIndex {
  root: string
  name: string
  chapters: ChapterEntry[]
  /** Non-fatal observations about the study root itself. */
  warnings: string[]
  scannedAtMs: number
}

/** Shape of every error a command can reject with. */
export interface AppError {
  code: string
  message: string
}

export interface AppInfo {
  name: string
  version: string
  /** Closed-schema revision this build enforces. */
  schemaVersion: string
}

/** One of the seven text stage files, read verbatim from disk. */
export interface StageFile {
  path: string
  stage: string
  text: string
  bytes: number
  modifiedAtMs: number
  /** Change-detection token for optimistic locking (not a security hash). */
  fingerprint: string
}

export interface PreviewInfo {
  port: number
  baseUrl: string
}

/** A file under a chapter's `plots/` folder. */
export interface PlotEntry {
  /** Path relative to `plots/`, forward slashes. */
  name: string
  bytes: number
  modifiedAtMs: number
}

export function isAppError(value: unknown): value is AppError {
  return (
    typeof value === 'object' &&
    value !== null &&
    'code' in value &&
    'message' in value
  )
}

/** Opens the native macOS folder picker. Returns null when cancelled. */
export async function pickStudyRoot(): Promise<string | null> {
  const selected = await open({
    directory: true,
    multiple: false,
    title: 'Choose a NumTacStudio study root',
  })
  return typeof selected === 'string' ? selected : null
}

/** Validates the study root and indexes its chapters. */
export async function openStudy(path: string): Promise<StudyIndex> {
  return invoke<StudyIndex>('open_study', { path })
}

/** Creates a new chapter folder with the closed-schema scaffold. */
export async function createChapter(
  root: string,
  folder: string | null,
  title: string | null,
): Promise<ChapterEntry> {
  return invoke<ChapterEntry>('create_chapter', { root, folder, title })
}

/** Reads one stage file of a chapter. Read-only. */
export async function readStageFile(
  chapterPath: string,
  stage: string,
): Promise<StageFile> {
  return invoke<StageFile>('read_stage_file', { chapterPath, stage })
}

/** One variable/value row on a BillBoard card. */
export interface CardRow {
  variable: string
  value: string
}

/** A signed card mandate resolved from the Decision log. */
export interface CardMandate {
  title: string
  rows: CardRow[]
  decisionId: string | null
  signedBy: string | null
  signedAt: string | null
}

/** A pending sign_card / retire_card proposal for a card. */
export interface CardProposal {
  decisionId: string | null
  action: string
  rows: CardRow[]
  timestamp: string | null
  matchesCurrent: boolean
  line: number
}

export type BillboardCardState =
  | 'signed'
  | 'revising'
  | 'stale'
  | 'retiring'
  | 'awaitingSignature'
  | 'retired'
  | 'draft'
  | 'missing'
  | 'malformed'

export interface BillboardCard {
  title: string
  section: string
  rows: CardRow[]
  source: string | null
  state: BillboardCardState
  mandate: CardMandate | null
  proposal: CardProposal | null
  parseError: string | null
  valueErrors: string[]
  missing: boolean
}

export interface BillboardSection {
  title: string
  cards: BillboardCard[]
  synthetic: boolean
}

export interface BillboardView {
  exists: boolean
  sections: BillboardSection[]
  parseErrors: string[]
}

export interface CardProposalResult {
  decision: Decision
  view: BillboardView
}

/** One semantic conflict found by the read-only code scan. */
export interface CodeConflict {
  file: string
  line: number | null
  variable: string
  mandated: string
  found: string
  detail: string
}

/** The complete conflict report returned before a card is proposed/signed. */
export interface CardConflictReport {
  title: string
  rows: CardRow[]
  prose: ProseConflict[]
  code: CodeConflict[]
  clean: boolean
  /** Prefilled `## Decision draft` for the ScratchPad. */
  draft: string
}

export interface CardRetireResult {
  decision: Decision
  view: BillboardView
}

export interface CardDraft {
  title: string
  rows: CardRow[]
  source: string | null
}

export async function billboardRead(chapterPath: string): Promise<BillboardView> {
  return invoke<BillboardView>('billboard_read', { chapterPath })
}

export async function billboardAddCard(
  chapterPath: string,
  section: string,
  title: string,
  rows: CardRow[],
  source: string | null = null,
): Promise<BillboardView> {
  return invoke<BillboardView>('billboard_add_card', {
    chapterPath,
    section,
    title,
    rows,
    source,
  })
}

export async function billboardUpdateCard(
  chapterPath: string,
  title: string,
  rows: CardRow[],
  revise: boolean,
  newTitle: string | null = null,
): Promise<BillboardView> {
  return invoke<BillboardView>('billboard_update_card', {
    chapterPath,
    title,
    rows,
    revise,
    newTitle,
  })
}

export async function billboardRemoveCard(
  chapterPath: string,
  title: string,
): Promise<BillboardView> {
  return invoke<BillboardView>('billboard_remove_card', { chapterPath, title })
}

export async function billboardRestoreCard(
  chapterPath: string,
  title: string,
): Promise<BillboardView> {
  return invoke<BillboardView>('billboard_restore_card', { chapterPath, title })
}

export async function billboardMoveCard(
  chapterPath: string,
  title: string,
  section: string,
  index: number,
): Promise<BillboardView> {
  return invoke<BillboardView>('billboard_move_card', {
    chapterPath,
    title,
    section,
    index,
  })
}

export async function billboardMoveSection(
  chapterPath: string,
  title: string,
  index: number,
): Promise<BillboardView> {
  return invoke<BillboardView>('billboard_move_section', { chapterPath, title, index })
}

export async function billboardCheckSign(
  chapterPath: string,
  title: string,
): Promise<CardConflictReport> {
  return invoke<CardConflictReport>('billboard_check_sign', { chapterPath, title })
}

export async function billboardProposeSign(
  chapterPath: string,
  title: string,
): Promise<CardProposalResult> {
  return invoke<CardProposalResult>('billboard_propose_sign', { chapterPath, title })
}

export async function billboardProposeRetire(
  chapterPath: string,
  title: string,
): Promise<CardRetireResult> {
  return invoke<CardRetireResult>('billboard_propose_retire', { chapterPath, title })
}

export async function billboardGenerateCard(
  chapterPath: string,
  stage: string,
  selection: string,
  before: string,
  after: string,
): Promise<CardDraft> {
  return invoke<CardDraft>('billboard_generate_card', {
    chapterPath,
    stage,
    selection,
    before,
    after,
  })
}

export async function billboardMandates(chapterPath: string): Promise<CardMandate[]> {
  return invoke<CardMandate[]>('billboard_mandates', { chapterPath })
}

/** A snapshot of the live Agent-at-cursor insertion for one chapter. */
export interface InsertView {
  chapterPath: string
  /** `idle`, `running`, `done`, `cancelled` or `failed`. */
  status: string
  phase: string
  /** The signed decision this insertion runs under. */
  decisionId: string | null
  sessionId: string | null
  elapsedMs: number
  reasoning: string
  text: string
  /** The text to insert once the run is `done`. */
  cleaned: string | null
  chars: number
  error: string | null
  canCancel: boolean
}

/** Starts the live insertion; poll `insertRun` while it runs. */
export async function insertStart(
  chapterPath: string,
  stage: string,
  instruction: string,
  document: string,
): Promise<InsertView> {
  return invoke<InsertView>('insert_start', { chapterPath, stage, instruction, document })
}

/** The current insertion view, or an idle one. */
export async function insertRun(chapterPath: string): Promise<InsertView> {
  return invoke<InsertView>('insert_run', { chapterPath })
}

/** Stops the insertion; the buffer is left exactly as it was. */
export async function insertCancel(chapterPath: string): Promise<boolean> {
  return invoke<boolean>('insert_cancel', { chapterPath })
}

/** One explicit prose assignment that conflicts with a signed BillBoard card. */
export interface ProseConflict {
  file: string
  line: number
  card: string
  variable: string
  mandated: string
  found: string
}

/** The audit block appended for one direct pane write. */
export interface WebEditAudit {
  block: string
  fingerprint: string
  conflicts?: ProseConflict[]
}

/**
 * Appends one unsigned `[web edit]` block for a direct write the shared pane
 * made to a prose stage file. The edit is traceable, but it is not a decision.
 */
export async function auditWebEdit(
  chapterPath: string,
  stage: string,
  session: string,
  before: string,
  after: string,
): Promise<WebEditAudit> {
  return invoke<WebEditAudit>('audit_web_edit', {
    chapterPath,
    stage,
    session,
    before,
    after,
  })
}

/** Starts the loopback plot server for a study root. Idempotent per root. */
export async function startPreviewServer(root: string): Promise<PreviewInfo> {
  return invoke<PreviewInfo>('start_preview_server', { root })
}

export async function stopPreviewServer(): Promise<void> {
  return invoke<void>('stop_preview_server')
}

/** Lists the files under a chapter's `plots/` folder. */
export async function listPlots(chapterPath: string): Promise<PlotEntry[]> {
  return invoke<PlotEntry[]>('list_plots', { chapterPath })
}

/** Reveals a plot file in the OS file manager (Finder on macOS). */
export async function revealPlot(chapterPath: string, name: string): Promise<string> {
  return invoke<string>('reveal_plot', { chapterPath, name })
}

/** Fixed page size declared by an HTML plot, when it has one. */
export interface PlotDimensions {
  width: number
  height: number
}

export async function plotDimensions(
  chapterPath: string,
  name: string,
): Promise<PlotDimensions | null> {
  return invoke<PlotDimensions | null>('plot_dimensions', { chapterPath, name })
}

/** Chosen artifact for a visual plot destination (screen, slide, publication, pdf). */
export interface PlotArtifact {
  /** Path relative to `plots/`. */
  name: string
  requested: string
  resolvedDestination: string
  fallback: boolean
  width: number | null
  height: number | null
}

export async function resolvePlotArtifact(
  chapterPath: string,
  name: string,
  destination: string,
): Promise<PlotArtifact> {
  return invoke<PlotArtifact>('resolve_plot_artifact', {
    chapterPath,
    name,
    destination,
  })
}

/** One `## Surprise …` or `## Decision …` block parsed out of `decisions.qmd`. */
/** One `name = value` pair a decision chose: a parameter and its value. */
export interface ValuePair {
  /** Dotted parameter name, e.g. `mesh.dx`. */
  name: string
  value: string
}

/** One value a parameter has taken, with everything needed to audit it. */
export interface ParameterValue {
  value: string
  timestamp: string | null
  /** Position of the block in the append-only log: the true sequence. */
  order: number
  status: string
  /** A value in force: the block is signed. A rejection or proposal is not. */
  settled: boolean
  /** True when the agent inferred the value; false when the block recorded it. */
  inferred: boolean
  decisionId: string
  what: string | null
  why: string | null
  details: string | null
  /** The other parameters this same decision set. */
  changedWith: string[]
  /** Parameters the agent judged this value depends on. */
  dependsOn: string[]
}

/** How much of a chapter's table the agent-built index covers. */
export interface IndexStatus {
  total: number
  explicit: number
  indexed: number
  /** Blocks that need the agent: new or changed, and no explicit values. */
  pending: number
  stale: number
}

/** Every value one parameter has taken. */
export interface ParameterEntry {
  name: string
  /** The segment before the first dot. */
  category: string
  /** Newest first. */
  values: ParameterValue[]
  /** The value in force: the latest settled entry. */
  current: ParameterValue | null
  /** Unsigned opinions newer than the current value. */
  pending: ParameterValue[]
}

/** One block of the log, for the "as of" control. */
export interface OrderPoint {
  timestamp: string | null
  what: string | null
  status: string
}

/** The parameter index of a chapter's decision table. */
export interface ParameterIndex {
  parameters: ParameterEntry[]
  order: OrderPoint[]
}

/** Indexes every parameter of a chapter's decision table. */
export async function parameterIndex(chapterPath: string): Promise<ParameterIndex> {
  return invoke<ParameterIndex>('parameter_index', { chapterPath })
}

/** How much of the table is indexed, without spending a model call. */
export async function parameterIndexStatus(chapterPath: string): Promise<IndexStatus> {
  return invoke<IndexStatus>('parameter_index_status', { chapterPath })
}

/** Asks the index agent about every new or changed block. Explicit. */
export async function indexParameters(chapterPath: string): Promise<IndexStatus> {
  return invoke<IndexStatus>('index_parameters', { chapterPath })
}

export interface Decision {
  /** `decision` or `surprise`. */
  kind: 'decision' | 'surprise'
  id: string | null
  heading: string
  timestamp: string | null
  /** `SIGNED`, `REJECTED`, … from the heading brackets; `UNMARKED` when absent. */
  status: string
  action: string | null
  parameters: string | null
  /** The `### What` section: the one line the panel lists. */
  what: string | null
  /** The `### Why` section: shown only in the viewer. */
  why: string | null
  /** The optional `### Details` section: numbers, paths, exact settings. */
  details: string | null
  /** Filled by the LLM when it completes the decision (or has something to record). */
  outcome: string | null
  /** The quantities this decision chose a value for. */
  values: ValuePair[]
  signature: string | null
  signedBy: string | null
  signedAt: string | null
  line: number
  raw: string
  /** The block's signature matches its own fields. */
  verified: boolean
  /** Blocks for this id (transitions are appended, never rewritten). */
  historyCount: number
}

export interface RunRecord {
  decisionId: string
  command: string
  exitCode: number | null
  timedOut: boolean
  durationMs: number
  stdout: string
  stderr: string
  truncated: boolean
  sandbox: string
}

export interface AgentToolCall {
  tool: string
  status: string
  /** One-line summary of the tool input (the shell command, the path…). */
  input: string
  /** One-line summary of the output or the error. */
  output: string
}

export interface AgentRun {
  decisionId: string
  agent: string
  model: string | null
  task: string
  exitCode: number | null
  timedOut: boolean
  durationMs: number
  toolCalls: AgentToolCall[]
  output: string
  stderr: string
  cost: number | null
  truncated: boolean
}

/** One post-execute record attached to a decision by `- decision: <id>`. */
export interface ExecutionEntry {
  /** Lower-case heading kind: `agent`, `run`, `chat`, `job`, … */
  kind: string
  timestamp: string
  /** Label from the heading brackets: `ok`, `timeout`, `exit 1`, … */
  status: string
  decisionId: string
  line: number
  agent: string | null
  model: string | null
  task: string | null
  command: string | null
  exitCode: number | null
  durationMs: number | null
  cost: number | null
  toolCalls: AgentToolCall[]
  output: string
  stderr: string
  /** `### Job` records: where the job runs and its Slurm id. */
  host?: string | null
  remoteDir?: string | null
  script?: string | null
  jobId?: string | null
}

export interface AgentDispatch {
  /** The signed block that authorised the run (already appended). */
  decision: Decision
  run: AgentRun
}

export interface AgentInsert {
  /** The signed block that authorised the insertion (already appended). */
  decision: Decision
  run: AgentRun
  /** The markdown the agent drafted, ready to insert at the cursor. */
  insertion: string
}

/** One slide's rendered HTML and whether it still matches the deck. */
export interface PresentSlideView {
  /** Path relative to the loopback preview server. */
  url: string
  builtAtMs: number
  /** The slide or the master changed since this render. */
  stale: boolean
  /** Rendered with embedded resources (an old, very large HTML file). */
  embedded: boolean
}

/** One generated slide under `_site/<chapter>/`. */
export interface PresentSlide {
  /** Bare file name, e.g. `present-slides-1.qmd`. */
  file: string
  title: string
  qmd: string
  /** Included when Render-Full renders the deck. */
  render: boolean
  /** The last explicit Quarto render of this slide, if any. */
  preview: PresentSlideView | null
}

/** The generated master plus its slides. */
export interface PresentDeck {
  title: string
  master: string
  masterPath: string
  slides: PresentSlide[]
  builtAtMs: number
  /** Set when a previous Render-Full produced a Reveal.js HTML file. */
  full: PresentFullView | null
}

export interface PresentFullView {
  /** Path relative to the loopback preview server. */
  url: string
  builtAtMs: number
  /** The master or the enabled slide selection changed since this render. */
  stale: boolean
}

export interface PresentBuild {
  decision: Decision
  run: AgentRun
  deck: PresentDeck
}

export interface PresentFull {
  decision: Decision
  run: AgentRun | null
  url: string
  builtAtMs: number
  /** Set when the model's master check failed and the old master was used. */
  warning: string | null
}

/** One row in the Present console's live activity stream. */
export interface PresentEvent {
  seq: number
  atMs: number
  /** `status`, `phase`, `reasoning`, `text`, `tool` or `error`. */
  kind: string
  label: string
  detail: string
}

/** One row in the Present console's chat thread. */
export interface PresentTurn {
  role: string
  text: string
  atMs: number
  /** `build`, `deck`, `chat`, `error` or `cancel`. */
  kind: string
  toolCalls: AgentToolCall[]
  durationMs: number
  cost: number | null
}

/** A snapshot of the live Present run for one chapter. */
export interface PresentRunView {
  chapterPath: string
  /** `idle`, `running`, `done`, `failed` or `cancelled`. */
  status: string
  phase: string
  sessionId: string | null
  startedAtMs: number
  elapsedMs: number
  events: PresentEvent[]
  reasoning: string
  text: string
  toolCalls: AgentToolCall[]
  turns: PresentTurn[]
  deck: PresentDeck | null
  error: string | null
  warning: string | null
  canCancel: boolean
}

export interface PresentChat {
  decision: Decision
  run: AgentRun
  /** The model's prose answer. When `deck` is set this is the JSON deck. */
  reply: string
  deck: PresentDeck | null
  warning: string | null
}

/** One row in the Execute console's live activity stream. */
export interface AgentRunEvent {
  seq: number
  atMs: number
  /** `status`, `phase`, `reasoning`, `text`, `tool`, `stderr` or `error`. */
  kind: string
  label: string
  detail: string
}

/**
 * One block of the console's flowing stream: a thinking paragraph, a piece of
 * writing, a tool call, or a phase/status line, in the order they happened.
 */
export interface AgentTimelineItem {
  /** `reasoning`, `text`, `tool`, `phase`, `status`, `stderr` or `error`. */
  kind: string
  atMs: number
  /** The growing body for reasoning and text; the label for the rest. */
  text: string
  tool: AgentToolCall | null
}

/** One user/assistant/system row in the Execute console's conversation. */
export interface AgentRunTurn {
  role: string
  text: string
  atMs: number
  /** `queue`, `decision`, `result`, `chat`, `error` or `cancel`. */
  kind: string
  toolCalls: AgentToolCall[]
  durationMs: number
  cost: number | null
}

/** One signed decision in the Execute queue. */
export interface AgentQueueItem {
  id: string
  task: string
  /** `pending`, `running`, `done`, `failed` or `cancelled`. */
  status: string
  /** The decision time, shown as a human-readable stamp. */
  timestamp: string | null
}

/** One chapter document embedded in the build prompt. */
export interface AgentBriefItem {
  file: string
  /** The part embedded in the prompt. */
  bytes: number
  /** The whole file on disk, so the panel can show what was capped. */
  total: number
}

/** A snapshot of the live build run for one chapter. */
export interface AgentRunView {
  chapterPath: string
  /** `idle`, `running`, `done`, `failed` or `cancelled`. */
  status: string
  phase: string
  sessionId: string | null
  startedAtMs: number
  elapsedMs: number
  /** The current decision's explicit timeout; `null` means no default limit. */
  timeoutMs: number | null
  events: AgentRunEvent[]
  /** Thinking, tool calls and writing in one sequence. */
  timeline: AgentTimelineItem[]
  reasoning: string
  text: string
  stderr: string
  toolCalls: AgentToolCall[]
  turns: AgentRunTurn[]
  queue: AgentQueueItem[]
  /** The chapter documents embedded in the build prompt. */
  brief: AgentBriefItem[]
  queueTotal: number
  queueDone: number
  currentDecision: string | null
  currentTask: string | null
  model: string | null
  cost: number | null
  error: string | null
  warning: string | null
  canCancel: boolean
}

/** One generated slide rendered by Quarto for the real slide preview. */
export interface PresentSlidePreview {
  /** Path relative to the loopback preview server. */
  url: string
  builtAtMs: number
  /** Always false: new renders are not self-contained. */
  embedded: boolean
}

/** One generated source qmd shown in the Present editor's Source tab. */
export interface PresentSourceFile {
  /** `master`, `title`, `slide:<file>` or `section:<index>`. */
  id: string
  title: string
  /** `master`, `title`, `slide` or `section`. */
  kind: string
  slide: string | null
  qmd: string
}

export interface PresentSource {
  master: string
  template: string
  files: PresentSourceFile[]
}

/** Builds the single present-master.qmd from present.qmd. */
export async function buildPresent(chapterPath: string): Promise<PresentBuild> {
  return invoke<PresentBuild>('build_present', { chapterPath })
}

/** Loads the last generated deck without calling the model. */
export async function loadPresent(chapterPath: string): Promise<PresentDeck | null> {
  return invoke<PresentDeck | null>('load_present', { chapterPath })
}

/** Loads the generated qmds exposed in the Source tab. */
export async function loadPresentSource(
  chapterPath: string,
): Promise<PresentSource | null> {
  return invoke<PresentSource | null>('load_present_source', { chapterPath })
}

/** Saves one Source-tab view back into the single presentation qmd. */
export async function savePresentSource(
  chapterPath: string,
  id: string,
  text: string,
): Promise<PresentDeck> {
  return invoke<PresentDeck>('save_present_source', { chapterPath, id, text })
}

/** Checks the master with the model and renders the real Reveal.js deck. */
export async function renderPresentFull(chapterPath: string): Promise<PresentFull> {
  return invoke<PresentFull>('render_present_full', { chapterPath })
}

/** Renders the selected generated slide with Quarto (real slide preview). */
export async function renderPresentSlide(
  chapterPath: string,
  slideIndex: number,
): Promise<PresentSlidePreview> {
  return invoke<PresentSlidePreview>('render_present_slide', {
    chapterPath,
    slideIndex,
  })
}

/** Includes or excludes one slide from Render-Full. */
/**
 * Exports the rendered full deck (slide = null) or one slide to PDF and opens
 * it. Uses the loopback preview server so plots and the theme resolve.
 */
export async function exportPresentPdf(
  chapterPath: string,
  slide: string | null,
  baseUrl: string,
): Promise<string> {
  return invoke<string>('present_export_pdf', { chapterPath, slide, baseUrl })
}

export async function setPresentSlideRender(
  chapterPath: string,
  slideFile: string,
  render: boolean,
): Promise<PresentDeck> {
  return invoke<PresentDeck>('set_present_slide_render', {
    chapterPath,
    slideFile,
    render,
  })
}

/** Reads the live Present console state (poll while a run is active). */
export async function presentRun(chapterPath: string): Promise<PresentRunView> {
  return invoke<PresentRunView>('present_run', { chapterPath })
}

/** Stops the active Present build, master check or Quarto render. */
export async function cancelPresentRun(chapterPath: string): Promise<boolean> {
  return invoke<boolean>('cancel_present_run', { chapterPath })
}

/** Sends a follow-up message to the Present build session. */
export async function presentChat(
  chapterPath: string,
  message: string,
): Promise<PresentChat> {
  return invoke<PresentChat>('present_chat', { chapterPath, message })
}

export interface ChatTurn {
  /** The signed decision that authorised this turn. */
  decisionId: string
  sessionId: string
  timestamp: string
  user: string
  reply: string
  toolCalls: AgentToolCall[]
  status: string
  exitCode: number | null
  durationMs: number
  cost: number | null
}

export interface ChatHistory {
  /** The session of the newest turn, if any. */
  sessionId: string | null
  turns: ChatTurn[]
}

export interface ChatReply {
  /** The signed block that authorised this turn. */
  decision: Decision
  run: AgentRun
  sessionId: string
}

/** Runs one read-only chat turn under a signed decision. */
export async function chatSend(
  chapterPath: string,
  message: string,
  sessionId?: string,
  model?: string,
): Promise<ChatReply> {
  return invoke<ChatReply>('chat_send', { chapterPath, message, sessionId, model })
}

/** Reads the chat turns back out of the chapter's decisions log. */
export async function chatHistory(chapterPath: string): Promise<ChatHistory> {
  return invoke<ChatHistory>('chat_history', { chapterPath })
}

/** One read-only OpenCode web chat, opened inside the ScratchPad split. */
export interface OpenCodeChat {
  /** URL to load in the ScratchPad's iframe. */
  url: string
  sessionId: string
  title: string
}

/** The newest assistant text in an OpenCode chat. */
export interface OpenCodeReply {
  sessionId: string
  title: string
  text: string
}

export type OpenCodeProfile = 'read' | 'stage-write'

/**
 * Opens the OpenCode web chat whose title matches, or creates it.
 * `directory` scopes a new chat to a chapter; `fresh` starts a new
 * conversation instead of reusing the matching one. `stage-write` allows the
 * five prose stage files and keeps Instructions and Decisions read-only.
 */
export async function opencodeChatUrl(
  title: string,
  directory?: string,
  fresh = false,
  profile: OpenCodeProfile = 'read',
): Promise<OpenCodeChat> {
  return invoke<OpenCodeChat>('opencode_chat_url', {
    title,
    directory,
    fresh,
    profile,
  })
}

/** Newest assistant reply in a chat, for promotion into the ScratchPad. */
export async function opencodeLastReply(
  sessionId: string,
): Promise<OpenCodeReply | null> {
  return invoke<OpenCodeReply | null>('opencode_last_reply', { sessionId })
}

export interface JobSubmission {
  host: string
  remoteDir: string
  script: string
  jobId: string
  command: string
  raw: string
}

/** UTF-16 offsets of a caption inside `results.qmd` (JavaScript string indices). */
export interface Span {
  start: number
  end: number
}

export interface FigureCheck {
  id: string | null
  caption: string
  captionSpan: Span
  line: number
  plotRaw: string
  plotFile: string | null
  dataRaw: string | null
  dataFile: string | null
  ok: boolean
  problems: string[]
}

export interface ProvenanceReport {
  figures: FigureCheck[]
  /** Plot files that no figure references. */
  unreferencedPlots: string[]
  /** Every file under `data/`, for the "name this dump" helper. */
  dataFiles: string[]
  okCount: number
  problemCount: number
  checkedAtMs: number
}

export interface SaveOutcome {
  file: StageFile
  /** Present when the saved stage is `results`: validated as part of the save. */
  provenance: ProvenanceReport | null
}

/**
 * Writes one stage file byte for byte.
 *
 * Rejects a stale `expectedFingerprint` (the file changed on disk) and always
 * rejects `decisions`, which is append-only.
 */
export async function saveStageFile(
  chapterPath: string,
  stage: string,
  text: string,
  expectedFingerprint: string,
): Promise<SaveOutcome> {
  return invoke<SaveOutcome>('save_stage_file', {
    chapterPath,
    stage,
    text,
    expectedFingerprint,
  })
}

/** Re-validates every figure in a chapter's `results.qmd`. */
export async function checkProvenance(chapterPath: string): Promise<ProvenanceReport> {
  return invoke<ProvenanceReport>('check_provenance', { chapterPath })
}

export async function listDecisions(chapterPath: string): Promise<Decision[]> {
  return invoke<Decision[]>('list_decisions', { chapterPath })
}

/** Every block of the log in file order; the graph needs the transitions. */
export async function listDecisionBlocks(chapterPath: string): Promise<Decision[]> {
  return invoke<Decision[]>('list_decision_blocks', { chapterPath })
}

/** Reads the post-execute records (agent, run, chat, job) from the log. */
export async function listExecutions(chapterPath: string): Promise<ExecutionEntry[]> {
  return invoke<ExecutionEntry[]>('list_executions', { chapterPath })
}

/** Appends a signed status transition (`SIGNED`, `REJECTED`, `DEFERRED`, `POSTPONED`). */
export async function decide(
  chapterPath: string,
  decisionId: string,
  status: string,
): Promise<Decision> {
  return invoke<Decision>('decide', { chapterPath, decisionId, status })
}

/** Runs a signed decision's command inside the chapter. */
export async function runDecision(
  chapterPath: string,
  decisionId: string,
): Promise<RunRecord> {
  return invoke<RunRecord>('run_decision', { chapterPath, decisionId })
}

/** Hands an already-signed decision to the local coding agent. */
export async function runAgent(
  chapterPath: string,
  decisionId: string,
  task?: string,
): Promise<AgentRun> {
  return invoke<AgentRun>('run_agent', { chapterPath, decisionId, task })
}

/** Starts the Execute queue in the live console and returns its first snapshot. */
export async function startAgentQueue(
  chapterPath: string,
  decisionIds: string[],
): Promise<AgentRunView> {
  return invoke<AgentRunView>('start_agent_queue', { chapterPath, decisionIds })
}

/** Polls the live Execute run for one chapter. */
export async function agentRunView(chapterPath: string): Promise<AgentRunView> {
  return invoke<AgentRunView>('agent_run_view', { chapterPath })
}

/** Stops the active Execute queue or build chat. */
export async function cancelAgentRun(chapterPath: string): Promise<boolean> {
  return invoke<boolean>('cancel_agent_run', { chapterPath })
}

/** Sends a follow-up to the build agent's session; returns the new snapshot. */
export async function agentChat(
  chapterPath: string,
  message: string,
): Promise<AgentRunView> {
  return invoke<AgentRunView>('agent_chat', { chapterPath, message })
}

/** Signs and appends a user-authored surprise or decision. */
export async function addEntry(
  chapterPath: string,
  kind: 'decision' | 'surprise',
  text: string,
): Promise<Decision> {
  return invoke<Decision>('add_entry', { chapterPath, kind, text })
}

/**
 * Replaces a decision's text: the old block is deleted and a fresh unsigned
 * `PROPOSED` block with the same id is appended. Refused once the decision has
 * an execution record.
 */
export async function editDecision(
  chapterPath: string,
  id: string,
  action: string,
  parameters: string,
  what: string,
  why: string,
  details = '',
  values: ValuePair[] = [],
): Promise<Decision> {
  return invoke<Decision>('edit_decision', {
    chapterPath,
    id,
    action,
    parameters,
    what,
    why,
    details,
    values,
  })
}

/** Appends an unsigned proposal; the row's Sign button calls `decide`. */
export async function proposeEntry(
  chapterPath: string,
  kind: 'decision' | 'surprise',
  what: string,
  why: string,
  action: string,
  parameters: string,
  details = '',
  values: ValuePair[] = [],
): Promise<Decision> {
  return invoke<Decision>('propose_entry', {
    chapterPath,
    kind,
    what,
    why,
    details,
    action,
    parameters,
    values,
  })
}

/**
 * Deletes an unsigned proposal. The backend refuses a signed transition or an
 * execution record, so a signed or executed entry can never be removed.
 */
export async function deleteEntry(
  chapterPath: string,
  decisionId: string,
): Promise<Decision> {
  return invoke<Decision>('delete_entry', { chapterPath, decisionId })
}

export interface AgentDraft {
  /** The signed block that authorised the drafting run. */
  decision: Decision
  run: AgentRun
  /** The one-line draft, ready to edit in the composer. */
  text: string
}

/** Asks the agent for a one-line entry draft; nothing is signed until the user adds it. */
export async function draftEntry(
  chapterPath: string,
  kind: 'decision' | 'surprise',
  instruction: string,
  agent?: string,
  model?: string,
): Promise<AgentDraft> {
  return invoke<AgentDraft>('draft_entry', {
    chapterPath,
    kind,
    instruction,
    agent,
    model,
  })
}

/** Signs a decision for this task, then hands it to the local coding agent. */
export async function dispatchAgent(
  chapterPath: string,
  task: string,
  agent?: string,
  model?: string,
): Promise<AgentDispatch> {
  return invoke<AgentDispatch>('dispatch_agent', { chapterPath, task, agent, model })
}

/** Asks the agent for a snippet to insert at the cursor; touches no file. */
export async function agentInsert(
  chapterPath: string,
  stage: string,
  instruction: string,
  document: string,
  agent?: string,
  model?: string,
): Promise<AgentInsert> {
  return invoke<AgentInsert>('agent_insert', {
    chapterPath,
    stage,
    instruction,
    document,
    agent,
    model,
  })
}

/**
 * Records that a signed decision's work is done, without changing its status.
 * The log gains a `### Completed …` block; the decision stays SIGNED.
 */
export async function completeDecision(
  chapterPath: string,
  id: string,
  note = '',
): Promise<Decision> {
  return invoke<Decision>('complete_decision', { chapterPath, id, note })
}

/** Submits a signed decision's script over SSH and logs the job id. */
export async function submitJob(
  chapterPath: string,
  decisionId: string,
): Promise<JobSubmission> {
  return invoke<JobSubmission>('submit_job', { chapterPath, decisionId })
}

/** A Poke's answer: the submitted job's Slurm state. */
export interface JobState {
  host: string
  jobId: string
  /** `pending`, `running`, `completed`, `failed` or `unknown`. */
  state: string
  raw: string
}

/** Records the ssh host for a submitted job so Poke can ask the cluster. */
export async function jobSetHost(
  chapterPath: string,
  decisionId: string,
  host: string,
): Promise<void> {
  return invoke<void>('job_set_host', { chapterPath, decisionId, host })
}

/** Reads a submitted job's Slurm state and records it. */
export async function jobStatus(
  chapterPath: string,
  decisionId: string,
): Promise<JobState> {
  return invoke<JobState>('job_status', { chapterPath, decisionId })
}

/** Study root given on the command line, if any. */
export async function initialStudy(): Promise<string | null> {
  return invoke<string | null>('initial_study')
}

export async function appInfo(): Promise<AppInfo> {
  return invoke<AppInfo>('app_info')
}
