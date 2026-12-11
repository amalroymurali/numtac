// QA helper: the paste repair in front of the embedded OpenCode composer.
//
// It loads the real src-tauri/assets/opencode-paste.js into a page with a contenteditable
// and fires pastes at it, checking what OpenCode's own handler would receive.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1200,800 about:blank &
//   node tools/qa-paste-image.mjs
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

const port = process.env.QA_PORT ?? '9222'
const script = readFileSync(new URL('../src-tauri/assets/opencode-paste.js', import.meta.url), 'utf8')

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
    await sleep(50)
  }
  throw new Error(`timed out waiting for ${label}`)
}

await send('Page.enable')
await send('Runtime.enable')
await send('Page.addScriptToEvaluateOnNewDocument', { source: script })
await send('Page.navigate', {
  url:
    'data:text/html,' +
    encodeURIComponent(
      '<!doctype html><meta charset="utf-8"><div id="box" contenteditable="true" ' +
        'style="width:300px;height:100px;border:1px solid #000">composer</div>',
    ),
})
await sleep(500)

// Record what reaches OpenCode's handler (the document-level listener).
await evaluate(`(() => {
  window.__pastes = []
  document.addEventListener('paste', (event) => {
    const files = []
    const data = event.clipboardData
    for (const item of data ? data.items : []) {
      if (item.kind !== 'file') continue
      const file = item.getAsFile()
      if (file) files.push({ name: file.name, type: file.type, size: file.size })
    }
    window.__pastes.push({ synthetic: Boolean(event.__numtacPaste), files })
  })
  window.__make = async (kind, type) => {
    const canvas = document.createElement('canvas')
    canvas.width = 8
    canvas.height = 8
    const context = canvas.getContext('2d')
    context.fillStyle = '#00f'
    context.fillRect(0, 0, 8, 8)
    const blob = await new Promise((resolve) => canvas.toBlob(resolve, kind))
    return new File([blob], 'image.png', { type })
  }
  window.__paste = async (kind, type) => {
    window.__pastes = []
    const file = await window.__make(kind, type)
    const data = new DataTransfer()
    data.items.add(file)
    document.getElementById('box').focus()
    document.getElementById('box').dispatchEvent(
      new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }),
    )
  }
})()`)

// 1. A correctly typed PNG is left exactly as it is.
await evaluate(`window.__paste('image/png', 'image/png')`)
await waitFor(`window.__pastes.length > 0`, 3_000, 'the untouched paste')
assert.equal(await evaluate(`window.__pastes.length`), 1, 'the paste was duplicated')
assert.equal(
  await evaluate(`window.__pastes[0].synthetic`),
  false,
  'a correct image was rewritten',
)
assert.equal(await evaluate(`window.__pastes[0].files[0].type`), 'image/png')
console.log('paste: a correctly typed image is untouched')

// 2. A PNG with no type is relabelled from its magic bytes, not re-encoded.
await evaluate(`window.__paste('image/png', '')`)
await waitFor(`window.__pastes.length > 0`, 3_000, 'the relabelled paste')
assert.equal(await evaluate(`window.__pastes.length`), 1, 'the paste was duplicated')
assert.equal(await evaluate(`window.__pastes[0].synthetic`), true, 'no repaired event')
assert.equal(await evaluate(`window.__pastes[0].files[0].type`), 'image/png')
assert.equal(
  await evaluate(`window.__pastes[0].files[0].size`),
  await evaluate(`(async () => (await window.__make('image/png','')).size)()`),
  'a PNG was needlessly re-encoded',
)
console.log('paste: a PNG with no type is relabelled, not re-encoded')

// 3. A JPEG with no type is relabelled too.
await evaluate(`window.__paste('image/jpeg', '')`)
await waitFor(`window.__pastes.length > 0`, 3_000, 'the jpeg paste')
assert.equal(await evaluate(`window.__pastes[0].files[0].type`), 'image/jpeg')
console.log('paste: a JPEG with no type is relabelled')

// 4. An image labelled as a generic blob is relabelled from its magic bytes.
await evaluate(`window.__paste('image/jpeg', 'application/octet-stream')`)
await waitFor(`window.__pastes.length > 0`, 3_000, 'the blob-typed paste')
assert.equal(await evaluate(`window.__pastes[0].files[0].type`), 'image/jpeg')
console.log('paste: a blob-typed image is relabelled from its bytes')

// 5. A format OpenCode does not accept and this script cannot name (BMP, and
//    the same branch a macOS TIFF takes) is redrawn as PNG.
await evaluate(`(() => {
  window.__pastes = []
  const w = 8
  const h = 8
  const row = w * 3
  const size = 54 + row * h
  const buffer = new ArrayBuffer(size)
  const view = new DataView(buffer)
  view.setUint8(0, 0x42)
  view.setUint8(1, 0x4d)
  view.setUint32(2, size, true)
  view.setUint32(10, 54, true)
  view.setUint32(14, 40, true)
  view.setInt32(18, w, true)
  view.setInt32(22, h, true)
  view.setUint16(26, 1, true)
  view.setUint16(28, 24, true)
  view.setUint32(34, row * h, true)
  for (let y = 0; y < h; y += 1) {
    for (let x = 0; x < w; x += 1) {
      const at = 54 + y * row + x * 3
      view.setUint8(at, 255)
      view.setUint8(at + 1, 0)
      view.setUint8(at + 2, 0)
    }
  }
  const data = new DataTransfer()
  data.items.add(new File([buffer], 'image.bmp', { type: '' }))
  const box = document.getElementById('box')
  box.focus()
  box.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }))
})()`)
await waitFor(`window.__pastes.length > 0`, 3_000, 'the converted paste')
assert.equal(await evaluate(`window.__pastes[0].files[0].type`), 'image/png')
assert.ok(
  await evaluate(`window.__pastes[0].files[0].size > 0`),
  'the converted PNG is empty',
)
console.log('paste: an unnamed image format is redrawn as PNG')

// 6. A file nothing can decode is delivered unchanged, never swallowed.
await evaluate(`(() => {
  window.__pastes = []
  const data = new DataTransfer()
  data.items.add(new File([new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8])], 'broken.png', { type: '' }))
  const box = document.getElementById('box')
  box.focus()
  box.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }))
})()`)
await waitFor(`window.__pastes.length > 0`, 3_000, 'the fallback paste')
assert.equal(await evaluate(`window.__pastes[0].files[0].name`), 'broken.png')
assert.equal(await evaluate(`window.__pastes[0].files[0].size`), 8)
console.log('paste: an undecodable file still reaches OpenCode unchanged')

socket.close()
