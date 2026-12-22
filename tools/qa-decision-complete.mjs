// QA helper: the explicit "Mark completed" action — a completion record that
// closes a signed decision without changing its status.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=decisions" &
//   node tools/qa-decision-complete.mjs /tmp/decision-complete.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-decision-complete.png'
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

const ID = 'e5c82b5e-43fc-463e-9e48-882cf8a6f69f'
const row = `document.querySelector('tr[data-decision="${ID}"]')`
const statusText = `${row}?.querySelector('.status')?.innerText.trim() ?? null`
const execButton = `${row}?.querySelector('.exec button')?.innerText.trim() ?? null`
const queueText = `document.querySelector('button[title*="Run the signed build decisions"]')?.innerText.trim() ?? ''`
const queueCount = `(() => {
  const match = (${queueText}).match(/\\d+/)
  return match ? Number(match[0]) : 0
})()`
const clickIn = (selector, label) => `${row}?.querySelector('${selector}')?.click()`
const clickButton = (label) => `(() => {
  const button = [...${row}.querySelectorAll('button')]
    .find((candidate) => candidate.innerText.trim() === ${JSON.stringify(label)})
  if (!button) throw new Error('button not found: ' + ${JSON.stringify(label)})
  button.click()
})()`

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=decisions`,
})
await sleep(2500)
await waitFor(`Boolean(${row})`, 5_000, 'the decision row')

// 1. Repair the signature so it is a verified build decision in the queue.
assert.equal(await evaluate(statusText), 'SIGNED')
assert.equal(await evaluate(`Boolean(${row}?.querySelector('.tick'))`), false)
await evaluate(clickButton('Sign'))
await waitFor(`Boolean(${row}?.querySelector('.tick'))`, 5_000, 'the verified decision')
await waitFor(`${queueCount} === 1`, 5_000, 'the decision in the EXECUTE queue')
assert.equal(
  await evaluate(`${row}?.querySelector('.completed') === null`),
  true,
  'a freshly signed decision is already completed',
)
assert.ok(
  await evaluate(`Boolean(${row}?.querySelector('.complete'))`),
  'the Mark completed button is missing',
)
console.log('completion: a signed decision offers Mark completed and is queued')

// 2. Complete it: the status stays SIGNED, a completion record is written, and
//    the decision leaves the EXECUTE queue.
await evaluate(clickIn('.complete'))
await waitFor(`Boolean(${row}?.querySelector('.completed'))`, 5_000, 'the completed mark')
assert.equal(await evaluate(statusText), 'SIGNED', 'completion changed the status')
await waitFor(`${queueCount} === 0`, 5_000, 'the decision leaving the queue')
assert.equal(await evaluate(execButton), '1 update', 'the completion record is not counted')
console.log('completion: the row is marked completed, stays signed and leaves the queue')

// 3. The record is an execution entry of kind `completed`.
await evaluate(clickIn('.exec button'))
await waitFor(`Boolean(document.querySelector('tr.exec-row'))`, 3_000, 'the execution list')
assert.match(
  await evaluate(`document.querySelector('tr.exec-row')?.innerText ?? ''`),
  /completed/i,
  'the completion record is not shown in the execution list',
)
console.log('completion: the completion record is visible with the other executions')

// 4. It is idempotent from the UI: the button is gone.
assert.equal(
  await evaluate(`${row}?.querySelector('.complete') === null`),
  true,
  'a completed decision still offers Mark completed',
)
console.log('completion: a completed decision offers no second completion')

const { data } = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(data, 'base64'))
console.log(`screenshot: ${out}`)
socket.close()
