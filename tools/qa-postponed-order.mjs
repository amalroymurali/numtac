// QA helper: a decision has a time only once it is decided. Proposals and
// postponements carry no decision time and wait at the end of the list; Sign,
// Reject and Postpone are what stamp it.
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

const rows = `[...document.querySelectorAll('.group')][1].querySelectorAll('tbody tr')`
const ids = `[...${rows}].map((row) => row.dataset.decision)`
const times = `[...${rows}].map((row) => row.children[1].innerText.trim())`
const row = (id) => `document.querySelector('tr[data-decision="${id}"]')`
const timeOf = (id) => `${row(id)}?.children[1].innerText.trim() ?? null`
const statusOf = (id) => `${row(id)}?.querySelector('.status')?.innerText.trim() ?? null`
const isLast = (id) => `${ids}.at(-1) === ${JSON.stringify(id)}`
const clickOn = (id, label) =>
  `[...${row(id)}.querySelectorAll('button')].find((b) => b.innerText.trim() === ${JSON.stringify(label)})?.click()`

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=decisions`,
})
await sleep(2500)
await waitFor(`${rows}.length >= 3`, 5_000, 'the decisions table')

// 1. The proposal has no decision time and waits at the end.
assert.equal(await evaluate(isLast('7d1f0c4a')), true, 'the proposal is not last')
assert.equal(await evaluate(statusOf('7d1f0c4a')), 'PROPOSED')
assert.equal(await evaluate(timeOf('7d1f0c4a')), '—', 'a proposal shows a decision time')
const decidedTimes = (await evaluate(times)).filter((time) => time !== '—')
assert.ok(
  decidedTimes.every((time) => /^\d{4}-\d{2}-\d{2}T/.test(time)),
  'a decided row has no decision time',
)
console.log('time: a proposal has no decision time and waits at the end')

// 2. Postponing a decided entry takes its time away and moves it to the end.
await evaluate(clickOn('c2b8e510', 'Postpone'))
await waitFor(`${statusOf('c2b8e510')} === 'POSTPONED'`, 5_000, 'the postponed row')
assert.equal(await evaluate(isLast('c2b8e510')), true, 'the postponed row is not last')
assert.equal(await evaluate(timeOf('c2b8e510')), '—', 'a postponed decision kept its time')
console.log('time: postponing removes the decision time and moves the row to the end')

// 3. Signing stamps a fresh decision time.
await evaluate(clickOn('c2b8e510', 'Sign'))
await waitFor(`${statusOf('c2b8e510')} === 'SIGNED'`, 5_000, 'the signed row')
assert.match(
  await evaluate(timeOf('c2b8e510')),
  /^\d{4}-\d{2}-\d{2}T/,
  'signing did not stamp a decision time',
)
console.log('time: signing stamps the decision time')

// 4. Postponing the proposal keeps it undecided; rejecting stamps a time.
await evaluate(clickOn('7d1f0c4a', 'Postpone'))
await waitFor(`${statusOf('7d1f0c4a')} === 'POSTPONED'`, 5_000, 'the postponed proposal')
assert.equal(await evaluate(isLast('7d1f0c4a')), true)
assert.equal(await evaluate(timeOf('7d1f0c4a')), '—')
await evaluate(clickOn('7d1f0c4a', 'Reject'))
await waitFor(`${statusOf('7d1f0c4a')} === 'REJECTED'`, 5_000, 'the rejected row')
assert.match(
  await evaluate(timeOf('7d1f0c4a')),
  /^\d{4}-\d{2}-\d{2}T/,
  'rejecting did not stamp a time',
)
assert.ok(
  (await evaluate(times)).every((time) => /^\d{4}-\d{2}-\d{2}T/.test(time)),
  'a row is still undecided after every entry was answered',
)
console.log('time: rejecting stamps the decision time too')

const { data } = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(data, 'base64'))
console.log(`screenshot: ${out}`)
socket.close()
