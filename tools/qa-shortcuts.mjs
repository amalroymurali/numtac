// QA helper: ⌘1…⌘9 select the panels in tab-strip order, and ⌘/ opens the
// shortcut cheat sheet.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=instruct" &
//   node tools/qa-shortcuts.mjs /tmp/shortcuts.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'shortcuts.png'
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
const send = (method, params = {}) => {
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
  if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails))
  return result.result?.value
}
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
const press = async (key) => {
  await evaluate(
    `window.dispatchEvent(new KeyboardEvent('keydown', { key: ${JSON.stringify(key)}, metaKey: true, bubbles: true }))`,
  )
  await sleep(250)
}
const activeStage = () =>
  evaluate(
    `document.querySelector('[data-stage][aria-selected="true"]')?.dataset.stage ?? null`,
  )

await send('Page.enable')
await send('Runtime.enable')

// A previous QA moves the tabs and persists the order; start from the default.
await send('Page.navigate', { url: `${base}/demo.html?chapter=chapter-01&stage=instruct` })
await sleep(1500)
await evaluate(`localStorage.removeItem('numtac.stageOrder')`)
await send('Page.navigate', { url: `${base}/demo.html?chapter=chapter-01&stage=instruct` })
await sleep(2500)

const expected = [
  ['1', 'instruct'],
  ['2', 'scratchpad'],
  ['3', 'billboard'],
  ['4', 'results'],
  ['5', 'present'],
  ['6', 'draft'],
  ['7', 'publish'],
  ['8', 'dashboard'],
  ['9', 'decisions'],
]

for (const [key, stage] of expected) {
  await press(key)
  assert.equal(await activeStage(), stage, `⌘${key} did not select ${stage}`)
}

// ⌘/ opens the cheat sheet; Escape closes it.
await press('/')
assert.ok(
  await evaluate(
    `Boolean(document.querySelector('[aria-label="Keyboard shortcuts"]'))`,
  ),
  '⌘/ did not open the shortcut cheat sheet',
)
await evaluate(
  `window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`,
)
await sleep(250)
assert.ok(
  !(await evaluate(
    `Boolean(document.querySelector('[aria-label="Keyboard shortcuts"]'))`,
  )),
  'Escape did not close the shortcut cheat sheet',
)

const { data } = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(data, 'base64'))
console.log('shortcuts: ⌘1…⌘9 select the nine panels in tab-strip order')
console.log('shortcuts: ⌘/ opens the cheat sheet and Escape closes it')
console.log(`screenshot: ${out}`)
socket.close()
