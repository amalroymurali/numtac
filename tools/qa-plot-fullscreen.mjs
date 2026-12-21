// QA helper: an HTML plot in the Results preview gets a full-screen button.
//
//   npm run dev
//   Google Chrome --headless=new --remote-debugging-port=9222 ... &
//   node tools/qa-plot-fullscreen.mjs [screenshot.png]
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-plot-fullscreen.png'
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
await waitFor(`Boolean(document.querySelector('iframe.cm-lp-plot'))`, 6_000, 'the HTML plot iframe')
await waitFor(`Boolean(document.querySelector('.cm-lp-plot-fullscreen'))`, 3_000, 'the full-screen button')
assert.equal(
  await evaluate(`document.querySelector('.cm-lp-figure > iframe.cm-lp-plot') !== null`),
  true,
  'the plot iframe was not inside its figure widget',
)

const point = await evaluate(`(() => {
  const button = document.querySelector('.cm-lp-plot-fullscreen')
  const rect = button.getBoundingClientRect()
  return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 }
})()`)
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
await waitFor(
  `Boolean(document.fullscreenElement) || Boolean(document.querySelector('.cm-lp-plot-maximized'))`,
  3_000,
  'the plot to enter full screen',
)
assert.equal(
  await evaluate(`document.querySelector('.cm-lp-plot-fullscreen')?.getAttribute('title')`),
  'Exit full screen (Esc)',
  'the full-screen button did not switch to exit',
)

await send('Input.dispatchKeyEvent', {
  type: 'keyDown',
  key: 'Escape',
  code: 'Escape',
})
await send('Input.dispatchKeyEvent', {
  type: 'keyUp',
  key: 'Escape',
  code: 'Escape',
})
await waitFor(
  `!document.fullscreenElement && !document.querySelector('.cm-lp-plot-maximized')`,
  3_000,
  'the plot to leave full screen',
)
assert.equal(
  await evaluate(`document.querySelector('.cm-lp-plot-fullscreen')?.getAttribute('title')`),
  'Full screen plot',
  'the full-screen button did not return to its normal title',
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log('plot-fullscreen: Results HTML plot enters and leaves full screen')
console.log(`screenshot: ${out}`)
socket.close()
