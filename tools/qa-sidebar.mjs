// QA helper: checks the collapsible chapter list in the demo harness.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=present" &
//   node tools/qa-sidebar.mjs /tmp/sidebar.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-sidebar.png'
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
const state = () =>
  evaluate(`document.querySelector('.rail') ? 'rail' : document.querySelector('.chapters') ? 'open' : 'missing'`)

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=present`,
})
await sleep(2200)

if ((await state()) === 'rail') {
  await evaluate(`document.querySelector('.rail-toggle').click()`)
  await sleep(300)
}
assert.equal(await state(), 'open', 'the chapter list did not start open')
assert.equal(
  await evaluate(`document.querySelector('.pane-head .collapse')?.textContent.trim()`),
  '«',
  'the collapse button is missing',
)

await evaluate(`document.querySelector('.pane-head .collapse').click()`)
await sleep(350)
assert.equal(await state(), 'rail', 'the collapse button did not hide the list')
assert.ok(
  (await evaluate(`document.querySelector('.rail-label')?.textContent.trim() ?? ''`)).includes(
    'Chapters',
  ),
  'the collapsed rail label is missing',
)
assert.equal(
  await evaluate(`document.querySelector('.rail-count')?.textContent.trim()`),
  '3',
  'the collapsed rail count is wrong',
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))

await evaluate(`document.querySelector('.rail-toggle').click()`)
await sleep(350)
assert.equal(await state(), 'open', 'the rail button did not restore the list')

await evaluate(
  `window.dispatchEvent(new KeyboardEvent('keydown', { key: '\\\\', metaKey: true, bubbles: true }))`,
)
await sleep(300)
assert.equal(await state(), 'rail', '⌘\\ did not collapse the chapter list')
await evaluate(
  `window.dispatchEvent(new KeyboardEvent('keydown', { key: '\\\\', metaKey: true, bubbles: true }))`,
)
await sleep(300)
assert.equal(await state(), 'open', '⌘\\ did not restore the chapter list')

// The collapsed state is persisted, like the pane width.
await evaluate(`document.querySelector('.pane-head .collapse').click()`)
await sleep(300)
await send('Page.reload')
await sleep(2200)
assert.equal(await state(), 'rail', 'the collapsed state did not persist across a reload')
await evaluate(`document.querySelector('.rail-toggle').click()`)
await sleep(300)
assert.equal(await state(), 'open', 'the restored state did not persist')

console.log('chapter list: collapse / expand / ⌘\\ / persistence all ok')
console.log(`screenshot: ${out}`)
socket.close()
