// QA helper: the Format tables button aligns a raw Markdown pipe table.
//
//   npm run dev
//   Google Chrome --headless=new --remote-debugging-port=9222 ... &
//   node tools/qa-table-align.mjs [screenshot.png]
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-table-align.png'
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
const waitFor = async (expression, timeout = 8_000, label = expression) => {
  const started = Date.now()
  while (Date.now() - started < timeout) {
    if (await evaluate(expression)) return
    await sleep(100)
  }
  throw new Error(`timed out waiting for ${label}`)
}

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=draft`,
})
await sleep(2500)
await waitFor(`Boolean(document.querySelector('.cm-content'))`, 5_000, 'the editor')

await evaluate(`document.querySelector('.cm-content').focus()`)
await send('Input.dispatchKeyEvent', {
  type: 'keyDown',
  key: 'a',
  code: 'KeyA',
  modifiers: 4,
})
await send('Input.dispatchKeyEvent', {
  type: 'keyUp',
  key: 'a',
  code: 'KeyA',
  modifiers: 4,
})
const raw = [
  '| Name | Value |',
  '| --- | --- |',
  '| alpha | 1 |',
  '| b | 22 |',
].join('\n')
await send('Input.insertText', { text: raw })
await sleep(400)

const buttonFound = await evaluate(`(() => {
  const button = document.querySelector(
    'button[aria-label="Align Markdown tables"]',
  )
  if (!button) return false
  button.click()
  return true
})()`)
assert.equal(buttonFound, true, 'the Align Markdown tables button is missing')

await waitFor(
  `document.querySelector('.docbar .dirty') !== null`,
  3_000,
  'the buffer to become unsaved',
)

const allLines = JSON.parse(
  await evaluate(
    `JSON.stringify([...document.querySelectorAll('.cm-line')].map((line) => line.textContent))`,
  ),
)
const lines = allLines.filter(
  (text) => text.includes('|') && !text.includes('editor'),
)
const tableLines = lines.filter((line) =>
  ['| Name', '| ---', '| alpha', '| b '].some((prefix) => line.startsWith(prefix)),
)
assert.equal(tableLines.length, 4, `expected four raw table lines, got ${JSON.stringify(lines)}`)
const pipePositions = tableLines.map((line) =>
  Array.from(line).flatMap((char, index) => (char === '|' ? [index] : [])).join(','),
)
assert.equal(
  new Set(pipePositions).size,
  1,
  `pipes are not aligned: ${JSON.stringify(tableLines)}`,
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log('table-align: the Format tables button aligns every pipe')
console.log(`screenshot: ${out}`)
socket.close()
