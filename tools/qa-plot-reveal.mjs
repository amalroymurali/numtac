// QA helper: a plot in Results (and the markdown preview) can be revealed on
// disk in Finder.
//
//   npm run dev
//   Google Chrome --headless=new --remote-debugging-port=9222 ... &
//   node tools/qa-plot-reveal.mjs [screenshot.png]
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-plot-reveal.png'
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
const clickAt = async (selector) => {
  const point = await evaluate(`(() => {
    const el = document.querySelector(${JSON.stringify(selector)})
    if (!el) return null
    const rect = el.getBoundingClientRect()
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 }
  })()`)
  assert.ok(point, `${selector} is missing`)
  await send('Input.dispatchMouseEvent', {
    type: 'mousePressed',
    x: point.x,
    y: point.y,
    button: 'left',
    clickCount: 1,
  })
  await send('Input.dispatchMouseEvent', {
    type: 'mouseReleased',
    x: point.x,
    y: point.y,
    button: 'left',
    clickCount: 1,
  })
}

await send('Page.enable')
await send('Runtime.enable')

// 1. Results live editor figure.
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=results`,
})
await sleep(2500)
await evaluate(`document.querySelector('.cm-content').focus()`)
await send('Input.dispatchKeyEvent', {
  type: 'keyDown',
  key: 'a',
  code: 'KeyA',
  modifiers: 4,
})
await send('Input.dispatchKeyEvent', {
  type: 'keyUp',
  key: 'a',
  code: 'KeyA',
  modifiers: 4,
})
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
await send('Input.dispatchMouseEvent', {
  type: 'mousePressed',
  x: linePoint.x,
  y: linePoint.y,
  button: 'left',
  clickCount: 1,
})
await send('Input.dispatchMouseEvent', {
  type: 'mouseReleased',
  x: linePoint.x,
  y: linePoint.y,
  button: 'left',
  clickCount: 1,
})
await sleep(300)
await waitFor(`Boolean(document.querySelector('.cm-lp-plot-reveal'))`, 6_000, 'the Results reveal button')
await clickAt('.cm-lp-plot-reveal')
await waitFor(
  `window.__NUMTAC_DEMO__.revealedPlots().length === 1`,
  3_000,
  'Results to reveal the plot',
)
const first = await evaluate(`window.__NUMTAC_DEMO__.revealedPlots()[0]`)
assert.ok(
  first.endsWith('/chapter-01/plots/velocity-profile.html'),
  `unexpected revealed path: ${first}`,
)
await waitFor(
  `document.body.innerText.includes('Revealed plots/velocity-profile.html in Finder')`,
  3_000,
  'the reveal confirmation',
)

// 2. The markdown preview in Draft has the same Finder button.
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=draft`,
})
await sleep(2500)
await evaluate(
  `window.__NUMTAC_DEMO__.appSave('chapter-01', 'draft', '![Velocity profile](plots/velocity-profile.html){#fig-profile width=900px height=500px}\\n')`,
)
await waitFor(`Boolean(document.querySelector('.plot-reveal'))`, 6_000, 'the preview reveal button')
assert.equal(
  await evaluate(`(() => {
    const frame = document.querySelector('.plot-frame iframe.plot-embed')
    return [frame?.dataset.plotWidth, frame?.dataset.plotHeight].join('x')
  })()`),
  '900x500',
  'the preview did not carry the figure width/height attributes',
)
await sleep(300)
await evaluate(`(() => {
  const button = document.querySelector('.plot-reveal')
  button.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }))
})()`)
await waitFor(
  `window.__NUMTAC_DEMO__.revealedPlots().length === 1`,
  3_000,
  'the preview to reveal the plot',
)
const second = await evaluate(`window.__NUMTAC_DEMO__.revealedPlots()[0]`)
assert.ok(
  second.endsWith('/chapter-01/plots/velocity-profile.html'),
  `unexpected preview revealed path: ${second}`,
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log('plot-reveal: Results figure and preview reveal the plot on disk')
console.log(`screenshot: ${out}`)
socket.close()
