// QA helper: the editor palette presets inspired by VS Code, Obsidian,
// Sublime Text, LyX and Word apply live, persist, and keep paper readable.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=instruct" &
//   node tools/qa-editor-palettes.mjs /tmp/editor-palettes.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'editor-palettes.png'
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
const waitFor = async (expression, timeout = 5_000, label = expression) => {
  const started = Date.now()
  while (Date.now() - started < timeout) {
    if (await evaluate(expression)) return
    await sleep(100)
  }
  throw new Error(`timed out waiting for ${label}`)
}
const cssVar = (name) =>
  evaluate(`document.documentElement.style.getPropertyValue(${JSON.stringify(name)})`)
const paletteRow = `[...document.querySelectorAll('.panel[role="dialog"] .row')]
  .find((row) => row.querySelector('.label')?.textContent.trim() === 'Palette')`
const backgroundRow = `[...document.querySelectorAll('.panel[role="dialog"] .row')]
  .find((row) => row.querySelector('.label')?.textContent.trim() === 'Background')`
const selectPalette = (id) =>
  evaluate(`(() => {
    const select = ${paletteRow}.querySelector('select')
    select.value = ${JSON.stringify(id)}
    select.dispatchEvent(new Event('change', { bubbles: true }))
  })()`)

const presets = [
  {
    id: 'vscode-dark',
    label: 'VS Code Dark',
    bg: '#1f1f1f',
    text: '#cccccc',
    muted: '#6e7681',
    accent: '#0078d4',
    accent2: '#4daafc',
    codeBg: '#2b2b2b',
    border: '#2b2b2b',
  },
  {
    id: 'vscode-light',
    label: 'VS Code Light',
    bg: '#ffffff',
    text: '#3b3b3b',
    muted: '#6e7681',
    accent: '#005fb8',
    accent2: '#0451a5',
    codeBg: '#f8f8f8',
    border: '#e5e5e5',
  },
  {
    id: 'obsidian-dark',
    label: 'Obsidian Dark',
    bg: '#1c1c1c',
    text: '#dadada',
    muted: '#b3b3b3',
    accent: '#a68af9',
    accent2: '#53dfdd',
    codeBg: '#232323',
    border: '#333333',
  },
  {
    id: 'obsidian-light',
    label: 'Obsidian Light',
    bg: '#ffffff',
    text: '#222222',
    muted: '#5c5c5c',
    accent: '#8a5cf5',
    accent2: '#00bfbc',
    codeBg: '#fafafa',
    border: '#e4e4e4',
  },
  {
    id: 'monokai',
    label: 'Sublime Text (Monokai)',
    bg: '#272822',
    text: '#f8f8f2',
    muted: '#75715e',
    accent: '#66d9ef',
    accent2: '#a6e22e',
    codeBg: '#3e3d32',
    border: '#49483e',
  },
  {
    id: 'lyx',
    label: 'LyX Classic',
    bg: '#faf0e6',
    text: '#000000',
    muted: '#666666',
    accent: '#00008b',
    accent2: '#008080',
    codeBg: '#f0ffff',
    border: '#bfbfbf',
  },
  {
    id: 'word',
    label: 'Word (Office)',
    bg: '#ffffff',
    text: '#323130',
    muted: '#605e5c',
    accent: '#0f6cbd',
    accent2: '#038387',
    codeBg: '#f3f2f1',
    border: '#d2d0ce',
  },
]

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=instruct`,
})
await sleep(2000)
await evaluate(`(() => {
  for (const key of [
    'numtac.editorPalette',
    'numtac.editorBackground',
    'numtac.editorTextColor',
    'numtac.selectionColor',
    'numtac.cursorColor',
    'numtac.editorFont',
  ]) localStorage.removeItem(key)
})()`)
await send('Page.reload')
await sleep(2400)

await evaluate(`document.querySelector('button[aria-label="Preferences"]')?.click()`)
await waitFor(
  `document.querySelector('.panel[role="dialog"]')?.getAttribute('aria-label') === 'Preferences'`,
  3_000,
  'the Preferences dialog',
)
await evaluate(`(() => {
  const select = ${backgroundRow}.querySelector('select')
  select.value = 'palette'
  select.dispatchEvent(new Event('change', { bubbles: true }))
})()`)

// All original palettes remain, followed by the new presets.
const options = await evaluate(`[...${paletteRow}.querySelector('select').options].map((o) => ({ id: o.value, label: o.textContent.trim() }))`)
for (const id of ['studio', 'light', 'dark', 'sepia', 'nord']) {
  assert.ok(options.some((option) => option.id === id), `the original palette ${id} is missing`)
}
for (const preset of presets) {
  const option = options.find((candidate) => candidate.id === preset.id)
  assert.ok(option, `the ${preset.label} palette is missing`)
  assert.equal(option.label, preset.label, `the ${preset.id} label is wrong`)
  await selectPalette(preset.id)
  await waitFor(
    `document.documentElement.style.getPropertyValue('--cm-bg') === ${JSON.stringify(preset.bg)}`,
    3_000,
    preset.label,
  )
  assert.equal(await cssVar('--cm-text'), preset.text, `${preset.id} text colour`)
  assert.equal(await cssVar('--cm-muted'), preset.muted, `${preset.id} muted colour`)
  assert.equal(await cssVar('--cm-accent'), preset.accent, `${preset.id} accent colour`)
  assert.equal(await cssVar('--cm-accent-2'), preset.accent2, `${preset.id} accent2 colour`)
  assert.equal(await cssVar('--cm-code-bg'), preset.codeBg, `${preset.id} code background`)
  assert.equal(await cssVar('--cm-border'), preset.border, `${preset.id} border colour`)
  assert.equal(
    await evaluate(`${paletteRow}.querySelector('select')?.value`),
    preset.id,
    `${preset.id} select value`,
  )
  assert.ok(
    await evaluate(`Boolean(${paletteRow}.querySelector('.swatch')?.style.background)`),
    `${preset.id} swatch is missing`,
  )
}

// Paper background stays readable with the new dark presets (dark ink).
await selectPalette('obsidian-dark')
await evaluate(`(() => {
  const select = ${backgroundRow}.querySelector('select')
  select.value = 'paper'
  select.dispatchEvent(new Event('change', { bubbles: true }))
})()`)
await waitFor(
  `document.documentElement.style.getPropertyValue('--cm-bg') === '#f9f4e2'`,
  3_000,
  'the paper background',
)
assert.equal(await cssVar('--cm-text'), '#3b3226', 'paper with Obsidian Dark did not switch to dark ink')
assert.ok(
  (await cssVar('--cm-bg-image')).includes('paper-grain.png'),
  'paper grain is missing with Obsidian Dark',
)

// Back to a palette background, select Obsidian Dark, close and reload: the
// choice persists.
await evaluate(`(() => {
  const select = ${backgroundRow}.querySelector('select')
  select.value = 'palette'
  select.dispatchEvent(new Event('change', { bubbles: true }))
})()`)
await selectPalette('obsidian-dark')
await waitFor(
  `document.documentElement.style.getPropertyValue('--cm-bg') === '#1c1c1c'`,
  3_000,
  'Obsidian Dark again',
)
await evaluate(
  `[...document.querySelectorAll('.panel[role="dialog"] button')].find((b) => b.textContent.trim() === 'Done')?.click()`,
)
await sleep(250)
await send('Page.reload')
await sleep(2400)
assert.equal(await cssVar('--cm-bg'), '#1c1c1c', 'Obsidian Dark did not survive a reload')
assert.equal(await cssVar('--cm-text'), '#dadada', 'Obsidian Dark text did not survive a reload')
assert.equal(
  await evaluate(`localStorage.getItem('numtac.editorPalette')`),
  'obsidian-dark',
  'the palette id was not stored',
)

const { data } = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(data, 'base64'))

// Leave the editor on the default palette for later QA runs.
await evaluate(`localStorage.removeItem('numtac.editorPalette'); localStorage.removeItem('numtac.editorBackground')`)
console.log('palettes: 7 new editor templates added alongside the 5 originals')
console.log('palettes: colours apply live, swatches match, paper stays readable, choice persists')
console.log(`screenshot: ${out}`)
socket.close()
