// QA helper: the ScratchPad follows the file on disk without any click — an
// agent write lands in the open buffer, and unsaved text is set aside, not lost.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=scratchpad" &
//   node tools/qa-live-scratchpad.mjs /tmp/live-scratchpad.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'live-scratchpad.png'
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

const buffer = (stage = 'scratchpad') =>
  `window.__NUMTAC_DEMO__.buffer('chapter-01', '${stage}')`
const externalEdit = (text) =>
  `window.__NUMTAC_DEMO__.externalEdit('chapter-01', 'scratchpad', ${JSON.stringify(text)})`
const clickBanner = (label) =>
  `[...document.querySelectorAll('.banner.warn button')].find((b) => b.innerText.trim() === ${JSON.stringify(label)})?.click()`

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=scratchpad`,
})
await sleep(3000)
await waitFor(`Boolean(document.querySelector('.cm-content'))`, 5_000, 'the editor')

// 1. A clean buffer follows the file within a tick or two, with no click.
const first = '# ScratchPad\n\nThe agent wrote this line while you were reading.\n'
await evaluate(externalEdit(first))
await waitFor(
  `${buffer()} === ${JSON.stringify(first)}`,
  4_000,
  'the clean buffer to follow the disk',
)
assert.equal(
  await evaluate(`document.querySelector('.dirty')?.innerText ?? ''`),
  '',
  'the reloaded buffer is shown as unsaved',
)
assert.equal(
  await evaluate(`document.querySelector('.banner.warn')`),
  null,
  'a clean buffer produced a conflict banner',
)
console.log('live: a clean ScratchPad follows an external write by itself')

// 2. A dirty buffer still follows the agent: the write lands, the unsaved text
//    is set aside and offered back.
await evaluate(`document.querySelector('.cm-content')?.focus()`)
await send('Input.insertText', { text: 'MY UNSAVED LINE\n' })
await waitFor(`document.querySelector('.dirty') !== null`, 3_000, 'the unsaved mark')

const second = '# ScratchPad\n\nThe agent wrote a newer version.\n'
await evaluate(externalEdit(second))
await waitFor(
  `${buffer()} === ${JSON.stringify(second)}`,
  4_000,
  'the dirty buffer to follow the agent anyway',
)
await waitFor(
  `Boolean(document.querySelector('.banner.warn'))`,
  4_000,
  'the set-aside banner',
)
assert.match(
  await evaluate(`document.querySelector('.banner.warn')?.innerText ?? ''`),
  /set aside/,
  'the set-aside banner does not say what happened',
)
console.log('live: the agent writes into a dirty buffer, the unsaved text is set aside')

// 3. Restore my text puts the unsaved text back, dirty again.
await evaluate(clickBanner('Restore my text'))
await waitFor(`${buffer()}.includes('MY UNSAVED LINE')`, 3_000, 'the restored text')
assert.equal(
  await evaluate(`document.querySelector('.banner.warn')`),
  null,
  'the banner outlived the restore',
)
assert.ok(
  await evaluate(`document.querySelector('.dirty') !== null`),
  'the restored text is not marked unsaved',
)
console.log('live: Restore my text brings the unsaved text back')

// 4. Dismiss drops the set-aside text and keeps the file version.
const third = '# ScratchPad\n\nThird version from the agent.\n'
await evaluate(externalEdit(third))
await waitFor(`${buffer()} === ${JSON.stringify(third)}`, 4_000, 'the third version')
await waitFor(`Boolean(document.querySelector('.banner.warn'))`, 4_000, 'the banner again')
await evaluate(clickBanner('Dismiss'))
await waitFor(`${buffer()} === ${JSON.stringify(third)}`, 3_000, 'the file version')
assert.equal(
  await evaluate(`document.querySelector('.banner.warn')`),
  null,
  'the banner outlived the dismiss',
)
await sleep(1_800)
assert.equal(
  await evaluate(`document.querySelector('.banner.warn')`),
  null,
  'the banner came back after being dismissed',
)
console.log('live: Dismiss keeps the agent version and does not ask again')

const { data } = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(data, 'base64'))
console.log(`screenshot: ${out}`)
socket.close()
