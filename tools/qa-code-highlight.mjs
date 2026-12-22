// QA helper: Paper code highlighting is stronger and choosable in Preferences.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=results" &
//   node tools/qa-code-highlight.mjs /tmp/qa-code-highlight.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-code-highlight.png'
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
    throw new Error(result.exceptionDetails.text ?? JSON.stringify(result.exceptionDetails))
  }
  return result.result?.value
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
async function waitFor(expression, timeout = 8_000, label = expression) {
  const started = Date.now()
  while (Date.now() - started < timeout) {
    if (await evaluate(expression)) return
    await sleep(100)
  }
  throw new Error(`timed out waiting for ${label}`)
}

const openPreferences = `document.querySelector('button[aria-label="Preferences"]')?.click()`
const closePreferences = `[...document.querySelectorAll('.panel[role="dialog"] button')]
  .find((button) => button.textContent.trim() === 'Done')?.click()`
const row = (label) => `[...document.querySelectorAll('.panel[role="dialog"] .row')]
  .find((candidate) => candidate.querySelector('.label')?.textContent.trim() === ${JSON.stringify(label)})`
const cssVar = (name) =>
  `getComputedStyle(document.documentElement).getPropertyValue(${JSON.stringify(name)}).trim()`
const norm = (value) => String(value).replace(/\s+/g, '')

const setSelect = (label, value) =>
  evaluate(`(() => {
    const select = ${row(label)}?.querySelector('select')
    if (!select) return false
    select.value = ${JSON.stringify(value)}
    select.dispatchEvent(new Event('change', { bubbles: true }))
    return true
  })()`)

const setColourInput = (ariaLabel, value) =>
  evaluate(`(() => {
    const input = document.querySelector('.panel[role="dialog"] input[aria-label=' + ${JSON.stringify(JSON.stringify(ariaLabel))} + ']')
    if (!input) return false
    input.value = ${JSON.stringify(value)}
    input.dispatchEvent(new Event('input', { bubbles: true }))
    return true
  })()`)

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=results`,
})
await sleep(2200)
await evaluate(`(() => {
  for (const key of [
    'numtac.codeHighlight',
    'numtac.codeHighlightTop',
    'numtac.codeHighlightBottom',
    'numtac.editorBackground',
  ]) localStorage.removeItem(key)
})()`)
await send('Page.reload')
await sleep(2200)
await waitFor(`Boolean(document.querySelector('.cm-content'))`, 6_000, 'the Results editor')

const documentText = [
  '# Results',
  '',
  'The inline token `inline_code` and `100.1 dB` should stand out clearly.',
  '',
  '```python',
  'def chunk_edges(nb: int):',
  '    return [0, nb]',
  '```',
  '',
].join('\n')
await evaluate(
  `window.__NUMTAC_DEMO__.appSave('chapter-01', 'results', ${JSON.stringify(documentText)})`,
)
await waitFor(
  `Boolean(document.querySelector('.cm-lp-code')) && Boolean(document.querySelector('.cm-lp-codeblock'))`,
  6_000,
  'rendered inline and fenced code',
)

// Set Paper background through Preferences.
await evaluate(openPreferences)
await waitFor(
  `document.querySelector('.panel[role="dialog"]')?.getAttribute('aria-label') === 'Preferences'`,
  3_000,
  'the Preferences dialog',
)
assert.equal(await setSelect('Background', 'paper'), true, 'Background select is missing')
await sleep(250)

// Default Parchment highlight is stronger than the old wash.
const patch = await evaluate(cssVar('--cm-codeblock-bg'))
assert.ok(
  norm(patch).includes('rgba(255,246,201,0.99)') &&
    norm(patch).includes('rgba(245,221,143,0.86)'),
  `the default Parchment block highlight is not the stronger gradient: ${patch}`,
)
const inlinePatch = await evaluate(cssVar('--cm-inline-code-bg'))
assert.ok(
  norm(inlinePatch).includes('rgba(255,246,201,0.97)') &&
    norm(inlinePatch).includes('rgba(245,221,143,0.82)'),
  `the default Parchment inline highlight is not the stronger gradient: ${inlinePatch}`,
)
const inlineComputedDefault = await evaluate(
  `getComputedStyle(document.querySelector('.cm-lp-code')).backgroundImage`,
)
assert.ok(
  norm(inlineComputedDefault).includes('255,246,201') &&
    norm(inlineComputedDefault).includes('245,221,143'),
  `the inline code element did not render the stronger default: ${inlineComputedDefault}`,
)

// Sage preset changes both inline code and code blocks live.
assert.equal(await setSelect('Code highlight', 'sage'), true, 'Code highlight select is missing')
await sleep(200)
const sageBlock = await evaluate(cssVar('--cm-codeblock-bg'))
const sageInline = await evaluate(cssVar('--cm-inline-code-bg'))
assert.ok(
  norm(sageBlock).includes('rgba(241,248,226,0.99)') &&
    norm(sageBlock).includes('rgba(207,227,182,0.86)'),
  `Sage did not update the block highlight: ${sageBlock}`,
)
assert.ok(
  norm(sageInline).includes('rgba(241,248,226,0.97)') &&
    norm(sageInline).includes('rgba(207,227,182,0.82)'),
  `Sage did not update the inline highlight: ${sageInline}`,
)
const inlineComputedSage = await evaluate(
  `getComputedStyle(document.querySelector('.cm-lp-code')).backgroundImage`,
)
assert.notEqual(inlineComputedSage, inlineComputedDefault, 'inline code style did not change')

// Custom top/bottom colours.
assert.equal(await setSelect('Code highlight', 'custom'), true, 'Custom option is missing')
await sleep(150)
assert.equal(await setColourInput('Highlight top colour', '#e8f0ff'), true, 'Highlight top picker missing')
assert.equal(await setColourInput('Highlight bottom colour', '#b8ccff'), true, 'Highlight bottom picker missing')
await sleep(200)
const customBlock = await evaluate(cssVar('--cm-codeblock-bg'))
const customInline = await evaluate(cssVar('--cm-inline-code-bg'))
assert.ok(
  norm(customBlock).includes('rgba(232,240,255,0.99)') &&
    norm(customBlock).includes('rgba(184,204,255,0.86)'),
  `Custom did not update the block highlight: ${customBlock}`,
)
assert.ok(
  norm(customInline).includes('rgba(232,240,255,0.97)') &&
    norm(customInline).includes('rgba(184,204,255,0.82)'),
  `Custom did not update the inline highlight: ${customInline}`,
)
assert.equal(
  await evaluate(`localStorage.getItem('numtac.codeHighlight')`),
  'custom',
  'the custom highlight choice was not persisted',
)

await evaluate(closePreferences)
await sleep(250)
const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
const darkOut = out.replace(/\.png$/i, '-dark.png')
await send('Emulation.setEmulatedMedia', {
  features: [{ name: 'prefers-color-scheme', value: 'dark' }],
})
await sleep(250)
const darkShot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(darkOut, Buffer.from(darkShot.data, 'base64'))
await send('Emulation.setEmulatedMedia', {
  features: [{ name: 'prefers-color-scheme', value: 'light' }],
})

// Reload: Custom colours persist.
await send('Page.reload')
await sleep(2200)
const reloaded = await evaluate(cssVar('--cm-codeblock-bg'))
assert.ok(
  norm(reloaded).includes('rgba(232,240,255,0.99)') &&
    norm(reloaded).includes('rgba(184,204,255,0.86)'),
  `Custom highlight did not survive a reload: ${reloaded}`,
)

// Reset highlight returns to Parchment.
await evaluate(openPreferences)
await waitFor(
  `document.querySelector('.panel[role="dialog"]')?.getAttribute('aria-label') === 'Preferences'`,
  3_000,
  'the Preferences dialog after reload',
)
const reset = await evaluate(`(() => {
  const button = [...document.querySelectorAll('.panel[role="dialog"] button')]
    .find((candidate) => candidate.textContent.trim() === 'Reset highlight')
  if (!button) return false
  button.click()
  return true
})()`)
assert.equal(reset, true, 'Reset highlight button is missing')
await sleep(250)
assert.equal(
  await evaluate(`${row('Code highlight')}?.querySelector('select')?.value ?? null`),
  'parchment',
  'Reset highlight did not choose Parchment',
)
const resetBlock = await evaluate(cssVar('--cm-codeblock-bg'))
assert.ok(
  norm(resetBlock).includes('rgba(255,246,201,0.99)'),
  `Reset highlight did not restore Parchment: ${resetBlock}`,
)

// Non-Paper backgrounds keep their existing flat palette code style.
assert.equal(await setSelect('Background', 'palette'), true)
await sleep(200)
const paletteBlock = await evaluate(cssVar('--cm-codeblock-bg'))
assert.ok(
  !norm(paletteBlock).includes('gradient'),
  `Non-Paper background leaked the Paper highlight: ${paletteBlock}`,
)
assert.equal(
  await evaluate(cssVar('--cm-code-gloss')),
  'none',
  'Non-Paper background kept the Paper gloss',
)

console.log('code-highlight: stronger Parchment default renders on inline and block code')
console.log('code-highlight: Sage + Custom colours apply live, persist, and reset to Parchment')
console.log('code-highlight: non-Paper palettes keep their flat code style')
console.log(`screenshots: ${out}, ${darkOut}`)
socket.close()
