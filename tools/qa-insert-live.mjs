// QA helper: the Agent-at-cursor popover streams thinking and writing, commits
// the text only when the run finishes, and Stop leaves the buffer untouched.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=instruct" &
//   node tools/qa-insert-live.mjs /tmp/insert-live.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'insert-live.png'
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

const pop = `document.querySelector('.agent-pop')`
const textarea = `document.querySelector('.agent-pop textarea')`
const type = async (text) => {
  await evaluate(`(() => {
    const el = ${textarea}
    const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
    setter.call(el, ${JSON.stringify(text)})
    el.dispatchEvent(new Event('input', { bubbles: true }))
  })()`)
  await sleep(200)
}

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', { url: `${base}/demo.html?chapter=chapter-01&stage=instruct` })
await sleep(2500)

const before = await evaluate(`document.querySelector('.cm-content')?.innerText ?? ''`)

// A full run: panes stream, then the text lands once.
await evaluate(`document.querySelector('.agent-trigger')?.click()`)
await waitFor(`Boolean(${pop})`, 3_000, 'the agent popover')
await type('Add a paragraph on the friction Reynolds number.')
await evaluate(`document.querySelector('.agent-pop .primary')?.click()`)

await waitFor(`Boolean(document.querySelector('.agent-pop .live'))`, 3_000, 'the live panes')
const thinking = await evaluate(
  `document.querySelector('.agent-pop .thinking')?.innerText ?? ''`,
)
assert.ok(thinking.length > 0, 'the thinking pane is empty')
await waitFor(
  `(document.querySelector('.agent-pop .writing')?.innerText ?? '').length > 20`,
  3_000,
  'the writing pane to fill',
)
const midBuffer = await evaluate(`document.querySelector('.cm-content')?.innerText ?? ''`)
assert.equal(midBuffer, before, 'the buffer changed before the run finished')

await waitFor(`!${pop}`, 8_000, 'the popover to close')
const after = await evaluate(`document.querySelector('.cm-content')?.innerText ?? ''`)
assert.notEqual(after, before, 'the finished insertion did not reach the buffer')
assert.match(
  await evaluate(`document.querySelector('.banner, .notice, .toast')?.innerText ?? ''`),
  /Inserted \d+ characters/,
  'no insertion notice',
)

// Stop: the buffer must be untouched.
await evaluate(`document.querySelector('.agent-trigger')?.click()`)
await waitFor(`Boolean(${pop})`, 3_000, 'the agent popover again')
await type('This one will be stopped.')
await evaluate(`document.querySelector('.agent-pop .primary')?.click()`)
await sleep(250)
await evaluate(`document.querySelector('.agent-pop .stop')?.click()`)
await waitFor(
  `(${pop}?.innerText ?? '').includes('Stopped')`,
  5_000,
  'the stopped message',
)
assert.equal(
  await evaluate(`document.querySelector('.cm-content')?.innerText ?? ''`),
  after,
  'Stop changed the buffer',
)

const { data } = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(data, 'base64'))
console.log('insert: the panes stream and the buffer changes only at the end')
console.log('insert: Stop leaves the buffer exactly as it was')
console.log(`screenshot: ${out}`)
socket.close()
