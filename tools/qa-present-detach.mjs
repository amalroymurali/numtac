// QA helper: checks the Present tab layout and the separate preview window
// (slides tree + Present Preview + console) in the demo harness.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=present" &
//   node tools/qa-present-detach.mjs /tmp/present-main.png /tmp/present-window.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import {
  cleanupPopupTargets,
  closeTarget,
  cdpBase,
  connectMain,
  listPages,
  openPreviewFromMain,
  sleep,
  waitForPopupGone,
  waitForPopupTarget,
} from './qa-present-helper.mjs'

const outMain = process.argv[2] ?? '/tmp/qa-present-main.png'
const outPopup = process.argv[3] ?? '/tmp/qa-present-window.png'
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

assert.equal(
  await main.evaluate(`document.querySelector('.present') ? 'present' : 'missing'`),
  'present',
  'the Present panel did not mount',
)
assert.ok(
  await main.evaluate(`Boolean(document.querySelector('.present .formatbar'))`),
  'the Present editor is missing',
)
assert.equal(
  await main.evaluate(`document.querySelectorAll('.present .slides, .present .preview').length`),
  0,
  'the Present tab should not keep the slide tree or preview inline',
)
assert.ok(
  await main.evaluate(`Boolean(document.querySelector('.chat-pane'))`),
  'the Present tab should keep the OpenCode pane',
)
assert.ok(
  await main.evaluate(
    `[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Preview')`,
  ),
  'the Preview button is missing from the Present tab',
)
console.log('layout: Present tab has only the editor and OpenCode, with a Preview button')

const first = await openPreviewFromMain(cdp, main)
let popup = first.client
assert.equal(
  await popup.evaluate(`getComputedStyle(document.getElementById('startup-splash')).display`),
  'none',
  'the startup splash should not appear in the preview window',
)
assert.equal(
  await popup.evaluate(`Boolean(document.querySelector('.detached-workspace .slides'))`),
  true,
  'the preview window is missing the slide tree',
)
assert.equal(
  await popup.evaluate(`Boolean(document.querySelector('.detached-workspace .preview'))`),
  true,
  'the preview window is missing the Present preview',
)
const toolbar = await popup.evaluate(
  `[...document.querySelectorAll('.preview .head button')].map((b) => b.textContent.trim())`,
)
for (const label of [
  'Console',
  'Source',
  'Render slide',
  'Full screen',
  'Rebuild',
  'Render-Full',
  'PDF slide',
  'Close preview',
]) {
  assert.ok(toolbar.includes(label), `the preview toolbar is missing ${label}: ${JSON.stringify(toolbar)}`)
}
assert.ok(
  await main.evaluate(`document.querySelector('.preview-open')?.classList.contains('active') ?? false`),
  'the main Preview button should show the window as open',
)
assert.equal(
  await main.evaluate(`document.querySelectorAll('.present .slides, .present .preview').length`),
  0,
  'opening the preview window must not duplicate the slide tree or preview in main',
)
console.log('preview window: slides tree, Present Preview toolbar and slide list footer')

// Build from the preview window opens its own console and updates the slides.
await popup.evaluate(`document.querySelector('.side-foot .build').click()`)
await popup.waitFor(
  `document.querySelector('.panel[aria-label="Present build console"] .status')?.textContent.trim() === 'running'`,
  3_000,
  'the preview console to start building',
)
await popup.waitFor(
  `document.querySelector('.panel[aria-label="Present build console"] .status')?.textContent.trim() === 'done'`,
  12_000,
  'the build in the preview console to finish',
)
await closeConsole(popup)
await popup.waitFor(
  `document.querySelectorAll('.slide-row').length === 3`,
  5_000,
  'the three slides in the preview window',
)
await popup.waitFor(
  `document.querySelector('.position')?.textContent.trim() === 'Slide 1 of 3'`,
  5_000,
  'the preview position after build',
)
assert.ok(
  (await main.evaluate(`Boolean(document.querySelector('.present .formatbar'))`)) &&
    !(await main.evaluate(`Boolean(document.querySelector('.present .slides'))`)),
  'the main Present tab should remain editor-only while the preview window builds',
)
console.log('build: Build deck and the console live in the preview window')

// Render the selected slide and check the slide tree include toggle.
await popup.clickButton('Render slide')
await popup.waitFor(
  `document.querySelector('iframe.deck')?.src.includes('title=Overview')`,
  10_000,
  'the Overview slide preview',
)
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
  (await popup.evaluate(`document.querySelector('.slide-item.full')?.innerText ?? ''`)).includes('2/3'),
  'the Full deck row does not show the subset',
)
await popup.evaluate(`${thanksToggle}.click()`)
await popup.waitFor(
  `${thanksToggle}.getAttribute('aria-checked') === 'true'`,
  3_000,
  'the Thank you slide to be included again',
)
console.log('slides: render slide and Render-Full include toggles work from the preview window')

// The </> button opens the slide source in the main window's Source tab.
await popup.evaluate(`(() => {
  const row = [...document.querySelectorAll('.slide-row')]
    .find((candidate) => candidate.innerText.includes('Details'))
  row.querySelector('.source-btn').click()
})()`)
await main.waitFor(
  `document.querySelector('.pane-tab.active')?.textContent.trim() === 'Source'`,
  5_000,
  'the main Source tab after </> in the preview window',
)
await main.waitFor(
  `document.querySelector('.source .cm-content')?.innerText.includes('Details')`,
  8_000,
  'the Details qmd in the main Source tab',
)
await main.evaluate(`document.querySelector('.pane-tab[role="tab"]')?.click()`)
await main.waitFor(
  `Boolean(document.querySelector('.present .formatbar'))`,
  5_000,
  'the main Builder tab to return',
)
console.log('slides: </> opens the slide qmd in the main window Source tab')

// Clicking Preview while already open focuses the same window (no duplicate).
await main.clickButton('Preview')
await sleep(500)
assert.equal(
  (await listPages(cdp)).filter((page) => page.url.includes('present-preview=1')).length,
  1,
  'clicking Preview again should not open a second preview window',
)
console.log('preview: clicking Preview again focuses the existing window')

// Another display resolution: the slides tree and preview fill the window.
await popup.send('Emulation.setDeviceMetricsOverride', {
  width: 1024,
  height: 640,
  deviceScaleFactor: 1,
  mobile: false,
})
await sleep(300)
const boxes = await popup.evaluate(`(() => {
  const slides = document.querySelector('.slides')?.getBoundingClientRect()
  const preview = document.querySelector('.preview')?.getBoundingClientRect()
  const frame = document.querySelector('iframe.deck')?.getBoundingClientRect()
  return {
    slides: slides ? { width: slides.width, height: slides.height } : null,
    preview: preview ? { width: preview.width, height: preview.height } : null,
    frame: frame ? { width: frame.width, height: frame.height } : null,
  }
})()`)
assert.ok(
  boxes.slides && boxes.slides.width > 170 && boxes.slides.height > 500,
  `the slide tree did not fill the preview window: ${JSON.stringify(boxes)}`,
)
assert.ok(
  boxes.preview && boxes.preview.width > 700 && boxes.preview.height > 500,
  `the preview did not fill the preview window: ${JSON.stringify(boxes)}`,
)
assert.ok(
  boxes.frame && boxes.frame.width > 600 && boxes.frame.height > 300,
  `the slide iframe did not scale to the window: ${JSON.stringify(boxes)}`,
)
await popup.screenshot(outPopup)
console.log('resolution: the preview window lays out at another display size')

// Closing the preview window leaves the editor and OpenCode in main.
await popup.clickButton('Close preview')
assert.equal(await waitForPopupGone(cdp), true, 'Close preview did not close the window')
await main.waitFor(
  `document.querySelector('.preview-open')?.classList.contains('active') ? false : true`,
  5_000,
  'the Preview button to leave its active state',
)
assert.ok(
  await main.evaluate(`Boolean(document.querySelector('.present .formatbar'))`),
  'the main editor should remain after closing the preview window',
)
assert.ok(
  await main.evaluate(`Boolean(document.querySelector('.chat-pane'))`),
  'the OpenCode pane should remain after closing the preview window',
)
popup.close()
console.log('close: closing the preview window leaves the editor and OpenCode in main')

// Reopening restores the slides tree and preview state.
const second = await openPreviewFromMain(cdp, main)
popup = second.client
await popup.waitFor(
  `document.querySelectorAll('.slide-row').length === 3`,
  5_000,
  'the deck in the reopened preview window',
)
await popup.waitFor(
  `document.querySelector('iframe.deck')?.src.includes('title=Overview')`,
  8_000,
  'the rendered Overview preview in the reopened window',
)
console.log('reopen: the preview window returns with the current deck state')

// Simulate closing the window from its title bar; main must notice.
popup.close()
await closeTarget(cdp, second.page.id)
assert.equal(await waitForPopupGone(cdp), true, 'the preview window target is still open')
await main.waitFor(
  `document.querySelector('.preview-open')?.classList.contains('active') ? false : true`,
  5_000,
  'the Preview button to clear after the window is closed externally',
)
assert.equal(await waitForPopupGone(cdp), true, 'the preview window target is still open')
console.log('close: closing the preview window externally clears the Preview button')

// The Present console shortcut opens the preview window with its console.
await main.evaluate(
  `(() => {
    window.dispatchEvent(new KeyboardEvent('keydown', {
      key: 'P',
      code: 'KeyP',
      metaKey: true,
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    }))
  })()`,
  true,
)
const third = await waitForPopupTarget(cdp)
popup = third.client
await popup.waitFor(
  `document.querySelector('.panel[aria-label="Present build console"]') ? true : false`,
  5_000,
  'the console from the Present console shortcut',
)
await closeConsole(popup)
await popup.clickButton('Close preview')
assert.equal(await waitForPopupGone(cdp), true, 'the preview window did not close')
popup.close()
console.log('shortcut: Open Present build console opens the preview window with its console')

// Leaving the Present stage closes the preview window.
const fourth = await openPreviewFromMain(cdp, main)
await main.waitFor(
  `document.querySelector('[data-stage="instruct"]') ? true : false`,
  3_000,
  'the Instructions tab',
)
await main.evaluate(`document.querySelector('[data-stage="instruct"]').click()`)
assert.equal(await waitForPopupGone(cdp), true, 'leaving Present did not close the preview window')
fourth.client.close()
console.log('leave: switching away from Present closes the preview window')

await main.evaluate(`document.querySelector('[data-stage="present"]').click()`)
await main.waitFor(
  `document.querySelector('.present .preview-open') ? true : false`,
  5_000,
  'the Present tab to return',
)
await sleep(300)
await main.screenshot(outMain)
console.log(`screenshots: ${outMain}, ${outPopup}`)
main.close()
