// QA helper: checks File > New Chapter… in the demo harness.
//
//   npm run dev
//   Chrome --headless=new --remote-debugging-port=9222 http://localhost:1420/
//   node tools/qa-new-chapter.mjs
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'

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
async function waitFor(expression, timeout = 8000, label = expression) {
  const started = Date.now()
  while (Date.now() - started < timeout) {
    if (await evaluate(expression)) return
    await sleep(150)
  }
  throw new Error(`timed out waiting for ${label}`)
}

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', { url: `${base}/demo.html?chapter=chapter-01&stage=instruct` })
await sleep(2500)

const before = await evaluate(`document.querySelectorAll('#chapter-list .row').length`)
assert.ok(before >= 2, 'expected existing chapters in the demo')

// The File menu event opens the dialog (⌘N).
await evaluate(`window.dispatchEvent(new KeyboardEvent('keydown', { key: 'n', metaKey: true, bubbles: true }))`)
await waitFor(`document.querySelector('[aria-label="New chapter"]') ? true : false`, 4000, 'the New chapter dialog')

const suggested = await evaluate(
  `document.querySelectorAll('[aria-label="New chapter"] input')[1]?.value ?? ''`,
)
assert.ok(/^chapter-\d+$/.test(suggested), `unexpected suggested folder: ${suggested}`)

await evaluate(`(() => {
  const inputs = document.querySelectorAll('[aria-label="New chapter"] input')
  const setValue = (input, value) => {
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
    setter.call(input, value)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  }
  setValue(inputs[0], 'New Chapter Test')
  setValue(inputs[1], 'chapter-09')
})()`)
await sleep(150)
await evaluate(`document.querySelector('[aria-label="New chapter"] button[type="submit"]').click()`)
await waitFor(`!document.querySelector('[aria-label="New chapter"]')`, 5000, 'the dialog to close')
await waitFor(
  `[...document.querySelectorAll('#chapter-list .row')].some((row) => row.innerText.includes('New Chapter Test'))`,
  5000,
  'the new chapter in the chapter list',
)
const active = await evaluate(
  `document.querySelector('#chapter-list .row.active .label')?.innerText ?? ''`,
)
assert.equal(active, 'New Chapter Test', 'the new chapter was not selected')
console.log('new chapter: dialog opens from the File menu shortcut, creates and selects the chapter')
socket.close()
