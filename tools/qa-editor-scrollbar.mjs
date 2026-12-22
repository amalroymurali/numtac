// QA helper: the editor keeps a visible, theme-aware scrollbar on the right,
// including on the Paper background and in the Draft source editor.
//
//   npm run dev
//   Google Chrome --headless=new --remote-debugging-port=9222 ... &
//   node tools/qa-editor-scrollbar.mjs [screenshot.png]
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-editor-scrollbar.png'
const port = process.env.QA_PORT ?? '9222'
const base = process.env.QA_BASE ?? 'http://localhost:1420'

const pages = await (await fetch(`http://127.0.0.1:${port}/json`)).json()
const page = pages.find((candidate) => candidate.type === 'page')
if (!page) throw new Error('no page target; is Chrome running with --remote-debugging-port?')

const socket = new WebSocket(page.webSocketDebuggerUrl)
await new Promise((resolve, reject) => {
  socket.addEventListener('open', resolve, { once: true })
  socket.addEventListener('error', reject, { once: true })
})
let nextId = 1
const pending = new Map()
socket.addEventListener('message', (event) => {
  const message = JSON.parse(event.data)
  if (message.id && pending.has(message.id)) {
    const { resolve, reject } = pending.get(message.id)
    pending.delete(message.id)
    if (message.error) reject(new Error(JSON.stringify(message.error)))
    else resolve(message.result)
  }
})
function send(method, params = {}) {
  const id = nextId++
  socket.send(JSON.stringify({ id, method, params }))
  return new Promise((resolve, reject) => pending.set(id, { resolve, reject }))
}
const evaluate = async (expression) => {
  const result = await send('Runtime.evaluate', {
    expression,
    returnByValue: true,
    awaitPromise: true,
  })
  if (result.exceptionDetails) throw new Error(result.exceptionDetails.text ?? 'evaluation failed')
  return result.result?.value
}
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
const waitFor = async (expression, timeout = 8_000, label = expression) => {
  const started = Date.now()
  while (Date.now() - started < timeout) {
    if (await evaluate(expression)) return
    await sleep(100)
  }
  throw new Error(`timed out waiting for ${label}`)
}

const longDoc = Array.from(
  { length: 120 },
  (_, index) => `## Section ${index + 1}\n\nParagraph ${index + 1} with some text to make the document long.\n`,
).join('\n')

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=results`,
})
await sleep(2500)

const saved = await evaluate(`(() => {
  const keys = ['numtac.editorBackground', 'numtac.editorPalette', 'numtac.editorTextColor']
  return Object.fromEntries(keys.map((key) => [key, localStorage.getItem(key)]))
})()`)

try {
  await evaluate(`(() => {
    localStorage.setItem('numtac.editorBackground', 'paper')
    localStorage.setItem('numtac.editorPalette', 'nord')
    localStorage.setItem('numtac.editorTextColor', '#000000')
  })()`)
  await send('Page.reload')
  await sleep(2200)
  await evaluate(`window.__NUMTAC_DEMO__.appSave('chapter-01', 'results', ${JSON.stringify(longDoc)})`)
  await sleep(700)

  const paper = await evaluate(`(() => {
    const scroller = document.querySelector('.cm-scroller')
    const outline = document.querySelector('.outline-scroll')
    const pane = document.querySelector('.editor-pane')
    const editor = document.querySelector('.cm-editor')
    const cs = getComputedStyle(scroller)
    const thumb = getComputedStyle(scroller, '::-webkit-scrollbar-thumb')
    const p = pane.getBoundingClientRect()
    const e = editor.getBoundingClientRect()
    return {
      scrollable: scroller.scrollHeight > scroller.clientHeight,
      scrollbarWidth: scroller.offsetWidth - scroller.clientWidth,
      outlineWidth: outline ? outline.offsetWidth - outline.clientWidth : 0,
      outlineScrollable: outline ? outline.scrollHeight > outline.clientHeight : false,
      thumbColor: thumb.backgroundColor,
      bg: cs.backgroundColor,
      centered: Math.abs((p.left + p.width / 2) - (e.left + e.width / 2)),
    }
  })()`)
  assert.ok(paper.scrollable, 'the long Results document is not scrollable')
  assert.ok(
    paper.scrollbarWidth >= 8,
    `the Results editor lost its visible scrollbar (gutter ${paper.scrollbarWidth}px)`,
  )
  assert.notEqual(
    paper.thumbColor,
    'rgba(0, 0, 0, 0)',
    'the paper editor scrollbar thumb is transparent',
  )
  assert.ok(
    paper.outlineScrollable && paper.outlineWidth >= 8,
    `the outline lost its visible scrollbar (gutter ${paper.outlineWidth}px)`,
  )
  assert.ok(paper.centered <= 2, `the editor column is off-centre by ${paper.centered}px`)

  // Draft uses the source editor: its scrollbar and centred column must work too.
  await send('Page.navigate', {
    url: `${base}/demo.html?chapter=chapter-01&stage=draft`,
  })
  await sleep(2200)
  await evaluate(`window.__NUMTAC_DEMO__.appSave('chapter-01', 'draft', ${JSON.stringify(longDoc)})`)
  await sleep(700)
  const draft = await evaluate(`(() => {
    const scroller = document.querySelector('.cm-scroller')
    const pane = document.querySelector('.editor-pane')
    const editor = document.querySelector('.cm-editor')
    const p = pane.getBoundingClientRect()
    const e = editor.getBoundingClientRect()
    return {
      scrollable: scroller.scrollHeight > scroller.clientHeight,
      scrollbarWidth: scroller.offsetWidth - scroller.clientWidth,
      centered: Math.abs((p.left + p.width / 2) - (e.left + e.width / 2)),
      width: e.width,
    }
  })()`)
  assert.ok(draft.scrollable, 'the long Draft document is not scrollable')
  assert.ok(
    draft.scrollbarWidth >= 8,
    `the Draft editor lost its visible scrollbar (gutter ${draft.scrollbarWidth}px)`,
  )
  assert.ok(draft.centered <= 2, `the Draft editor column is off-centre by ${draft.centered}px`)

  const shot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out, Buffer.from(shot.data, 'base64'))
} finally {
  await evaluate(`(() => {
    const saved = ${JSON.stringify(saved)}
    for (const [key, value] of Object.entries(saved)) {
      if (value === null) localStorage.removeItem(key)
      else localStorage.setItem(key, value)
    }
  })()`)
}

console.log('editor-scrollbar: visible in Results (Paper) and Draft, columns centred')
console.log(`screenshot: ${out}`)
socket.close()
