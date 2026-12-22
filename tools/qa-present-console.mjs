// QA helper: checks the live Present build console inside the preview window
// in the demo harness.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=present" &
//   node tools/qa-present-console.mjs /tmp/present-console.png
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

const out = process.argv[2] ?? '/tmp/qa-present-console.png'
const base = process.env.QA_BASE ?? 'http://localhost:1420'
const cdp = cdpBase()

await cleanupPopupTargets(cdp)
const main = await connectMain(cdp, base)

assert.equal(
  await main.evaluate(`document.querySelector('.present') ? 'present' : 'missing'`),
  'present',
  'the Present panel did not mount',
)

const opened = await openPreviewFromMain(cdp, main)
const popup = opened.client

const panel = `document.querySelector('.panel[aria-label="Present build console"]')`
const status = `document.querySelector('.panel[aria-label="Present build console"] .status')?.textContent.trim()`
const click = (label) => `(() => {
  const button = [...document.querySelectorAll('button')]
    .find((candidate) => candidate.textContent.trim() === ${JSON.stringify(label)})
  if (!button) throw new Error('button not found: ' + ${JSON.stringify(label)})
  button.click()
})()`
const closeConsole = async () => {
  await popup.evaluate(`(() => {
    const panel = ${panel}
    if (!panel) return
    const close = [...panel.querySelectorAll('button')]
      .find((candidate) => candidate.textContent.trim() === 'Close')
    close?.click()
  })()`)
  await sleep(200)
}

// Build: clicking Build deck inside the preview window opens its console and
// streams phases, reasoning and tool calls; the main Present tab keeps its
// activity spinner.
await popup.evaluate(`document.querySelector('.side-foot .build').click()`)
await popup.waitFor(`${panel} ? true : false`, 3_000, 'the build console to open')
assert.equal(await popup.evaluate(status), 'running', 'the run did not start')
const presentTabSpinner = `document.querySelector('.tabs button[aria-label^="Present"] .spinner')`
await main.waitFor(
  `${presentTabSpinner} ? true : false`,
  3_000,
  'the Present tab spinner',
)
await popup.waitFor(`${status} === 'done'`, 12_000, 'the build to finish')
await main.waitFor(
  `!(${presentTabSpinner} ? true : false)`,
  3_000,
  'the Present tab spinner to clear',
)

const labels = await popup.evaluate(
  `[...document.querySelectorAll('.event .event-label')].map((node) => node.textContent.trim())`,
)
assert.ok(labels.includes('Reading present.qmd'), 'the reading phase is missing')
assert.ok(labels.includes('Calling skill'), 'the skill tool call is missing')
assert.ok(labels.includes('Deck ready'), 'the deck-ready status is missing')

const reasoning = await popup.evaluate(
  `document.querySelector('.reasoning')?.textContent ?? ''`,
)
assert.ok(reasoning.includes('reveal.js'), 'the model reasoning did not stream')

const turns = await popup.evaluate(
  `[...document.querySelectorAll('.turn')].map((node) => node.innerText.replace(/\\s+/g, ' ').trim())`,
)
assert.ok(
  turns.some((turn) => turn.includes('Deck built: 3 slide(s).')),
  'the build turn is missing',
)

const slides = await popup.evaluate(
  `[...document.querySelectorAll('.slide-item')].map((node) => node.innerText.replace(/\\s+/g, ' ').trim())`,
)
assert.ok(slides.some((slide) => slide.includes('Overview')), 'the Overview slide is missing')
assert.ok(slides.some((slide) => slide.includes('Details')), 'the Details slide is missing')
assert.ok(slides.some((slide) => slide.includes('Thank you')), 'the Thank you slide is missing')

// Stop: a running build can be cancelled.
await popup.evaluate(click('Rebuild deck'))
await popup.waitFor(`${status} === 'running'`, 3_000, 'the rebuild to start')
await popup.evaluate(click('Stop'))
await popup.waitFor(`${status} === 'cancelled'`, 5_000, 'the run to cancel')
assert.ok(
  await popup.evaluate(
    `[...document.querySelectorAll('.event .event-label')].some((node) => node.textContent.includes('Cancelled'))`,
  ),
  'the cancel event is missing',
)

// Chat: the same session answers and can update the deck.
await popup.evaluate(click('Rebuild deck'))
await popup.waitFor(`${status} === 'done'`, 12_000, 'the rebuild to finish')
await popup.evaluate(`(() => {
  const textarea = document.querySelector('#present-message')
  if (!textarea) throw new Error('the console composer is missing')
  const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
  setter.call(textarea, 'Make the first slide shorter and move the plot to its own slide.')
  textarea.dispatchEvent(new Event('input', { bubbles: true }))
})()`)
await sleep(200)
await popup.evaluate(click('Send'))
await popup.waitFor(`${status} === 'running'`, 3_000, 'the chat to start')
await popup.waitFor(`${status} === 'done'`, 12_000, 'the chat to finish')
const chatTurns = await popup.evaluate(
  `[...document.querySelectorAll('.turn')].map((node) => node.innerText.replace(/\\s+/g, ' ').trim())`,
)
assert.ok(
  chatTurns.some((turn) => turn.startsWith('YOU Make the first slide shorter')),
  'the user chat turn is missing',
)
assert.ok(
  chatTurns.some((turn) => turn.includes('Deck updated from the refinement.')),
  'the assistant chat turn is missing',
)
const revised = await popup.evaluate(
  `[...document.querySelectorAll('.slide-item')].map((node) => node.innerText.replace(/\\s+/g, ' ').trim())`,
)
assert.ok(
  revised.some((slide) => slide.includes('Overview (revised)')),
  'the chat did not update the deck',
)

// Render-Full: the master check and Quarto phases stream too.
//
// A conversation scrolled up must stay where the scientist put it: the new
// events and the final turn must not yank the thread back to the bottom.
const threadList = `document.querySelector('.thread-list')`
await popup.evaluate(`(() => {
  const list = ${threadList}
  if (!list) throw new Error('the conversation list is missing')
  list.style.height = '60px'
  list.style.flex = 'none'
  list.scrollTop = 0
})()`)
await sleep(250)
assert.equal(
  await popup.evaluate(`${threadList}.scrollTop`),
  0,
  'the conversation did not scroll to the top',
)
assert.ok(
  await popup.evaluate(`${threadList}.scrollHeight > ${threadList}.clientHeight`),
  'the conversation list is not scrollable',
)

await popup.evaluate(click('Render full'))
await popup.waitFor(`${status} === 'running'`, 3_000, 'the render to start')
await popup.waitFor(
  `[...document.querySelectorAll('.event .event-label')].some((node) => node.textContent.includes('Rendering with Quarto'))`,
  6_000,
  'the Quarto phase',
)
const keptScroll = await popup.evaluate(`${threadList}.scrollTop`)
assert.ok(
  keptScroll < 8,
  `the conversation jumped to the bottom while streaming: scrollTop=${keptScroll}`,
)
await popup.waitFor(`${status} === 'done'`, 12_000, 'the render to finish')
assert.ok(
  await popup.evaluate(
    `[...document.querySelectorAll('.turn')].some((node) => node.innerText.includes('Full Reveal.js deck rendered.'))`,
  ),
  'the full-deck turn is missing',
)
await popup.evaluate(`(() => {
  const list = ${threadList}
  list.style.height = ''
  list.style.flex = ''
})()`)

await popup.screenshot(out)

// Closing the console leaves the preview usable.
await closeConsole()
assert.equal(await popup.evaluate(`${panel} ? 'open' : 'closed'`), 'closed', 'the console did not close')
assert.equal(
  await popup.evaluate(`document.querySelector('.position')?.innerText ?? ''`),
  'Full deck',
  'the preview did not switch to the full deck',
)

console.log('console: opens in the preview window and streams phases, reasoning and tool calls')
console.log('stop: cancels a running build')
console.log('chat: keeps the session, answers and updates the deck')
console.log('render full: streams the master check and Quarto phases')
console.log(`screenshot: ${out}`)
popup.close()
main.close()
