// QA helper: checks the ScratchPad split and the two chat promotion actions
// against the demo harness.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=scratchpad" &
//   node tools/qa-scratchpad.mjs /tmp/scratchpad.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-scratchpad.png'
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
  return result.result?.value
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=scratchpad`,
})
await sleep(3000)

const iframe = await evaluate(
  `document.querySelector('.opencode iframe')?.src ?? null`,
)
assert.ok(iframe, 'the OpenCode iframe is missing')
assert.ok(iframe.includes('demo-chat.html'), 'the iframe did not load the demo chat')

const session = await evaluate(
  `document.querySelector('.opencode .session')?.innerText ?? null`,
)
assert.ok(session, 'the chat session badge is missing')

const before = await evaluate(
  `window.__NUMTAC_DEMO__.buffer('chapter-01', 'scratchpad')`,
)
assert.ok(before, 'the ScratchPad buffer is missing')

await evaluate(`(() => {
  const button = [...document.querySelectorAll('.opencode .head-actions button')]
    .find((candidate) => candidate.innerText === 'Add to ScratchPad')
  if (!button) throw new Error('Add to ScratchPad is missing')
  button.click()
})()`)
await sleep(1200)

const after = await evaluate(
  `window.__NUMTAC_DEMO__.buffer('chapter-01', 'scratchpad')`,
)
assert.ok(after.length > before.length, 'the reply was not inserted')
assert.ok(
  after.includes('The chapter brief describes eight stage files'),
  'the inserted reply does not match the chat',
)
assert.equal(
  await evaluate(`document.querySelector('.docbar .dirty')?.innerText ?? null`),
  '● unsaved',
  'the insertion should leave the buffer unsaved',
)

await evaluate(`(() => {
  const button = [...document.querySelectorAll('.opencode .head-actions button')]
    .find((candidate) => candidate.innerText === 'Make decision')
  if (!button) throw new Error('Make decision is missing')
  button.click()
})()`)
await sleep(1500)

assert.equal(
  await evaluate(`document.querySelector('.tabs button.active')?.innerText ?? null`),
  'Decisions',
  'Make decision should switch to the Decisions panel',
)
const composer = await evaluate(`(() => {
  const dialog = document.querySelector('[aria-label="New decision"]')
  const input = dialog?.querySelector('.fields label input')
  return input ? input.value : null
})()`)
assert.ok(composer, 'the Decisions composer is empty')
assert.ok(
  composer.includes('The chapter brief describes eight stage files'),
  'the composer was not prefilled from the chat',
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log(`iframe: ${iframe}`)
console.log(`session: ${session}`)
console.log(`inserted: ${after.length - before.length} chars (unsaved)`)
console.log(`composer: ${composer.slice(0, 80)}…`)
console.log(`screenshot: ${out}`)
socket.close()
