// QA helper: a proposal can be added and signed while Execute is running.
// Dev tooling only; not part of the app.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=decisions" &
//   node tools/qa-execute-append.mjs /tmp/execute-append.png

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-execute-append.png'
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

async function waitFor(expression, timeout = 10_000, label = expression) {
  const started = Date.now()
  while (Date.now() - started < timeout) {
    if (await evaluate(expression)) return
    await sleep(100)
  }
  throw new Error(`timed out waiting for ${label}`)
}

const execute = `document.querySelector('button.execute')`
const panel = `document.querySelector('.panel[aria-label="Build agent console"]')`
const status = `document.querySelector('.panel[aria-label="Build agent console"] .status')?.textContent.trim()`
const closeConsole = `(() => {
  const button = [...document.querySelectorAll('.panel[aria-label="Build agent console"] button')]
    .find((candidate) => candidate.textContent.trim() === 'Close')
  if (!button) throw new Error('the console Close button is missing')
  button.click()
})()`
const consoleButton = `(() => {
  const button = [...document.querySelectorAll('.panel-head button')]
    .find((candidate) => candidate.textContent.trim() === 'Console')
  if (!button) throw new Error('the Console button is missing')
  button.click()
})()`

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=decisions`,
})
await sleep(2500)

// Sign the existing build decision so it joins the Execute queue.
await evaluate(`(() => {
  const row = [...document.querySelectorAll('tr')]
    .find((candidate) => candidate.innerText.includes('e5c82b5e'))
  if (!row) throw new Error('the build decision row is missing')
  const button = [...row.querySelectorAll('button')]
    .find((candidate) => candidate.textContent.trim() === 'Sign')
  if (!button) throw new Error('the Sign button is missing')
  button.click()
})()`)
await waitFor(
  `${execute}?.textContent.trim() === 'EXECUTE 1'`,
  5_000,
  'the signed decision to join the queue',
)
await evaluate(`${execute}.click()`)
await waitFor(`Boolean(${panel})`, 3_000, 'the Execute console')
await waitFor(`(${status}) === 'running'`, 3_000, 'the run to start')

// Close the console: the run continues in the background. The proposal
// composer must be usable while it does.
await evaluate(closeConsole)
await waitFor(`(${execute})?.textContent.includes('EXECUTING')`, 2_000, 'the background run')
assert.equal(
  await evaluate(
    `[...document.querySelectorAll('button')].find((b) => b.innerText.trim() === 'New decision')?.disabled ?? true`,
  ),
  false,
  'the proposal composer is disabled while Execute runs',
)

const text = 'Proposal added while Execute is running'
// New decision now drafts in the ScratchPad, even while Execute runs.
await evaluate(`[...document.querySelectorAll('button')].find((b) => b.innerText.trim() === 'New decision')?.click()`)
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
await send('Input.insertText', { text })
await sleep(250)
await evaluate(
  `[...document.querySelectorAll('button')].find((b) => b.innerText.includes('Push as proposal'))?.click()`,
)
await waitFor(
  `document.querySelector('[data-stage][aria-selected="true"]')?.dataset.stage === 'decisions'`,
  5_000,
  'the Decisions panel',
)

const row = `[...document.querySelectorAll('tbody tr')].find((tr) => tr.innerText.includes(${JSON.stringify(text)}))`
await waitFor(`Boolean(${row})`, 5_000, 'the proposal row')
await waitFor(
  `${row}.querySelector('.status')?.textContent.trim() === 'PROPOSED'`,
  3_000,
  'the unsigned proposal',
)
await evaluate(`(() => {
  const sign = [...${row}.querySelectorAll('button')]
    .find((candidate) => candidate.textContent.trim() === 'Sign')
  if (!sign) throw new Error('the Sign button is missing')
  sign.click()
})()`)
await waitFor(
  `${row}.querySelector('.status')?.textContent.trim() === 'SIGNED'`,
  5_000,
  'the signed proposal',
)
assert.equal(
  await evaluate(`document.querySelector('.banner.error') ? 'error' : 'ok'`),
  'ok',
  'signing during Execute showed an error',
)

// The console was not interrupted; reopening it shows the same run.
await evaluate(consoleButton)
await waitFor(`Boolean(${panel})`, 3_000, 'the console to reopen')
await waitFor(`(${status}) === 'done'`, 10_000, 'the run to finish')
assert.notEqual(await evaluate(status), 'failed', 'the run was interrupted')
await waitFor(
  `${row}.querySelector('td.exec')?.innerText.includes('queued')`,
  5_000,
  'the new decision to be queued for the next Execute',
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))

console.log('append: a proposal can be added while Execute runs')
console.log('sign: the proposal can be signed while Execute runs')
console.log('run: the console keeps the run and finishes it')
console.log(`screenshot: ${out}`)
socket.close()
