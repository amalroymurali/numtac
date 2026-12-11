// QA helper: a postponed decision leaves the timeline, waits at the end with
// no decision time, and comes back when it is signed or rejected.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=decisions" &
//   node tools/qa-postponed-order.mjs /tmp/postponed.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'postponed.png'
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
const waitFor = async (expression, timeout, label) => {
  const deadline = Date.now() + timeout
  while (Date.now() < deadline) {
    if (await evaluate(expression)) return
    await sleep(100)
  }
  throw new Error(`timed out waiting for ${label}`)
}

// The decisions group is the second table; rows are in panel order.
const rows = `[...document.querySelectorAll('.group')][1].querySelectorAll('tbody tr')`
const ids = `[...${rows}].map((row) => row.dataset.decision)`
const times = `[...${rows}].map((row) => row.children[1].innerText.trim())`
const statuses = `[...${rows}].map((row) => row.querySelector('.status')?.innerText.trim() ?? '')`
const clickOn = (id, label) =>
  `[...document.querySelector('tr[data-decision="${id}"]').querySelectorAll('button')].find((b) => b.innerText.trim() === ${JSON.stringify(label)})?.click()`

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=decisions`,
})
await sleep(2500)
await waitFor(`${rows}.length >= 3`, 5_000, 'the decisions table')

const before = await evaluate(ids)
assert.deepEqual(
  before,
  ['7d1f0c4a', 'c2b8e510', 'e5c82b5e-43fc-463e-9e48-882cf8a6f69f'],
  'the table is not chronological to begin with',
)

// Postpone the middle decision: it must leave the timeline for the end.
await evaluate(clickOn('c2b8e510', 'Postpone'))
await waitFor(`(${statuses})[2] === 'POSTPONED'`, 5_000, 'the postponed row to move')
assert.deepEqual(
  await evaluate(ids),
  ['7d1f0c4a', 'e5c82b5e-43fc-463e-9e48-882cf8a6f69f', 'c2b8e510'],
  'a postponed decision did not move to the end',
)
assert.equal(
  (await evaluate(times))[2],
  '—',
  'a postponed decision still shows a decision time',
)
console.log('postpone: the decision moves to the end with no decision time')

// Sign it: it takes the signing time and a real place in the timeline.
await evaluate(clickOn('c2b8e510', 'Sign'))
await waitFor(`(${statuses})[2] === 'SIGNED'`, 5_000, 'the signed row')
assert.notEqual(
  (await evaluate(times))[2],
  '—',
  'a signed decision has no decision time',
)
assert.match(
  (await evaluate(times))[2],
  /^\d{4}-\d{2}-\d{2}T/,
  'the decision time is not an ISO timestamp',
)
assert.deepEqual(
  await evaluate(ids),
  ['7d1f0c4a', 'e5c82b5e-43fc-463e-9e48-882cf8a6f69f', 'c2b8e510'],
  'signing did not keep the decision in its (now latest) place',
)
console.log('postpone: signing restores a real decision time and a timeline place')

// Rejecting a postponed decision does the same.
await evaluate(clickOn('7d1f0c4a', 'Postpone'))
await waitFor(`(${statuses})[2] === 'POSTPONED'`, 5_000, 'the second postponed row')
assert.deepEqual(await evaluate(ids), [
  'e5c82b5e-43fc-463e-9e48-882cf8a6f69f',
  'c2b8e510',
  '7d1f0c4a',
])
await evaluate(clickOn('7d1f0c4a', 'Reject'))
await waitFor(`(${statuses})[2] === 'REJECTED'`, 5_000, 'the rejected row')
assert.notEqual((await evaluate(times))[2], '—', 'a rejected decision has no decision time')
console.log('postpone: rejecting restores the decision time too')

const { data } = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(data, 'base64'))
console.log(`screenshot: ${out}`)
socket.close()
