// QA helper: the shared OpenCode pane keeps one session across prose stages,
// keeps Instructions read-only while still allowing Add to Instructions, is
// absent on Decisions, and collapses to a right rail.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=scratchpad" &
//   node tools/qa-opencode-shared.mjs /tmp/opencode-shared.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'opencode-shared.png'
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

const iframe = `document.querySelector('.opencode iframe')?.src ?? null`
const session = `document.querySelector('.opencode .session')?.innerText ?? null`
const stage = `document.querySelector('.opencode .stage')?.innerText ?? null`

async function openStage(label) {
  await evaluate(`(() => {
    const button = [...document.querySelectorAll('.tabs button')]
      .find((candidate) => candidate.innerText.trim() === ${JSON.stringify(label)})
    if (!button) throw new Error('the ${label} tab is missing')
    button.click()
  })()`)
  await sleep(350)
}

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=scratchpad`,
})
await sleep(2500)

await waitFor(iframe, 5_000, 'the shared OpenCode iframe')
const firstSrc = await evaluate(iframe)
const firstSession = await evaluate(session)
assert.ok(firstSession, 'the shared session badge is missing')
assert.equal(await evaluate(stage), 'ScratchPad', 'the pane does not name the active stage')
assert.equal(
  await evaluate(
    `window.__NUMTAC_DEMO__.chatProfile('Studio · demo-study · chapter-01')`,
  ),
  'stage-write',
  'the shared pane did not request the stage-write profile',
)

await openStage('Draft')
await waitFor(iframe, 5_000, 'the shared iframe on Draft')
assert.equal(await evaluate(iframe), firstSrc, 'Draft started a different OpenCode session')
assert.equal(await evaluate(stage), 'Draft', 'the pane did not follow the stage')

await openStage('Results')
assert.equal(await evaluate(iframe), firstSrc, 'Results started a different OpenCode session')
assert.equal(await evaluate(stage), 'Results', 'the pane did not follow Results')

// Instructions is read-only for the session, but Add to Instructions still
// applies the shared reply to the buffer.
await openStage('Instructions')
await waitFor(iframe, 5_000, 'the shared iframe on Instructions')
assert.equal(await evaluate(iframe), firstSrc, 'Instructions started a different session')
assert.ok(
  await evaluate(`Boolean(document.querySelector('.opencode .badge.readonly'))`),
  'the Instructions read-only badge is missing',
)
const instructBefore = await evaluate(
  `window.__NUMTAC_DEMO__.buffer('chapter-01', 'instruct')`,
)
await evaluate(`(() => {
  const button = [...document.querySelectorAll('.opencode .head-actions button')]
    .find((candidate) => candidate.innerText === 'Add to Instructions')
  if (!button) throw new Error('Add to Instructions is missing')
  button.click()
})()`)
await sleep(800)
const instructAfter = await evaluate(
  `window.__NUMTAC_DEMO__.buffer('chapter-01', 'instruct')`,
)
assert.ok(instructAfter.length > instructBefore.length, 'the reply was not added to Instructions')

// Add to Draft writes the shared reply into the active buffer.
await openStage('Draft')
const before = await evaluate(`window.__NUMTAC_DEMO__.buffer('chapter-01', 'draft')`)
await evaluate(`(() => {
  const button = [...document.querySelectorAll('.opencode .head-actions button')]
    .find((candidate) => candidate.innerText === 'Add to Draft')
  if (!button) throw new Error('Add to Draft is missing')
  button.click()
})()`)
await sleep(800)
const after = await evaluate(`window.__NUMTAC_DEMO__.buffer('chapter-01', 'draft')`)
assert.ok(after.length > before.length, 'the reply was not added to Draft')
assert.ok(
  after.includes('The chapter brief describes eight stage files'),
  'the inserted reply does not match the shared chat',
)

// Decisions has no shared pane.
await openStage('Decisions')
await sleep(300)
assert.equal(
  await evaluate(`document.querySelector('.opencode') ? 'pane' : 'none'`),
  'none',
  'the shared pane must not appear on Decisions',
)

// Back on Draft the same session returns.
await openStage('Draft')
await waitFor(iframe, 5_000, 'the shared iframe after Decisions')
assert.equal(await evaluate(iframe), firstSrc, 'returning from Decisions changed the session')
assert.equal(await evaluate(session), firstSession, 'the session badge changed')

// Collapse to the right rail and reopen.
await evaluate(`document.querySelector('.opencode button.collapse').click()`)
await sleep(250)
assert.ok(
  await evaluate(`Boolean(document.querySelector('.chat-rail'))`),
  'the collapsed OpenCode rail is missing',
)
assert.equal(
  await evaluate(`getComputedStyle(document.querySelector('.chat-pane')).display`),
  'none',
  'the pane is still visible after collapse',
)
await evaluate(`document.querySelector('.chat-rail .rail-toggle').click()`)
await waitFor(iframe, 5_000, 'the reopened shared iframe')
assert.equal(await evaluate(iframe), firstSrc, 'reopening changed the session')

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))

console.log('shared: one iframe and session across ScratchPad, Draft and Results')
console.log('instructions: read-only badge, but the reply still lands in the buffer')
console.log('add: the reply lands in the active Draft buffer')
console.log('decisions: the shared pane is absent')
console.log('collapse: the right rail hides and restores the same session')
console.log(`screenshot: ${out}`)
socket.close()
