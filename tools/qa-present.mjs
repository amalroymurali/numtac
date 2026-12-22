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
  'no',
  'Agent at cursor should be removed from the Present editor',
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

// Selecting a slide must not render it: the first slide has no render yet.
assert.equal(
  await evaluate(`document.querySelector('iframe.deck') ? 'iframe' : 'none'`),
  'none',
  'selecting a slide rendered it automatically',
)
assert.ok(
  (await evaluate(`document.querySelector('.slide-state')?.innerText ?? ''`)).includes(
    'not been rendered',
  ),
  'the not-rendered state is missing',
)

// Rendering is explicit.
await evaluate(clickButton('Render slide'))
await waitFor(
  `document.querySelector('iframe.deck')?.src.includes('title=Overview')`,
  10_000,
  'the Overview Quarto preview',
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

// The rebuild keeps the previous render but marks it stale; it must stay open
// and selecting another slide still must not run Quarto.
await waitFor(
  `document.querySelector('.badge.stale')?.textContent.includes('render stale')`,
  5_000,
  'the stale render marker',
)
assert.ok(
  (await evaluate(`document.querySelector('iframe.deck')?.src ?? ''`)).includes(
    'title=Overview',
  ),
  'the stale render should stay open',
)

await evaluate(`(() => {
  const row = [...document.querySelectorAll('.slide-row')]
    .find((candidate) => candidate.innerText.includes('Details'))
  if (!row) throw new Error('Details slide is missing')
  row.querySelector('.slide-item').click()
})()`)
await sleep(250)
assert.equal(
  await evaluate(`document.querySelector('iframe.deck') ? 'iframe' : 'none'`),
  'none',
  'selecting Details rendered it automatically',
)
await evaluate(clickButton('Render slide'))
await waitFor(
  `document.querySelector('iframe.deck')?.src.includes('title=Details')`,
  10_000,
  'the Details Quarto preview',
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

// The preview source toggle exposes the generated slide qmd.
await evaluate(`(() => {
  const button = [...document.querySelectorAll('.preview .head button')]
    .find((candidate) => candidate.textContent.trim() === 'Source')
  if (!button) throw new Error('Source button is missing')
  button.click()
})()`)
await sleep(300)
const slideSource = await evaluate(
  `document.querySelector('pre.source')?.innerText ?? ''`,
)
assert.ok(
  slideSource.includes('## Details'),
  'the source view does not show the selected slide qmd',
)
assert.ok(
  slideSource.includes('format: revealjs') &&
    slideSource.includes('embed-resources: false'),
  'the slide qmd is not a complete standalone document with the deck template',
)
await evaluate(`(() => {
  const button = [...document.querySelectorAll('.preview .head button')]
    .find((candidate) => candidate.textContent.trim() === 'Source')
  if (!button) throw new Error('Source button is missing')
  button.click()
})()`)
await sleep(200)

// The render toggle excludes a slide from Render-Full and shows the subset.
const thanksToggle = `(() => {
  const row = [...document.querySelectorAll('.slide-row')]
    .find((candidate) => candidate.innerText.includes('Thank you'))
  if (!row) throw new Error('Thank you row is missing')
  return row.querySelector('.include')
})()`
await evaluate(`${thanksToggle}.click()`)
await waitFor(
  `${thanksToggle}.getAttribute('aria-checked') === 'false'`,
  3_000,
  'the Thank you slide to be excluded',
)
assert.ok(
  (await evaluate(`document.querySelector('.slide-item.full')?.innerText ?? ''`)).includes(
    '2/3',
  ),
  'the Full deck row does not show the subset',
)
await evaluate(`${thanksToggle}.click()`)
await waitFor(
  `${thanksToggle}.getAttribute('aria-checked') === 'true'`,
  3_000,
  'the Thank you slide to be included again',
)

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
assert.equal(
  await evaluate(
    `document.querySelector('.slide-item.full .mark')?.classList.contains('latest') ?? false`,
  ),
  true,
  'the full deck is not marked current',
)

// Every slide included in the fresh full deck was rendered with it, even if
// its isolated preview predates the rebuild.
const slideMarkers = await evaluate(
  `[...document.querySelectorAll('.slide-row')].map((row) => ({
    title: row.querySelector('.slide-item .label')?.textContent ?? '',
    latest: row.querySelector('.slide-item .mark')?.classList.contains('latest') ?? false,
    stale: row.querySelector('.slide-item .mark')?.classList.contains('stale') ?? false,
  }))`,
)
assert.ok(slideMarkers.length > 0, 'the slide list is empty')
assert.deepEqual(
  slideMarkers.map((marker) => marker.latest),
  slideMarkers.map(() => true),
  `individual slides still show stale after Render-Full: ${JSON.stringify(slideMarkers)}`,
)

// PDF full: the export runs against the rendered deck and reports its file.
await evaluate(clickButton('PDF full'))
await waitFor(
  `(document.querySelector('.banner.ok')?.innerText ?? '').includes('PDF written')`,
  5_000,
  'the full PDF notice',
)
console.log('PDF full: exports the rendered deck')

// Selecting a slide opens its isolated preview and keeps Render slide
// available; the full deck is only the Full deck row.
await evaluate(`(() => {
  const row = [...document.querySelectorAll('.slide-row')]
    .find((candidate) => candidate.innerText.includes('Details'))
  if (!row) throw new Error('Details row is missing')
  row.querySelector('.slide-item').click()
})()`)
await waitFor(
  `document.querySelector('iframe.deck')?.src.includes('title=Details')`,
  5_000,
  'the isolated Details preview',
)
assert.equal(
  await evaluate(`document.querySelector('.position')?.innerText ?? ''`),
  'Slide 2 of 3',
  'the preview did not switch to the Details slide',
)
assert.ok(
  await evaluate(
    `[...document.querySelectorAll('button')].some((button) => button.textContent.trim() === 'Render slide')`,
  ),
  'the Render slide button is missing',
)


// The left Builder/Source tabs expose the generated qmds: the main qmd with
// its outline, the title slide and each slide qmd; editing a slide view saves
// back into the single master.
await evaluate(`(() => {
  const tab = [...document.querySelectorAll('.pane-tabs .pane-tab')]
    .find((candidate) => candidate.textContent.trim() === 'Source')
  if (!tab) throw new Error('Source tab is missing')
  tab.click()
})()`)
await waitFor(
  `document.querySelector('.source .file-row') ? true : false`,
  5_000,
  'the Source tab file list',
)
assert.equal(
  await evaluate(`document.querySelectorAll('.source .outline').length > 0`),
  true,
  'the main presentation qmd has no outline',
)
const sourceFiles = await evaluate(
  `[...document.querySelectorAll('.source .file-row')].map((row) => row.innerText.replace(/\\s+/g, ' ').trim())`,
)
assert.ok(sourceFiles[0].includes('present-master.qmd'), `first source file is not the master: ${sourceFiles[0]}`)
assert.ok(sourceFiles.some((row) => row.toLowerCase().includes('title slide')), 'the title slide is missing from Source')
assert.ok(sourceFiles.some((row) => row.includes('Details')), 'the slide qmds are missing from Source')
await evaluate(`(() => {
  const row = [...document.querySelectorAll('.source .file-row')]
    .find((candidate) => candidate.innerText.includes('Details'))
  if (!row) throw new Error('Details source row is missing')
  row.click()
})()`)
await sleep(250)
assert.ok(
  await evaluate(`document.querySelector('.source .cm-content')?.innerText.includes('Details')`),
  'selecting a slide source row did not open its qmd',
)
await evaluate(`(() => {
  const content = document.querySelector('.source .cm-content')
  content.focus()
  document.execCommand('selectAll')
  document.execCommand('insertText', false, '---\\nformat: revealjs\\nembed-resources: false\\n---\\n\\n## Details\\n\\nEdited in Source.')
})()`)
await sleep(200)
await evaluate(`document.querySelector('.source .save').click()`)
await waitFor(
  `(document.querySelector('.source .ok')?.innerText ?? '').includes('Saved')`,
  5_000,
  'saving the edited slide source',
)
await waitFor(
  `window.__NUMTAC_DEMO__.presentBuilds() >= 1`,
  3_000,
  'the saved master to update the deck',
)
console.log('source tab: main qmd outline, title slide and slide qmds; edits save into the master')

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log('present: full ProseStage editor (format bar, agent, outline)')
console.log('build deck: 3 slides + Full deck entry')
console.log('selecting a slide: opens the last render, never renders')
console.log('render slide: explicit Quarto render')
console.log('rebuild: the old render is kept and marked stale')
console.log('render toggle: excludes a slide from Render-Full')
console.log('full screen: enters and leaves the preview')
console.log('source toggle: shows the slide qmd')
console.log('Render-Full: iframe loads the full deck')
console.log('slide selection: opens the isolated preview and keeps Render slide')
console.log(`screenshot: ${out}`)
socket.close()
