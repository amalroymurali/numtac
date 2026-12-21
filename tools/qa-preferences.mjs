// QA helper: checks the Preferences dialog in the demo harness.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=present" &
//   node tools/qa-preferences.mjs /tmp/preferences.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-preferences.png'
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

async function waitFor(expression, timeout = 8_000, label = expression) {
  const started = Date.now()
  while (Date.now() - started < timeout) {
    if (await evaluate(expression)) return
    await sleep(150)
  }
  throw new Error(`timed out waiting for ${label}`)
}

const openPreferences = `document.querySelector('button[aria-label="Preferences"]')?.click()`
const closePreferences = `[...document.querySelectorAll('.panel[role="dialog"] button')]
  .find((button) => button.textContent.trim() === 'Done')?.click()`
const row = (label) => `[...document.querySelectorAll('.panel[role="dialog"] .row')]
  .find((candidate) => candidate.querySelector('.label')?.textContent.trim() === ${JSON.stringify(label)})`
const check = (label) => `[...document.querySelectorAll('.panel[role="dialog"] .check')]
  .find((candidate) => candidate.textContent.includes(${JSON.stringify(label)}))`

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=present`,
})
await sleep(2500)

await evaluate(openPreferences)
await waitFor(
  `document.querySelector('.panel[role="dialog"]')?.getAttribute('aria-label') === 'Preferences'`,
  3_000,
  'the Preferences dialog',
)

// The interface size scales the whole app, not the document text.
const rootFont = `parseFloat(getComputedStyle(document.documentElement).fontSize)`
const tableFont = `parseFloat(getComputedStyle(document.querySelector('.tab-strip') ?? document.body).fontSize)`
// A previous run may have left a scale in localStorage; start from 100 %.
await evaluate(`(() => {
  const input = ${row('Size')}.querySelector('input[type="range"]')
  input.value = '1'
  input.dispatchEvent(new Event('input', { bubbles: true }))
})()`)
await waitFor(`${rootFont} === 16`, 3_000, 'the 100 % interface size')
await evaluate(`(() => {
  const input = ${row('Size')}.querySelector('input[type="range"]')
  input.value = '1.2'
  input.dispatchEvent(new Event('input', { bubbles: true }))
})()`)
await waitFor(`${rootFont} > 19`, 3_000, 'the interface to grow')
assert.ok(
  (await evaluate(rootFont)) >= 19.1,
  'the root font size did not follow the interface scale',
)
assert.ok(
  (await evaluate(`parseFloat(getComputedStyle(document.body).fontSize)`)) > 14,
  'the body text did not grow with the interface scale',
)

// Change the palette, cursor style and cursor colour.
await evaluate(`(() => {
  const select = ${row('Palette')}.querySelector('select')
  select.value = 'dark'
  select.dispatchEvent(new Event('change', { bubbles: true }))
})()`)
await evaluate(`(() => {
  const button = [...document.querySelectorAll('.panel[role="dialog"] .seg button')]
    .find((candidate) => candidate.textContent.trim() === 'Block')
  if (!button) throw new Error('Block cursor button is missing')
  button.click()
})()`)
await evaluate(`(() => {
  const input = ${row('Cursor colour')}.querySelector('input[type="color"]')
  input.value = '#ff0000'
  input.dispatchEvent(new Event('input', { bubbles: true }))
})()`)
await evaluate(`(() => {
  const input = ${check('Wrap long lines')}.querySelector('input')
  input.checked = false
  input.dispatchEvent(new Event('change', { bubbles: true }))
})()`)

await waitFor(
  `document.documentElement.style.getPropertyValue('--cm-bg') === '#16181d'`,
  3_000,
  'the Dark palette background',
)
assert.equal(
  await evaluate(`document.documentElement.style.getPropertyValue('--cm-cursor')`),
  '#ff0000',
  'the cursor colour did not apply',
)
assert.equal(
  await evaluate(`document.querySelector('.editor-host')?.getAttribute('data-cursor')`),
  'block',
  'the cursor style did not apply',
)
assert.equal(
  await evaluate(`${check('Wrap long lines')}.querySelector('input').checked`),
  false,
  'word wrap did not turn off',
)

// Paper background: the CERFACS paper tint plus the grain tile.
await evaluate(`(() => {
  const select = ${row('Background')}.querySelector('select')
  select.value = 'paper'
  select.dispatchEvent(new Event('change', { bubbles: true }))
})()`)
await waitFor(
  `document.documentElement.style.getPropertyValue('--cm-bg') === '#f9f4e2'`,
  3_000,
  'the Paper background colour',
)
assert.ok(
  (await evaluate(`document.documentElement.style.getPropertyValue('--cm-bg-image')`))
    .includes('paper-grain.png'),
  'the paper grain image did not apply',
)
assert.equal(
  await evaluate(
    `fetch('/paper-grain.png').then((response) => response.ok)`,
  ),
  true,
  'the bundled paper grain asset is missing',
)
assert.equal(
  await evaluate(`document.documentElement.style.getPropertyValue('--cm-text')`),
  '#3b3226',
  'Paper with the Dark palette did not switch to dark ink text',
)
await evaluate(`(() => {
  const input = ${row('Text colour')}.querySelector('input[type="color"]')
  input.value = '#112233'
  input.dispatchEvent(new Event('input', { bubbles: true }))
})()`)
await waitFor(
  `document.documentElement.style.getPropertyValue('--cm-text') === '#112233'`,
  3_000,
  'the custom text colour',
)

// Close, reload, and check that the preferences survived.
await evaluate(closePreferences)
await sleep(300)
await send('Page.reload')
await sleep(2500)
await evaluate(openPreferences)
await waitFor(
  `document.querySelector('.panel[role="dialog"]') ? true : false`,
  3_000,
  'the Preferences dialog after reload',
)
assert.equal(
  await evaluate(`${row('Palette')}.querySelector('select').value`),
  'dark',
  'the palette was not persisted',
)
assert.equal(
  await evaluate(`${row('Cursor colour')}.querySelector('input[type="color"]').value`),
  '#ff0000',
  'the cursor colour was not persisted',
)
assert.equal(
  await evaluate(`${check('Wrap long lines')}.querySelector('input').checked`),
  false,
  'word wrap was not persisted',
)
assert.ok(
  (await evaluate(rootFont)) >= 19.1,
  'the interface size was not persisted',
)
assert.equal(
  await evaluate(`${row('Size')}.querySelector('input[type="range"]').value`),
  '1.2',
  'the interface size slider did not keep its value',
)
assert.equal(
  await evaluate(`${row('Background')}.querySelector('select').value`),
  'paper',
  'the editor background was not persisted',
)
assert.equal(
  await evaluate(`document.documentElement.style.getPropertyValue('--cm-bg')`),
  '#f9f4e2',
  'the paper background colour was not restored after reload',
)
assert.ok(
  (await evaluate(`document.documentElement.style.getPropertyValue('--cm-bg-image')`))
    .includes('paper-grain.png'),
  'the paper grain image was not restored after reload',
)
assert.equal(
  await evaluate(`${row('Text colour')}.querySelector('input[type="color"]').value`),
  '#112233',
  'the text colour was not persisted',
)
assert.equal(
  await evaluate(`document.documentElement.style.getPropertyValue('--cm-text')`),
  '#112233',
  'the custom text colour was not restored after reload',
)

// Reset editor returns the background to the palette surface.
await evaluate(`[...document.querySelectorAll('.panel[role="dialog"] button')]
  .find((button) => button.textContent.trim() === 'Reset editor')?.click()`)
await waitFor(
  `document.documentElement.style.getPropertyValue('--cm-bg-image') === 'none'`,
  3_000,
  'Reset editor to clear the paper background',
)
assert.equal(
  await evaluate(`${row('Background')}.querySelector('select').value`),
  'palette',
  'Reset editor did not return the background to Palette',
)
assert.notEqual(
  await evaluate(`document.documentElement.style.getPropertyValue('--cm-text')`),
  '#112233',
  'Reset editor did not clear the custom text colour',
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log('preferences: document, editor and layout in one dialog')
console.log('interface: the size slider scales the app and survives a reload')
console.log('editor: palette, cursor style, cursor colour and wrap apply live')
console.log('persistence: the editor preferences survive a reload')
console.log(`screenshot: ${out}`)
socket.close()
