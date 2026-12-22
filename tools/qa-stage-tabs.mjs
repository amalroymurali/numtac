// QA helper: the stage strip keeps the six working tabs on the left (movable,
// saved) and pins Dashboard, BillBoard and Decisions to the right of the same strip.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=scratchpad" &
//   node tools/qa-stage-tabs.mjs /tmp/stage-tabs.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'stage-tabs.png'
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
  if (result.exceptionDetails) {
    throw new Error(result.exceptionDetails.text ?? 'evaluation failed')
  }
  return result.result?.value
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
const order = `[...document.querySelectorAll('.tabs button')].map((b) => b.dataset.stage)`

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=scratchpad`,
})
await sleep(2500)
await evaluate(`localStorage.removeItem('numtac.stageOrder')`)
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=scratchpad`,
})
await sleep(2000)

assert.deepEqual(
  await evaluate(order),
  ['instruct', 'scratchpad', 'results', 'present', 'draft', 'publish', 'dashboard', 'billboard', 'decisions'],
  'the default strip is not the six left tabs then the three pinned ones',
)
assert.equal(
  await evaluate(
    `[...document.querySelectorAll('.tabs button')].slice(-3).every((b) => b.classList.contains('pinned'))`,
  ),
  true,
  'Dashboard, BillBoard and Decisions are not pinned',
)
assert.equal(
  await evaluate(
    `[...document.querySelectorAll('.tabs button')].slice(0, 6).every((b) => b.getAttribute('draggable') === 'true')`,
  ),
  true,
  'the left tabs are not draggable',
)

// Alt+Left on ScratchPad moves it to the front, the way a drag would.
await evaluate(`(() => {
  const button = [...document.querySelectorAll('.tabs button')].find((b) => b.dataset.stage === 'scratchpad')
  button.focus()
  button.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', altKey: true, bubbles: true }))
})()`)
await sleep(300)
assert.deepEqual(
  await evaluate(order),
  ['scratchpad', 'instruct', 'results', 'present', 'draft', 'publish', 'dashboard', 'billboard', 'decisions'],
  'Alt+Left did not move ScratchPad to the front',
)
assert.equal(
  await evaluate(`localStorage.getItem('numtac.stageOrder')`),
  '["scratchpad","instruct","results","present","draft","publish"]',
  'the new order was not saved',
)

// The order survives a reload; the pinned tabs stay where they are.
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=scratchpad`,
})
await sleep(2000)
assert.deepEqual(
  await evaluate(order),
  ['scratchpad', 'instruct', 'results', 'present', 'draft', 'publish', 'dashboard', 'billboard', 'decisions'],
  'the saved order did not survive a reload',
)

await evaluate(`localStorage.removeItem('numtac.stageOrder')`)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))

console.log('tabs: six working tabs on the left, Dashboard, BillBoard and Decisions pinned right')
console.log('tabs: Alt+Left moves a tab to the front and the order is saved across reloads')
console.log(`screenshot: ${out}`)
socket.close()
