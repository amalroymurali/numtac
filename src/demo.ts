// Dev-only UI harness.
//
// Mounts the real `App` with a study index captured from the real Rust backend
// (`cargo run --example dump_index -- ../samples/demo-study`) and the real
// sample documents, so every state — valid chapters, rejected chapter,
// violations panel, editor, preview, plots — can be inspected in a plain
// browser with no Tauri runtime.
//
//   npm run dev  →  http://localhost:1420/demo.html?chapter=chapter-01&stage=draft
//
// `demo.html` is not an input of the production build; it never ships.

import { mount } from 'svelte'
import 'katex/dist/katex.min.css'
import './app.css'
import App from './App.svelte'
import type { StageFile, StudyIndex } from './lib/api'
import { docs } from './lib/docs.svelte'
import type { Stage } from './lib/stages'
import { study } from './lib/study.svelte'
import fixture from '../samples/demo-index.json'

import draft01 from '../samples/demo-study/chapter-01/draft.qmd?raw'
import instruct01 from '../samples/demo-study/chapter-01/instruct.qmd?raw'
import results01 from '../samples/demo-study/chapter-01/results.qmd?raw'
import instruct02 from '../samples/demo-study/chapter-02/instruct.qmd?raw'

const index = fixture as unknown as StudyIndex
study.index = index
// The Vite dev server mirrors the Rust plot routes (see vite.config.ts).
study.previewBaseUrl = ''

const sources: Record<string, string> = {
  'chapter-01::instruct': instruct01,
  'chapter-01::draft': draft01,
  'chapter-01::results': results01,
  'chapter-02::instruct': instruct02,
}

for (const [key, text] of Object.entries(sources)) {
  const [chapterId, stage] = key.split('::') as [string, Stage]
  const chapter = index.chapters.find((entry) => entry.id === chapterId)
  if (!chapter) continue

  const file: StageFile = {
    path: `${chapter.path}/${stage}.qmd`,
    stage,
    text,
    bytes: text.length,
    modifiedAtMs: Date.now(),
  }

  docs.entries[key] = { key, chapterId, stage, status: 'ready', file, error: null }
}

const params = new URLSearchParams(location.search)
const requestedChapter = params.get('chapter')
const requestedStage = params.get('stage')

study.selectedId =
  index.chapters.find((chapter) => chapter.id === requestedChapter)?.id ??
  index.chapters[0]?.id ??
  null

if (requestedStage) study.setStage(requestedStage as Stage)
if (params.get('pane') === 'plots') study.setRightPane('plots')

const target = document.getElementById('app')
if (!target) throw new Error('#app mount point is missing from demo.html')

mount(App, { target })
