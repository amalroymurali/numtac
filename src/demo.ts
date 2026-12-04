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
  Decision,
  PlotEntry,
  ProvenanceReport,
  StageFile,
  StudyIndex,
} from './lib/api'
import { docs } from './lib/docs.svelte'
import type { Stage } from './lib/stages'
import { study } from './lib/study.svelte'
import decisionsFixture from '../samples/demo-decisions.json'
import provenanceFixture from '../samples/demo-provenance.json'
import fixture from '../samples/demo-index.json'

import draft01 from '../samples/demo-study/chapter-01/draft.qmd?raw'
import instruct01 from '../samples/demo-study/chapter-01/instruct.qmd?raw'
import results01 from '../samples/demo-study/chapter-01/results.qmd?raw'
import workbench01 from '../samples/demo-study/chapter-01/workbench.qmd?raw'
import instruct02 from '../samples/demo-study/chapter-02/instruct.qmd?raw'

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
  'chapter-01::workbench': workbench01,
  'chapter-01::results': results01,
  'chapter-01::draft': draft01,
  'chapter-02::instruct': instruct02,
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

function appendWorkbenchBlock(block: string): void {
  const key = 'chapter-01::workbench'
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

function demoStamp(): string {
  return new Date().toISOString().slice(0, 19) + 'Z'
}

// A fake `window.__TAURI_INTERNALS__.invoke`, which is all `invoke()` needs.
;(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
  async invoke(command: string, args: Record<string, unknown> = {}) {
    switch (command) {
      case 'open_study':
        return index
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

      case 'list_decisions':
        return decisionsState

      case 'decide': {
        const decision = decisionsState.find((entry) => entry.id === args.decisionId)
        if (!decision) fail('unknownDecision', `no decision with id ${String(args.decisionId)}`)

        decision.status = String(args.status)
        decision.verified = true
        decision.historyCount += 1
        decision.signature = `demo-${decision.historyCount}`
        appendWorkbenchBlock(
          `## Decision ${demoStamp()} [${decision.status}]\n- id: ${decision.id}\n- action: ${decision.action ?? ''}\n- parameters: ${decision.parameters ?? '{}'}\n- signature: demo-${decision.historyCount}\n- signed-by: demo\n- signed-at: ${demoStamp()}`,
        )
        return { ...decision }
      }

      case 'run_decision': {
        const decision = decisionsState.find((entry) => entry.id === args.decisionId)
        if (!decision) fail('unknownDecision', `no decision with id ${String(args.decisionId)}`)
        if (decision.status !== 'SIGNED' || !decision.verified) {
          fail('notSigned', 'only a verified SIGNED decision can run')
        }

        appendWorkbenchBlock(
          `### Run ${demoStamp()} [ok]\n- decision: ${decision.id}\n- command: bash code/echo.sh\n- exit-code: 0\n- duration-ms: 12\n- sandbox: none\n\n~~~text\nNumTacStudio smoke test\nchapter: chapter-01\n~~~`,
        )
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

      case 'submit_job':
        fail('sshNotConfigured', 'the demo backend has no cluster to submit to')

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

      case 'append_workbench_entry': {
        const key = 'chapter-01::workbench'
        const file = files.get(key)
        if (!file) fail('notFound', 'the demo backend has no workbench fixture')

        const body = String(args.markdown).trim()
        if (!body) fail('emptyEntry', 'nothing to append')

        const separator = file.text === ''
          ? ''
          : file.text.endsWith('\n\n')
            ? ''
            : file.text.endsWith('\n')
              ? '\n'
              : '\n\n'
        const payload = `${separator}${body}\n`
        const text = file.text + payload
        const saved: StageFile = {
          ...file,
          text,
          bytes: byteLength(text),
          modifiedAtMs: Date.now(),
          fingerprint: nextFingerprint(),
        }
        files.set(key, saved)

        return {
          bytesAppended: payload.length,
          totalBytes: text.length,
          fingerprint: saved.fingerprint,
          modifiedAtMs: saved.modifiedAtMs,
        }
      }

      case 'list_plots': {
        const chapter = chapterIdOf(String(args.chapterPath))
        const response = await fetch(`/plots/${encodeURIComponent(chapter)}/_index.json`)
        if (!response.ok) fail('plotIndexUnavailable', 'the dev server is not serving the plot index')
        return (await response.json()) as PlotEntry[]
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
if (pane === 'plots' || pane === 'provenance') study.setRightPane(pane)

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

const target = document.getElementById('app')
if (!target) throw new Error('#app mount point is missing from demo.html')

mount(App, { target })
