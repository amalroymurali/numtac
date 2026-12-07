// QA helper: checks the Present panel in the demo harness.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=present" &
//   node tools/qa-present.mjs /tmp/present.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-present.png'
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

async function waitFor(expression, timeout = 12_000, label = expression) {
  const started = Date.now()
  while (Date.now() - started < timeout) {
    if (await evaluate(expression)) return
    await sleep(150)
  }
  throw new Error(`timed out waiting for ${label}`)
}

const clickButton = (label) => `(() => {
  const button = [...document.querySelectorAll('button')]
    .find((candidate) => candidate.textContent.trim() === ${JSON.stringify(label)})
  if (!button) throw new Error('button not found: ' + ${JSON.stringify(label)})
  button.click()
})()`

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=present`,
})
await sleep(2500)

assert.equal(
  await evaluate(`document.querySelector('.present') ? 'present' : 'missing'`),
  'present',
  'the Present panel did not mount',
)

// The editor must be the full ProseStage suite, not the plain StageWorkspace.
assert.equal(
  await evaluate(`document.querySelector('.formatbar') ? 'yes' : 'no'`),
  'yes',
  'the Present editor is missing the format bar',
)
assert.equal(
  await evaluate(`document.querySelector('.agent-trigger') ? 'yes' : 'no'`),
  'yes',
  'the Present editor is missing Agent at cursor',
)
assert.equal(
  await evaluate(`document.querySelector('.outline-toggle') ? 'yes' : 'no'`),
  'yes',
  'the Present editor is missing the outline toggle',
)

const initial = await evaluate(`document.querySelector('.side-state')?.innerText ?? ''`)
assert.ok(initial.includes('No deck yet'), 'the panel should start without a deck')

await evaluate(`document.querySelector('.side-foot .build').click()`)
await waitFor(
  `document.querySelector('.panel[aria-label="Present build console"] .status')?.textContent.trim() === 'done'`,
  12_000,
  'the Present build to finish',
)
await evaluate(clickButton('Close'))
await sleep(250)

const titles = await evaluate(
  `[...document.querySelectorAll('.slide-item')].map((item) => item.innerText.replace(/\\s+/g, ' ').trim())`,
)
assert.ok(titles.some((title) => title.includes('Full deck')), 'Full deck entry is missing')
assert.ok(titles.some((title) => title.includes('Overview')), 'Overview slide is missing')
assert.ok(titles.some((title) => title.includes('Details')), 'Details slide is missing')
assert.ok(titles.some((title) => title.includes('Thank you')), 'Thank you slide is missing')

await waitFor(
  `document.querySelector('iframe.deck')?.src.includes('demo-slide.html')`,
  5_000,
  'the Quarto slide preview',
)
assert.ok(
  (await evaluate(`document.querySelector('iframe.deck')?.src ?? ''`)).includes(
    'title=Overview',
  ),
  'the first slide preview is not Overview',
)

// Saving present.qmd must rebuild the deck through the saveEpoch hook.
const buildsBefore = await evaluate(`window.__NUMTAC_DEMO__.presentBuilds()`)
await evaluate(`(() => {
  const content = document.querySelector('.cm-content')
  if (!content) throw new Error('the editor is missing')
  content.focus()
  document.execCommand('selectAll')
  document.execCommand('insertText', false, '# Auto build title\\n\\nA sentence for the auto build.')
})()`)
await sleep(300)
await evaluate(`document.querySelector('.save').click()`)
await waitFor(
  `window.__NUMTAC_DEMO__.presentBuilds() === ${buildsBefore + 1}`,
  5_000,
  'the save-triggered rebuild to start',
)
await waitFor(
  `!document.querySelector('.run-strip')`,
  12_000,
  'the save-triggered rebuild to finish',
)
const buildsAfter = await evaluate(`window.__NUMTAC_DEMO__.presentBuilds()`)
assert.equal(
  buildsAfter,
  buildsBefore + 1,
  'saving present.qmd did not rebuild the deck',
)

// Clicking a slide must switch the fast preview without rebuilding.
await evaluate(`(() => {
  const item = [...document.querySelectorAll('.slide-item')]
    .find((candidate) => candidate.innerText.includes('Details'))
  if (!item) throw new Error('Details slide is missing')
  item.click()
})()`)
await waitFor(
  `document.querySelector('iframe.deck')?.src.includes('title=Details')`,
  5_000,
  'the Details slide preview',
)

// Full screen must present the preview and leave again.
await evaluate(`(() => {
  const button = [...document.querySelectorAll('button')]
    .find((candidate) => candidate.textContent.trim() === 'Full screen')
  if (!button) throw new Error('Full screen button is missing')
  button.click()
})()`)
await waitFor(
  `[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Exit full screen')`,
  3_000,
  'the full screen mode',
)
await evaluate(`(() => {
  const button = [...document.querySelectorAll('button')]
    .find((candidate) => candidate.textContent.trim() === 'Exit full screen')
  if (!button) throw new Error('Exit full screen button is missing')
  button.click()
})()`)
await waitFor(
  `[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Full screen')`,
  3_000,
  'leaving full screen',
)

// The source toggle exposes the generated slide qmd.
await evaluate(`(() => {
  const button = [...document.querySelectorAll('button')]
    .find((candidate) => candidate.textContent.trim() === 'Source')
  if (!button) throw new Error('Source button is missing')
  button.click()
})()`)
await sleep(300)
assert.ok(
  (await evaluate(`document.querySelector('pre.source')?.innerText ?? ''`)).includes('## Details'),
  'the source view does not show the selected slide qmd',
)
await evaluate(`(() => {
  const button = [...document.querySelectorAll('button')]
    .find((candidate) => candidate.textContent.trim() === 'Source')
  if (!button) throw new Error('Source button is missing')
  button.click()
})()`)
await sleep(200)

// Render-Full must produce the full-deck iframe.
await evaluate(`(() => {
  const button = [...document.querySelectorAll('button')]
    .find((candidate) => candidate.textContent.includes('Render-Full'))
  if (!button) throw new Error('Render-Full button is missing')
  button.click()
})()`)
await waitFor(
  `document.querySelector('iframe.deck')?.src.includes('/demo-present.html')`,
  12_000,
  'the full deck iframe',
)

const fullSrc = await evaluate(`document.querySelector('iframe.deck')?.src ?? ''`)
assert.ok(fullSrc.includes('/demo-present.html'), `the full deck iframe did not load: ${fullSrc}`)
assert.equal(
  await evaluate(`document.querySelector('.position')?.innerText ?? ''`),
  'Full deck',
  'the preview did not switch to Full deck',
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log('present: full ProseStage editor (format bar, agent, outline)')
console.log('build deck: 3 slides + Full deck entry')
console.log('click a slide: Quarto preview switches')
console.log('full screen: enters and leaves the preview')
console.log('source toggle: shows the slide qmd')
console.log('Render-Full: iframe loads the full deck')
console.log(`screenshot: ${out}`)
socket.close()
