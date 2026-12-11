// QA helper: checks the live Execute console in the demo harness.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=decisions" &
//   node tools/qa-execute.mjs /tmp/execute-console.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-execute.png'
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
    await sleep(150)
  }
  throw new Error(`timed out waiting for ${label}`)
}

const panel = `document.querySelector('.panel[aria-label="Build agent console"]')`
const status = `document.querySelector('.panel[aria-label="Build agent console"] .status')?.textContent.trim()`
const click = (label) => `(() => {
  const button = [...document.querySelectorAll('button')]
    .find((candidate) => candidate.textContent.trim() === ${JSON.stringify(label)})
  if (!button) throw new Error('button not found: ' + ${JSON.stringify(label)})
  button.click()
})()`

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=decisions`,
})
await sleep(2500)

assert.equal(
  await evaluate(`document.querySelector('.decisions-stage') ? 'decisions' : 'missing'`),
  'decisions',
  'the Decisions panel did not mount',
)

// Sign the existing build decision so it joins the Execute queue.
await evaluate(`(() => {
  const row = document.querySelector('tr[data-decision="e5c82b5e-43fc-463e-9e48-882cf8a6f69f"]')
  if (!row) throw new Error('the build decision row is missing')
  const button = [...row.querySelectorAll('button')]
    .find((candidate) => candidate.textContent.trim() === 'Sign')
  if (!button) throw new Error('the Sign button is missing')
  button.click()
})()`)
await waitFor(
  `document.querySelector('button.execute')?.textContent.trim() === 'EXECUTE 1'`,
  5_000,
  'the signed decision to join the queue',
)

// Execute: the console opens and streams reasoning and tool calls.
await evaluate(`document.querySelector('button.execute').click()`)
await waitFor(`${panel} ? true : false`, 3_000, 'the Execute console to open')
await waitFor(`(${status}) === 'running'`, 3_000, 'the execute run to start')
const decisionsTabSpinner = `document.querySelector('.tabs button[aria-label^="Decisions"] .spinner')`
await waitFor(
  `${decisionsTabSpinner} ? true : false`,
  2_000,
  'the Decisions tab spinner',
)
await waitFor(
  `(document.querySelector('.reasoning')?.textContent ?? '').includes('read the chapter documents')`,
  5_000,
  'the reasoning to stream',
)
await waitFor(
  `[...document.querySelectorAll('.tool .tool-name')].some((node) => node.textContent.trim() === 'shell')`,
  6_000,
  'the shell tool call',
)
await waitFor(`(${status}) === 'done'`, 6_000, 'the execute run to finish')
await waitFor(
  `!(${decisionsTabSpinner} ? true : false)`,
  3_000,
  'the Decisions tab spinner to clear',
)

const labels = await evaluate(
  `[...document.querySelectorAll('.event .event-label')].map((node) => node.textContent.trim())`,
)
assert.ok(labels.some((label) => label.includes('Decision 1 of 1')), 'the queue phase is missing')
const toolNames = await evaluate(
  `[...document.querySelectorAll('.tool .tool-name')].map((node) => node.textContent.trim())`,
)
assert.ok(toolNames.includes('read'), 'the read tool call is missing')
assert.ok(toolNames.includes('shell'), 'the shell tool call is missing')

const written = await evaluate(
  `[...document.querySelectorAll('.stream-text')].map((node) => node.innerText.replace(/\\s+/g, ' ').trim())`,
)
assert.ok(
  written.some((text) => text.includes('updated code/run.py')),
  'the agent output is missing from the stream',
)
const queue = await evaluate(
  `[...document.querySelectorAll('.queue li')].map((node) => node.innerText.replace(/\\s+/g, ' ').trim())`,
)
assert.ok(queue.some((row) => row.includes('test')), 'the queued decision is missing')
assert.ok(
  queue.some((row) => /^\d{2}:\d{2}/.test(row)),
  'the queue row has no human-readable decision time',
)
assert.ok(
  queue.every((row) => !/[0-9a-f]{8}-[0-9a-f]{4}/.test(row)),
  'the queue still shows a decision id',
)

const brief = await evaluate(
  `[...document.querySelectorAll('.brief-list code')].map((node) => node.textContent.trim())`,
)
assert.ok(brief.includes('instruct.qmd'), 'instruct.qmd is missing from the brief list')
assert.ok(brief.includes('results.qmd'), 'results.qmd is missing from the brief list')
assert.ok(
  !brief.includes('dashboard.html'),
  'dashboard.html should not be in the prose brief',
)
assert.ok(
  (await evaluate(`${panel}?.innerText ?? ''`)).includes('No default time limit'),
  'the no-default-timeout hint is missing',
)

// Chat: the same session answers and the reply appears in the conversation.
await evaluate(`(() => {
  const textarea = document.querySelector('#agent-message')
  if (!textarea) throw new Error('the console composer is missing')
  const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
  setter.call(textarea, 'Use the correct column and rerun the plot.')
  textarea.dispatchEvent(new Event('input', { bubbles: true }))
})()`)
await sleep(200)
await evaluate(click('Send'))
await waitFor(`(${status}) === 'running'`, 3_000, 'the chat to start')
await waitFor(`(${status}) === 'done'`, 6_000, 'the chat to finish')

const chatTurns = await evaluate(
  `[...document.querySelectorAll('.turn')].map((node) => node.innerText.replace(/\\s+/g, ' ').trim())`,
)
assert.ok(
  chatTurns.some((turn) => turn.startsWith('YOU Use the correct column')),
  'the user chat turn is missing',
)
assert.ok(
  (await evaluate(
    `[...document.querySelectorAll('.stream-text')].map((node) => node.innerText).join(' ')`,
  )).includes('I changed the column'),
  'the assistant chat reply is missing',
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))

await evaluate(click('Close'))
await sleep(300)
assert.equal(await evaluate(`${panel} ? 'open' : 'closed'`), 'closed', 'the console did not close')

// Failure path: the model's own error reaches the banner and the log.
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=decisions&fail=1`,
})
await sleep(2500)
await evaluate(`(() => {
  const row = document.querySelector('tr[data-decision="e5c82b5e-43fc-463e-9e48-882cf8a6f69f"]')
  if (!row) throw new Error('the build decision row is missing')
  const button = [...row.querySelectorAll('button')]
    .find((candidate) => candidate.textContent.trim() === 'Sign')
  if (!button) throw new Error('the Sign button is missing')
  button.click()
})()`)
await waitFor(
  `document.querySelector('button.execute')?.textContent.trim() === 'EXECUTE 1'`,
  5_000,
  'the signed decision to rejoin the queue',
)
await evaluate(`document.querySelector('button.execute').click()`)
await waitFor(`${panel} ? true : false`, 3_000, 'the failing console to open')
await waitFor(`(${status}) === 'failed'`, 5_000, 'the failing run to finish')

const banner = await evaluate(
  `document.querySelector('.panel[aria-label="Build agent console"] .banner.error')?.textContent.trim() ?? ''`,
)
assert.ok(
  banner.includes('Model unavailable'),
  `the model error is missing from the banner: ${banner}`,
)
const errorEvents = await evaluate(
  `[...document.querySelectorAll('.event.kind-error .event-label')].map((node) => node.textContent.trim())`,
)
assert.ok(
  errorEvents.some((label) => label.includes('Execution failed')),
  'the execution error event is missing',
)

console.log('execute: opens the console, streams reasoning and tool calls')
console.log('queue: shows the signed decision and marks it done')
console.log('chat: continues the same session and shows the reply')
console.log('failure: the model error reaches the banner and the activity log')
console.log(`screenshot: ${out}`)
socket.close()
