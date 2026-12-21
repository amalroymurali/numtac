// QA helper: Results has no Provenance panel and its outline tree contains the
// figure under its section; clicking the figure selects its source.
//
//   npm run dev
//   Google Chrome --headless=new --remote-debugging-port=9222 ... &
//   node tools/qa-results-outline.mjs [screenshot.png]
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-results-outline.png'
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
  if (result.exceptionDetails) throw new Error(result.exceptionDetails.text ?? 'evaluation failed')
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
  url: `${base}/demo.html?chapter=chapter-01&stage=results`,
})
await sleep(2500)

assert.equal(
  await evaluate(`Boolean(document.querySelector('.provenance, .pane.report'))`),
  false,
  'the Results page still renders the Provenance panel',
)
if (!(await evaluate(`Boolean(document.querySelector('.outline'))`))) {
  await evaluate(`document.querySelector('.outline-toggle')?.click()`)
}
await waitFor(`Boolean(document.querySelector('.outline .label.figure'))`, 4_000, 'the outline plot row')

const figure = await evaluate(`(() => {
  const labels = [...document.querySelectorAll('.outline .label.figure')]
  const row = labels.find((label) => label.innerText.includes('Mean velocity profile'))
  if (!row) return null
  return {
    text: row.innerText,
    glyph: row.querySelector('.figure-glyph')?.textContent,
    nested: Boolean(row.closest('ul.outline-list')?.parentElement?.closest('ul.outline-list')),
    title: row.getAttribute('title'),
  }
})()`)
assert.ok(figure, 'the Results figure is missing from the outline')
assert.equal(figure.glyph, '▣', 'the outline plot row has no plot glyph')
assert.ok(figure.nested, 'the figure is not nested under its section in the outline')
assert.ok(figure.title.includes('plots/velocity-profile.html'), 'the figure row lost its source tooltip')

await evaluate(`(() => {
  const row = [...document.querySelectorAll('.outline .label.figure')]
    .find((label) => label.innerText.includes('Mean velocity profile'))
  row.click()
})()`)
await sleep(400)
await waitFor(
  `[...document.querySelectorAll('.cm-line')].some((line) => line.textContent.includes('velocity-profile.html'))`,
  3_000,
  'the figure source line to become active',
)
assert.equal(
  await evaluate(`Boolean(document.querySelector('.outline .label.figure.active'))`),
  true,
  'clicking the figure did not highlight its outline row',
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log('results-outline: no Provenance panel, figure nested in outline, click jumps to source')
console.log(`screenshot: ${out}`)
socket.close()
