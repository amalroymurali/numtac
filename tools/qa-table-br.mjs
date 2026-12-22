// QA helper: a pipe-table cell with <br> (and inline code) renders as real
// line breaks in the live Markdown editor instead of showing literal tags.
//
//   npm run dev
//   Google Chrome --headless=new --remote-debugging-port=9222 ...
//   node tools/qa-table-br.mjs [screenshot.png]
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-table-br.png'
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

const doc = [
  '# ScratchPad',
  '',
  '| Flow set | Variables |',
  '| --- | --- |',
  '| SA | • `Density`<br>• `Temperature` |',
  '',
].join('\n')

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=scratchpad`,
})
await sleep(2400)
await evaluate(`window.__NUMTAC_DEMO__.appSave('chapter-01', 'scratchpad', ${JSON.stringify(doc)})`)
await sleep(900)

const cell = await evaluate(`(() => {
  const td = [...document.querySelectorAll('.cm-lp-table-grid td')]
    .find((node) => node.textContent.includes('Density'))
  if (!td) return null
  const rect = td.getBoundingClientRect()
  const lines = [...td.querySelectorAll('code')].map((node) => node.textContent)
  return {
    text: td.textContent,
    html: td.innerHTML,
    hasBr: Boolean(td.querySelector('br')),
    lines,
    height: rect.height,
    codes: td.querySelectorAll('code').length,
  }
})()`)
assert.ok(cell, 'the rendered table cell is missing')
assert.equal(cell.hasBr, true, 'the <br> did not render as a line break')
assert.equal(cell.text.includes('<br'), false, 'the literal <br> tag is still shown')
assert.equal(cell.codes, 2, 'inline code in the cell did not render as code')
assert.deepEqual(cell.lines, ['Density', 'Temperature'])

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log('table-br: <br> and inline code render inside live table cells')
console.log(`screenshot: ${out}`)
socket.close()
