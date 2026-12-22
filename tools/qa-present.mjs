// QA helper: checks the Present panel and its separate preview window in the
// demo harness.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=present" &
//   node tools/qa-present.mjs /tmp/present.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import {
  cleanupPopupTargets,
  cdpBase,
  connectMain,
  openPreviewFromMain,
  sleep,
} from './qa-present-helper.mjs'

const out = process.argv[2] ?? '/tmp/qa-present.png'
const base = process.env.QA_BASE ?? 'http://localhost:1420'
const cdp = cdpBase()

async function closeConsole(client) {
  await client.evaluate(`(() => {
    const panel = document.querySelector('.panel[aria-label="Present build console"]')
    if (!panel) return
    const close = [...panel.querySelectorAll('button')]
      .find((candidate) => candidate.textContent.trim() === 'Close')
    close?.click()
  })()`)
  await sleep(200)
}

await cleanupPopupTargets(cdp)
const main = await connectMain(cdp, base)

// The Present tab stays editor + OpenCode; the slide tree and preview live in
// the preview window opened by the Preview button.
assert.equal(
  await main.evaluate(`document.querySelector('.present') ? 'present' : 'missing'`),
  'present',
  'the Present panel did not mount',
)
assert.equal(
  await main.evaluate(`document.querySelector('.formatbar') ? 'yes' : 'no'`),
  'yes',
  'the Present editor is missing the format bar',
)
assert.equal(
  await main.evaluate(`document.querySelector('.agent-trigger') ? 'yes' : 'no'`),
  'no',
  'Agent at cursor should be removed from the Present editor',
)
assert.equal(
  await main.evaluate(`document.querySelector('.outline-toggle') ? 'yes' : 'no'`),
  'yes',
  'the Present editor is missing the outline toggle',
)
assert.equal(
  await main.evaluate(`document.querySelectorAll('.present .slides, .present .preview').length`),
  0,
  'the Present tab should not show the slide tree or preview inline',
)
assert.ok(
  await main.evaluate(`Boolean(document.querySelector('.chat-pane'))`),
  'the Present tab should keep the OpenCode pane',
)

const opened = await openPreviewFromMain(cdp, main)
const popup = opened.client
assert.ok(
  await popup.evaluate(`Boolean(document.querySelector('.slides'))`),
  'the preview window is missing the slide tree',
)
assert.ok(
  await popup.evaluate(`Boolean(document.querySelector('.preview'))`),
  'the preview window is missing the Present preview',
)

const initial = await popup.evaluate(`document.querySelector('.side-state')?.innerText ?? ''`)
assert.ok(initial.includes('No deck yet'), 'the preview should start without a deck')

await popup.evaluate(`document.querySelector('.side-foot .build').click()`)
await popup.waitFor(
  `document.querySelector('.panel[aria-label="Present build console"] .status')?.textContent.trim() === 'running'`,
  3_000,
  'the Present build to start',
)
await popup.waitFor(
  `document.querySelector('.panel[aria-label="Present build console"] .status')?.textContent.trim() === 'done'`,
  12_000,
  'the Present build to finish',
)
await closeConsole(popup)

const titles = await popup.evaluate(
  `[...document.querySelectorAll('.slide-item')].map((item) => item.innerText.replace(/\\s+/g, ' ').trim())`,
)
assert.ok(titles.some((title) => title.includes('Full deck')), 'Full deck entry is missing')
assert.ok(titles.some((title) => title.includes('Overview')), 'Overview slide is missing')
assert.ok(titles.some((title) => title.includes('Details')), 'Details slide is missing')
assert.ok(titles.some((title) => title.includes('Thank you')), 'Thank you slide is missing')

// Selecting a slide must not render it: the first slide has no render yet.
assert.equal(
  await popup.evaluate(`document.querySelector('iframe.deck') ? 'iframe' : 'none'`),
  'none',
  'selecting a slide rendered it automatically',
)
assert.ok(
  (await popup.evaluate(`document.querySelector('.slide-state')?.innerText ?? ''`)).includes(
    'not been rendered',
  ),
  'the not-rendered state is missing',
)

// Rendering is explicit.
await popup.clickButton('Render slide')
await popup.waitFor(
  `document.querySelector('iframe.deck')?.src.includes('title=Overview')`,
  10_000,
  'the Overview Quarto preview',
)

// Saving present.qmd must rebuild the deck through the saveEpoch hook.
const buildsBefore = await main.evaluate(`window.__NUMTAC_DEMO__.presentBuilds()`)
await main.evaluate(`(() => {
  const content = document.querySelector('.cm-content')
  if (!content) throw new Error('the editor is missing')
  content.focus()
  document.execCommand('selectAll')
  document.execCommand('insertText', false, '# Auto build title\\n\\nA sentence for the auto build.')
})()`)
await sleep(300)
await main.evaluate(`document.querySelector('.save').click()`)
await main.waitFor(
  `window.__NUMTAC_DEMO__.presentBuilds() === ${buildsBefore + 1}`,
  5_000,
  'the save-triggered rebuild to start',
)
await popup.waitFor(
  `!document.querySelector('.run-strip')`,
  12_000,
  'the save-triggered rebuild to finish',
)
const buildsAfter = await main.evaluate(`window.__NUMTAC_DEMO__.presentBuilds()`)
assert.equal(
  buildsAfter,
  buildsBefore + 1,
  'saving present.qmd did not rebuild the deck',
)
// The rebuild keeps the previous render but marks it stale; it must stay open
// and selecting another slide still must not run Quarto.
await popup.waitFor(
  `document.querySelector('.badge.stale')?.textContent.includes('render stale')`,
  5_000,
  'the stale render marker',
)
assert.ok(
  (await popup.evaluate(`document.querySelector('iframe.deck')?.src ?? ''`)).includes(
    'title=Overview',
  ),
  'the stale render should stay open',
)

await popup.evaluate(`(() => {
  const row = [...document.querySelectorAll('.slide-row')]
    .find((candidate) => candidate.innerText.includes('Details'))
  if (!row) throw new Error('Details slide is missing')
  row.querySelector('.slide-item').click()
})()`)
await sleep(250)
assert.equal(
  await popup.evaluate(`document.querySelector('iframe.deck') ? 'iframe' : 'none'`),
  'none',
  'selecting Details rendered it automatically',
)
await popup.clickButton('Render slide')
await popup.waitFor(
  `document.querySelector('iframe.deck')?.src.includes('title=Details')`,
  10_000,
  'the Details Quarto preview',
)

// Full screen must present the preview and leave again.
await popup.clickButton('Full screen')
await popup.waitFor(
  `[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Exit full screen')`,
  3_000,
  'the full screen mode',
)
await popup.clickButton('Exit full screen')
await popup.waitFor(
  `[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Full screen')`,
  3_000,
  'leaving full screen',
)

// The preview source toggle exposes the generated slide qmd.
await popup.evaluate(`(() => {
  const button = [...document.querySelectorAll('.preview .head button')]
    .find((candidate) => candidate.textContent.trim() === 'Source')
  if (!button) throw new Error('Source button is missing')
  button.click()
})()`)
await sleep(300)
const slideSource = await popup.evaluate(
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
await popup.evaluate(`(() => {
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
await popup.evaluate(`${thanksToggle}.click()`)
await popup.waitFor(
  `${thanksToggle}.getAttribute('aria-checked') === 'false'`,
  3_000,
  'the Thank you slide to be excluded',
)
assert.ok(
  (await popup.evaluate(`document.querySelector('.slide-item.full')?.innerText ?? ''`)).includes(
    '2/3',
  ),
  'the Full deck row does not show the subset',
)
await popup.evaluate(`${thanksToggle}.click()`)
await popup.waitFor(
  `${thanksToggle}.getAttribute('aria-checked') === 'true'`,
  3_000,
  'the Thank you slide to be included again',
)

// Render-Full must produce the full-deck iframe.
await popup.clickButton('Render-Full')
await popup.waitFor(
  `document.querySelector('iframe.deck')?.src.includes('/demo-present.html')`,
  12_000,
  'the full deck iframe',
)
const fullSrc = await popup.evaluate(`document.querySelector('iframe.deck')?.src ?? ''`)
assert.ok(fullSrc.includes('/demo-present.html'), `the full deck iframe did not load: ${fullSrc}`)
assert.equal(
  await popup.evaluate(`document.querySelector('.position')?.innerText ?? ''`),
  'Full deck',
  'the preview did not switch to Full deck',
)
assert.equal(
  await popup.evaluate(
    `document.querySelector('.slide-item.full .mark')?.classList.contains('latest') ?? false`,
  ),
  true,
  'the full deck is not marked current',
)
// Render-Full opens the console; close it before continuing in the preview.
await popup.waitFor(
  `document.querySelector('.panel[aria-label="Present build console"]') ? true : false`,
  5_000,
  'the Render-Full console',
)
await popup.waitFor(
  `document.querySelector('.panel[aria-label="Present build console"] .status')?.textContent.trim() === 'done'`,
  12_000,
  'the Render-Full run to finish',
)
await closeConsole(popup)

// Every slide included in the fresh full deck was rendered with it, even if
// its isolated preview predates the rebuild.
const slideMarkers = await popup.evaluate(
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
await popup.clickButton('PDF full')
await popup.waitFor(
  `(document.querySelector('.banner.ok')?.innerText ?? '').includes('PDF written')`,
  5_000,
  'the full PDF notice',
)
console.log('PDF full: exports the rendered deck')

// Selecting a slide opens its isolated preview and keeps Render slide
// available; the full deck is only the Full deck row.
await popup.evaluate(`(() => {
  const row = [...document.querySelectorAll('.slide-row')]
    .find((candidate) => candidate.innerText.includes('Details'))
  if (!row) throw new Error('Details row is missing')
  row.querySelector('.slide-item').click()
})()`)
await popup.waitFor(
  `document.querySelector('iframe.deck')?.src.includes('title=Details')`,
  5_000,
  'the isolated Details preview',
)
assert.equal(
  await popup.evaluate(`document.querySelector('.position')?.innerText ?? ''`),
  'Slide 2 of 3',
  'the preview did not switch to the Details slide',
)
assert.ok(
  await popup.evaluate(
    `[...document.querySelectorAll('button')].some((button) => button.textContent.trim() === 'Render slide')`,
  ),
  'the Render slide button is missing',
)

// The left Builder/Source tabs expose the generated qmds in the main editor.
await main.evaluate(`(() => {
  const tab = [...document.querySelectorAll('.pane-tabs .pane-tab')]
    .find((candidate) => candidate.textContent.trim() === 'Source')
  if (!tab) throw new Error('Source tab is missing')
  tab.click()
})()`)
await main.waitFor(
  `document.querySelector('.source .file-row') ? true : false`,
  5_000,
  'the Source tab file list',
)
assert.equal(
  await main.evaluate(`document.querySelectorAll('.source .outline').length > 0`),
  true,
  'the main presentation qmd has no outline',
)
const sourceFiles = await main.evaluate(
  `[...document.querySelectorAll('.source .file-row')].map((row) => row.innerText.replace(/\\s+/g, ' ').trim())`,
)
assert.ok(
  sourceFiles[0].includes('present-master.qmd'),
  `first source file is not the master: ${sourceFiles[0]}`,
)
assert.ok(
  sourceFiles.some((row) => row.toLowerCase().includes('title slide')),
  'the title slide is missing from Source',
)
assert.ok(sourceFiles.some((row) => row.includes('Details')), 'the slide qmds are missing from Source')
await main.evaluate(`(() => {
  const row = [...document.querySelectorAll('.source .file-row')]
    .find((candidate) => candidate.innerText.includes('Details'))
  if (!row) throw new Error('Details source row is missing')
  row.click()
})()`)
await sleep(250)
assert.ok(
  await main.evaluate(`document.querySelector('.source .cm-content')?.innerText.includes('Details')`),
  'selecting a slide source row did not open its qmd',
)
await main.evaluate(`(() => {
  const content = document.querySelector('.source .cm-content')
  content.focus()
  document.execCommand('selectAll')
  document.execCommand('insertText', false, '---\\nformat: revealjs\\nembed-resources: false\\n---\\n\\n## Details\\n\\nEdited in Source.')
})()`)
await sleep(200)
await main.evaluate(`document.querySelector('.source .save').click()`)
await main.waitFor(
  `(document.querySelector('.source .ok')?.innerText ?? '').includes('Saved')`,
  5_000,
  'saving the edited slide source',
)
await popup.screenshot(out)
await popup.clickButton('Close preview')

console.log('present: full ProseStage editor (format bar, outline) in the main tab')
console.log('present: slide tree + Present Preview live in the separate window')
console.log('build deck: 3 slides + Full deck entry')
console.log('selecting a slide: opens the last render, never renders')
console.log('render slide: explicit Quarto render')
console.log('rebuild: the old render is kept and marked stale')
console.log('render toggle: excludes a slide from Render-Full')
console.log('full screen: enters and leaves the preview')
console.log('source toggle: shows the slide qmd')
console.log('Render-Full: iframe loads the full deck')
console.log('slide selection: opens the isolated preview and keeps Render slide')
console.log('source tab: main qmd outline, title slide and slide qmds; edits save into the master')
console.log(`screenshot: ${out}`)
popup.close()
main.close()
