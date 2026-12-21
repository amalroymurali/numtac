// QA helper: fenced code blocks render as code blocks, inline code uses the
// glossy paper highlight, and the outline pane gets the paper-glass surface.
//
//   npm run dev
//   Google Chrome --headless=new --remote-debugging-port=9222 ... &
//   node tools/qa-code-and-paper.mjs [screenshot.png]
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-code-and-paper.png'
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
const row = (label) => `[...document.querySelectorAll('.panel[role="dialog"] .row')]
  .find((candidate) => candidate.querySelector('.label')?.textContent.trim() === ${JSON.stringify(label)})`

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=results`,
})
await sleep(2500)

// Select the Paper background through Preferences.
await evaluate(`document.querySelector('button[aria-label="Preferences"]')?.click()`)
await waitFor(`Boolean(${row('Background')})`, 4_000, 'the Preferences dialog')
await evaluate(`(() => {
  const select = ${row('Background')}.querySelector('select')
  select.value = 'paper'
  select.dispatchEvent(new Event('change', { bubbles: true }))
})()`)
await waitFor(
  `document.documentElement.style.getPropertyValue('--cm-bg') === '#f9f4e2'`,
  3_000,
  'the Paper background',
)
await evaluate(`[...document.querySelectorAll('.panel[role="dialog"] button')]
  .find((button) => button.textContent.trim() === 'Done')?.click()`)

// Ensure the outline pane is visible.
if (!(await evaluate(`Boolean(document.querySelector('.outline'))`))) {
  await evaluate(`document.querySelector('.outline-toggle')?.click()`)
}
await waitFor(`Boolean(document.querySelector('.outline'))`, 3_000, 'the outline pane')

const markdown = [
  '# Code sample',
  '',
  'Inline `rec_active = false` and `FWH_AVERAGE_OFF`.',
  '',
  '```python',
  'FWH_AVERAGE_OFF = tuple(n for n in rec',
  '                       if n.endswith(("_mean", "_rms")))',
  'assert len(FWH_AVERAGE_OFF) == 8',
  '```',
  '',
  'After the block.',
].join('\n')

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
await send('Input.insertText', { text: markdown })
await sleep(500)

await waitFor(`Boolean(document.querySelector('.cm-lp-codeblock'))`, 4_000, 'the rendered code block')
const code = await evaluate(`(() => {
  const block = document.querySelector('.cm-lp-codeblock')
  const style = getComputedStyle(block)
  return {
    text: block.textContent,
    hasFence: block.textContent.includes('\`\`\`'),
    font: style.fontFamily,
    backgroundImage: style.backgroundImage,
    borderStyle: style.borderTopStyle,
  }
})()`)
assert.equal(code.hasFence, false, 'the code fence markers leaked into the rendered block')
assert.ok(code.text.includes('FWH_AVERAGE_OFF = tuple'), 'the code content is missing')
assert.ok(
  code.backgroundImage.includes('linear-gradient'),
  `the paper code block is not glossy: ${code.backgroundImage}`,
)
assert.notEqual(code.borderStyle, 'none', 'the code block has no border')

const inline = await evaluate(`(() => {
  const el = document.querySelector('.cm-lp-code')
  if (!el) return null
  const style = getComputedStyle(el)
  return {
    text: el.textContent,
    backgroundImage: style.backgroundImage,
    boxShadow: style.boxShadow,
    font: style.fontFamily,
  }
})()`)
assert.ok(inline, 'the inline code mark is missing')
assert.ok(inline.text.includes('rec_active') || inline.text.includes('FWH_AVERAGE_OFF'))
assert.ok(
  inline.backgroundImage.includes('linear-gradient'),
  `the inline code is not paper-highlighted: ${inline.backgroundImage}`,
)
assert.ok(
  inline.boxShadow !== 'none',
  'the inline code has no glossy inset highlight',
)

const outline = await evaluate(`(() => {
  const el = document.querySelector('.outline')
  const style = getComputedStyle(el)
  const header = getComputedStyle(document.querySelector('.outline-head'))
  return {
    color: style.color,
    background: style.backgroundColor,
    image: style.backgroundImage,
    backdrop: style.backdropFilter || style.webkitBackdropFilter,
    headerImage: header.backgroundImage,
  }
})()`)
assert.equal(outline.color, 'rgb(59, 50, 38)', 'the outline text did not switch to paper ink')
assert.equal(outline.background, 'rgb(240, 234, 217)', 'the outline pane did not darken the paper surface')
assert.ok(
  outline.image.includes('linear-gradient') && outline.image.includes('paper-grain'),
  `the outline pane lost its glass/grain surface: ${outline.image}`,
)
assert.ok(
  /blur\(/.test(outline.backdrop),
  `the outline pane has no glass backdrop: ${outline.backdrop}`,
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
await evaluate(
  `localStorage.removeItem('numtac.editorBackground'); localStorage.removeItem('numtac.editorPalette')`,
)
console.log('code-and-paper: code block, glossy inline code, paper-glass outline')
console.log(`screenshot: ${out}`)
socket.close()
