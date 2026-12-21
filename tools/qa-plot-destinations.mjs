// QA helper: HTML plots request the screen artifact and fall back to the
// publication artifact when resolution fails.
//
//   npm run dev
//   Google Chrome --headless=new --remote-debugging-port=9222 ... &
//   node tools/qa-plot-destinations.mjs [screenshot.png]
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-plot-destinations.png'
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

await send('Page.enable')
await send('Runtime.enable')

// 1. Results live editor swaps to the screen artifact.
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=results`,
})
await sleep(2500)
await evaluate(`document.querySelector('.cm-content').focus()`)
await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'a', code: 'KeyA', modifiers: 4 })
await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'a', code: 'KeyA', modifiers: 4 })
await send('Input.insertText', {
  text: '![Velocity profile](plots/velocity-profile.html){#fig-profile}\n\nAfter the plot.',
})
await sleep(400)
const linePoint = await evaluate(`(() => {
  const line = [...document.querySelectorAll('.cm-line')]
    .find((candidate) => candidate.textContent.includes('After the plot'))
  if (!line) return null
  const rect = line.getBoundingClientRect()
  return { x: rect.left + 30, y: rect.top + rect.height / 2 }
})()`)
assert.ok(linePoint, 'the results prose line is missing')
await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: linePoint.x, y: linePoint.y, button: 'left', clickCount: 1 })
await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: linePoint.x, y: linePoint.y, button: 'left', clickCount: 1 })
await waitFor(`Boolean(document.querySelector('iframe.cm-lp-plot'))`, 6_000, 'the Results plot iframe')
await waitFor(
  `document.querySelector('iframe.cm-lp-plot')?.dataset.resolvedDestination === 'screen'`,
  3_000,
  'Results to resolve the screen artifact',
)
assert.ok(
  await evaluate(`document.querySelector('iframe.cm-lp-plot').getAttribute('src').endsWith('/plots/chapter-01/velocity-profile.screen.html')`),
  'the Results iframe did not swap to the screen artifact',
)

// 2. Markdown preview in Draft uses the screen artifact too.
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=draft`,
})
await sleep(2500)
await evaluate(
  `window.__NUMTAC_DEMO__.appSave('chapter-01', 'draft', '![Velocity profile](plots/velocity-profile.html){#fig-profile}\\n')`,
)
await waitFor(`Boolean(document.querySelector('.plot-frame iframe.plot-embed'))`, 6_000, 'the preview iframe')
await waitFor(
  `document.querySelector('.plot-frame iframe.plot-embed')?.dataset.resolvedDestination === 'screen'`,
  3_000,
  'preview to resolve the screen artifact',
)
assert.ok(
  await evaluate(`document.querySelector('.plot-frame iframe.plot-embed').getAttribute('src').endsWith('/plots/chapter-01/velocity-profile.screen.html')`),
  'the preview iframe did not swap to the screen artifact',
)

// 3. If destination resolution rejects, the publication iframe remains.
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=results`,
})
await sleep(2500)
await evaluate(`(() => {
  const real = window.__TAURI_INTERNALS__.invoke
  window.__TAURI_INTERNALS__.invoke = async (command, args) => {
    if (command === 'resolve_plot_artifact') throw { code: 'io', message: 'simulated failure' }
    return real(command, args)
  }
})()`)
await evaluate(`document.querySelector('.cm-content').focus()`)
await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'a', code: 'KeyA', modifiers: 4 })
await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'a', code: 'KeyA', modifiers: 4 })
await send('Input.insertText', {
  text: '![Velocity profile](plots/velocity-profile.html){#fig-profile}\n\nAfter the plot.',
})
await sleep(400)
const fallbackPoint = await evaluate(`(() => {
  const line = [...document.querySelectorAll('.cm-line')]
    .find((candidate) => candidate.textContent.includes('After the plot'))
  if (!line) return null
  const rect = line.getBoundingClientRect()
  return { x: rect.left + 30, y: rect.top + rect.height / 2 }
})()`)
assert.ok(fallbackPoint, 'the fallback prose line is missing')
await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: fallbackPoint.x, y: fallbackPoint.y, button: 'left', clickCount: 1 })
await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: fallbackPoint.x, y: fallbackPoint.y, button: 'left', clickCount: 1 })
await waitFor(`Boolean(document.querySelector('iframe.cm-lp-plot'))`, 6_000, 'the fallback iframe')
await sleep(500)
assert.ok(
  await evaluate(`document.querySelector('iframe.cm-lp-plot').getAttribute('src').endsWith('/plots/chapter-01/velocity-profile.html')`),
  'a failed resolution did not keep the publication iframe',
)
assert.equal(
  await evaluate(`document.querySelector('iframe.cm-lp-plot').dataset.resolvedDestination`),
  'publication',
  'the fallback destination was not marked as publication',
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log('plot-destinations: screen variant selected, publication fallback preserved')
console.log(`screenshot: ${out}`)
socket.close()
