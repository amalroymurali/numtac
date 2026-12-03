// Dev-only UI harness.
//
// Mounts the real `App` with a study index captured from the real Rust backend
// (`cargo run --example dump_index -- ../samples/demo-study`), so every loaded
// state — valid chapters, rejected chapter, violations panel — can be inspected
// in a plain browser with no Tauri runtime.
//
//   npm run dev  →  http://localhost:1420/demo.html?chapter=chapter-03
//
// `demo.html` is not an input of the production build; it never ships.

import { mount } from 'svelte'
import './app.css'
import App from './App.svelte'
import type { StudyIndex } from './lib/api'
import { study } from './lib/study.svelte'
import fixture from '../samples/demo-index.json'

const index = fixture as unknown as StudyIndex
study.index = index

const requested = new URLSearchParams(location.search).get('chapter')
study.selectedId =
  index.chapters.find((chapter) => chapter.id === requested)?.id ??
  index.chapters[0]?.id ??
  null

const target = document.getElementById('app')
if (!target) throw new Error('#app mount point is missing from demo.html')

mount(App, { target })
