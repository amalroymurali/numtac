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

const aligned = (lines) => {
  const positions = lines.map((line) =>
    Array.from(line).flatMap((char, index) => (char === '|' ? [index] : [])).join(','),
  )
  return new Set(positions).size === 1
}

const readTableLines = async () => {
  const all = JSON.parse(
    await evaluate(
      `JSON.stringify([...document.querySelectorAll('.cm-line')].map((line) => line.textContent))`,
    ),
  )
  return all.filter((text) =>
    ['| Name', '| ---', '| alpha', '| b ', '| X', '| 1', '| Y', '| 2'].some((prefix) =>
      text.startsWith(prefix),
    ),
  )
}

const insertTableText = async (text) => {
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
  await send('Input.insertText', { text })
  await sleep(300)
}

// Clicking inside a raw table in edit mode aligns it automatically.
const tablePoint = await evaluate(`(() => {
  const line = [...document.querySelectorAll('.cm-line')]
    .find((candidate) => candidate.textContent.startsWith('| alpha'))
  if (!line) return null
  const rect = line.getBoundingClientRect()
  return { x: rect.left + 40, y: rect.top + rect.height / 2 }
})()`)
assert.ok(tablePoint, 'the inserted table line is missing')
await send('Input.dispatchMouseEvent', {
  type: 'mousePressed',
  x: tablePoint.x,
  y: tablePoint.y,
  button: 'left',
  clickCount: 1,
})
await send('Input.dispatchMouseEvent', {
  type: 'mouseReleased',
  x: tablePoint.x,
  y: tablePoint.y,
  button: 'left',
  clickCount: 1,
})
await sleep(400)
await waitFor(
  `document.querySelector('.docbar .dirty') !== null`,
  3_000,
  'the auto-aligned table to become unsaved',
)
const autoLines = await readTableLines()
assert.equal(autoLines.length, 4, `auto table lines: ${JSON.stringify(autoLines)}`)
assert.equal(aligned(autoLines), true, `click did not align: ${JSON.stringify(autoLines)}`)

// Now put the raw table back and test the button.
await insertTableText(raw)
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

const tableLines = await readTableLines()
assert.equal(tableLines.length, 4, `expected four raw table lines, got ${JSON.stringify(tableLines)}`)
assert.equal(aligned(tableLines), true, `button did not align: ${JSON.stringify(tableLines)}`)

const secondTable = [
  '| X | Y |',
  '| --- | --- |',
  '| 1 | 2 |',
].join('\n')
await insertTableText(secondTable)
await send('Input.dispatchKeyEvent', {
  type: 'keyDown',
  key: 'Ï',
  code: 'KeyF',
  modifiers: 9,
  windowsVirtualKeyCode: 70,
  nativeVirtualKeyCode: 70,
})
await send('Input.dispatchKeyEvent', {
  type: 'keyUp',
  key: 'Ï',
  code: 'KeyF',
  modifiers: 9,
  windowsVirtualKeyCode: 70,
  nativeVirtualKeyCode: 70,
})
await sleep(300)
assert.equal(await evaluate(`document.querySelector('.docbar .dirty') !== null`), true)
const shortcutLines = await readTableLines()
assert.equal(shortcutLines.length, 3, `shortcut table lines: ${JSON.stringify(shortcutLines)}`)
assert.equal(aligned(shortcutLines), true, `shortcut did not align: ${JSON.stringify(shortcutLines)}`)

const thirdTable = [
  '| Name | Value |',
  '| --- | --- |',
  '| alpha | 1 |',
  '| b | 22 |',
].join('\n')
await insertTableText(thirdTable)
const saveClicked = await evaluate(`(() => {
  const button = document.querySelector('.docbar button.save')
  if (!button || button.disabled) return false
  button.click()
  return true
})()`)
assert.equal(saveClicked, true, 'the Save button was unavailable')
await waitFor(
  `document.querySelector('.docbar .dirty') === null`,
  4_000,
  'the table to be aligned and saved',
)
const savedLines = await readTableLines()
assert.equal(savedLines.length, 4, `saved table lines: ${JSON.stringify(savedLines)}`)
assert.equal(aligned(savedLines), true, `save did not align: ${JSON.stringify(savedLines)}`)

// Save must keep the editor history: undo restores the unaligned source.
await send('Input.dispatchKeyEvent', {
  type: 'keyDown',
  key: 'z',
  code: 'KeyZ',
  modifiers: 4,
})
await send('Input.dispatchKeyEvent', {
  type: 'keyUp',
  key: 'z',
  code: 'KeyZ',
  modifiers: 4,
})
await sleep(300)
const undoneLines = await readTableLines()
assert.equal(
  aligned(undoneLines),
  false,
  `undo after save did not restore the source: ${JSON.stringify(undoneLines)}`,
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log('table-align: button, ⌥⇧F and save align every pipe; save keeps undo')
console.log(`screenshot: ${out}`)
socket.close()
