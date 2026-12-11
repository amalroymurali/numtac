// QA helper: a decision whose last run failed is marked failed, leaves the
// execute queue, and is only run again from its explicit Retry button.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=decisions" &
//   node tools/qa-failed-decision.mjs /tmp/failed-decision.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'failed-decision.png'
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
const row = (id) => `document.querySelector('tr[data-decision="${id}"]')`
const clickTab = async (label) => {
  await evaluate(
    `[...document.querySelectorAll('button')].find((b) => b.innerText.trim() === ${JSON.stringify(label)})?.click()`,
  )
  await sleep(500)
}
const screenshot = async () => {
  const { data } = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out, Buffer.from(data, 'base64'))
}

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', { url: `${base}/demo.html?chapter=chapter-01&stage=decisions` })
await sleep(2500)

// Draft a build decision (no command parameters, so it joins the queue):
// New decision lands in the ScratchPad, the What is typed there, then pushed.
const what = 'QA failed decision'
await evaluate(
  `[...document.querySelectorAll('button')].find((b) => b.innerText.trim() === 'New decision')?.click()`,
)
await waitFor(
  `document.querySelector('[data-stage][aria-selected="true"]')?.dataset.stage === 'scratchpad'`,
  5_000,
  'the ScratchPad',
)
await waitFor(
  `(document.querySelector('.cm-content')?.innerText ?? '').includes('Decision draft')`,
  5_000,
  'the decision template',
)
await evaluate(`document.querySelector('.cm-content')?.focus()`)
await send('Input.insertText', { text: what })
await sleep(300)
await evaluate(
  `[...document.querySelectorAll('button')].find((b) => b.innerText.includes('Push as proposal'))?.click()`,
)
await waitFor(
  `document.querySelector('[data-stage][aria-selected="true"]')?.dataset.stage === 'decisions'`,
  5_000,
  'the Decisions panel',
)
await waitFor(
  `Boolean([...document.querySelectorAll('tr[data-decision]')].find((row) => row.innerText.includes(${JSON.stringify(what)})))`,
  5_000,
  'the pushed proposal',
)

const id = await evaluate(`(() => {
  const tr = [...document.querySelectorAll('tr[data-decision]')].find((row) => row.innerText.includes(${JSON.stringify(what)}))
  return tr?.dataset.decision ?? null
})()`)
assert.ok(id, 'the drafted decision has no row')
const rowFor = `document.querySelector('tr[data-decision="${id}"]')`

// Sign it so it becomes a queue candidate.
await evaluate(
  `[...${rowFor}.querySelectorAll('button')].find((b) => b.innerText.trim() === 'Sign')?.click()`,
)
await waitFor(`${rowFor}?.innerText.includes('SIGNED')`, 5_000, 'the signature')
const before = await evaluate(
  `[...document.querySelectorAll('button')].find((b) => b.innerText.startsWith('EXECUTE'))?.innerText`,
)
assert.match(before ?? '', /EXECUTE 1/, 'the signed decision is not queued')

// A run that failed.
await evaluate(`window.__NUMTAC_DEMO__.failExecution(${JSON.stringify(id)})`)
await clickTab('Instructions')
await clickTab('Decisions')
await waitFor(`Boolean(${rowFor})`, 5_000, 'the decisions table')

const state = await evaluate(`JSON.stringify({
  failed: ${rowFor}?.innerText.includes('failed') ?? false,
  execute: [...document.querySelectorAll('button')].find((b) => b.innerText.startsWith('EXECUTE'))?.innerText ?? null,
  executeDisabled: [...document.querySelectorAll('button')].find((b) => b.innerText.startsWith('EXECUTE'))?.disabled ?? null,
  retry: [...${rowFor}?.querySelectorAll('button') ?? []].some((b) => b.innerText.trim() === 'Retry'),
})`)
const seen = JSON.parse(state)
assert.ok(seen.failed, 'the failed run is not shown on the row')
assert.match(seen.execute ?? '', /EXECUTE 0/, 'the failed decision is still in the queue')
assert.ok(seen.executeDisabled, 'the execute button is still enabled with nothing to run')
assert.ok(seen.retry, 'the failed decision has no Retry button')

// Retry runs it explicitly, opening the console.
await evaluate(
  `[...${rowFor}.querySelectorAll('button')].find((b) => b.innerText.trim() === 'Retry')?.click()`,
)
await waitFor(
  `Boolean(document.querySelector('[aria-label="Build agent console"]'))`,
  5_000,
  'the agent console',
)

await screenshot()
console.log('failed: the row says failed and the decision leaves the queue')
console.log('failed: Retry runs it explicitly and opens the console')
console.log(`screenshot: ${out}`)
socket.close()
