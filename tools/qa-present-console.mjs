// QA helper: checks the live Present build console in the demo harness.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=present" &
//   node tools/qa-present-console.mjs /tmp/present-console.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-present-console.png'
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

async function waitFor(expression, timeout = 10_000, label = expression) {
  const started = Date.now()
  while (Date.now() - started < timeout) {
    if (await evaluate(expression)) return
    await sleep(150)
  }
  throw new Error(`timed out waiting for ${label}`)
}

const panel = `document.querySelector('.panel[aria-label="Present build console"]')`
const status = `document.querySelector('.status')?.textContent.trim()`
const click = (label) => `(() => {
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

// Build: the console opens and streams phases, reasoning and tool calls.
await evaluate(`document.querySelector('.side-foot .build').click()`)
await waitFor(`${panel} ? true : false`, 2_000, 'the build console to open')
assert.equal(await evaluate(status), 'running', 'the run did not start')
const presentTabSpinner = `document.querySelector('.tabs button[aria-label^="Present"] .spinner')`
await waitFor(
  `${presentTabSpinner} ? true : false`,
  2_000,
  'the Present tab spinner',
)
await waitFor(`(${status}) === 'done'`, 10_000, 'the build to finish')
await waitFor(
  `!(${presentTabSpinner} ? true : false)`,
  3_000,
  'the Present tab spinner to clear',
)

const labels = await evaluate(
  `[...document.querySelectorAll('.event .event-label')].map((node) => node.textContent.trim())`,
)
assert.ok(labels.includes('Reading present.qmd'), 'the reading phase is missing')
assert.ok(labels.includes('Calling skill'), 'the skill tool call is missing')
assert.ok(labels.includes('Deck ready'), 'the deck-ready status is missing')

const reasoning = await evaluate(
  `document.querySelector('.reasoning')?.textContent ?? ''`,
)
assert.ok(reasoning.includes('reveal.js'), 'the model reasoning did not stream')

const turns = await evaluate(
  `[...document.querySelectorAll('.turn')].map((node) => node.innerText.replace(/\\s+/g, ' ').trim())`,
)
assert.ok(
  turns.some((turn) => turn.includes('Deck built: 3 slide(s).')),
  'the build turn is missing',
)

const slides = await evaluate(
  `[...document.querySelectorAll('.slide-item')].map((node) => node.innerText.replace(/\\s+/g, ' ').trim())`,
)
assert.ok(slides.some((slide) => slide.includes('Overview')), 'the Overview slide is missing')
assert.ok(slides.some((slide) => slide.includes('Details')), 'the Details slide is missing')
assert.ok(slides.some((slide) => slide.includes('Thank you')), 'the Thank you slide is missing')

// Stop: a running build can be cancelled.
await evaluate(click('Rebuild deck'))
await waitFor(`(${status}) === 'running'`, 3_000, 'the rebuild to start')
await evaluate(click('Stop'))
await waitFor(`(${status}) === 'cancelled'`, 5_000, 'the run to cancel')
assert.ok(
  (await evaluate(
    `[...document.querySelectorAll('.event .event-label')].some((node) => node.textContent.includes('Cancelled'))`,
  )),
  'the cancel event is missing',
)

// Chat: the same session answers and can update the deck.
await evaluate(click('Rebuild deck'))
await waitFor(`(${status}) === 'done'`, 10_000, 'the rebuild to finish')
await evaluate(`(() => {
  const textarea = document.querySelector('#present-message')
  if (!textarea) throw new Error('the console composer is missing')
  const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
  setter.call(textarea, 'Make the first slide shorter and move the plot to its own slide.')
  textarea.dispatchEvent(new Event('input', { bubbles: true }))
})()`)
await sleep(200)
await evaluate(click('Send'))
await waitFor(`(${status}) === 'running'`, 3_000, 'the chat to start')
await waitFor(`(${status}) === 'done'`, 10_000, 'the chat to finish')
const chatTurns = await evaluate(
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
const revised = await evaluate(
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
await evaluate(`(() => {
  const list = ${threadList}
  if (!list) throw new Error('the conversation list is missing')
  list.style.height = '60px'
  list.style.flex = 'none'
  list.scrollTop = 0
})()`)
await sleep(250)
assert.equal(
  await evaluate(`${threadList}.scrollTop`),
  0,
  'the conversation did not scroll to the top',
)
assert.ok(
  await evaluate(`${threadList}.scrollHeight > ${threadList}.clientHeight`),
  'the conversation list is not scrollable',
)

await evaluate(click('Render full'))
await waitFor(`(${status}) === 'running'`, 3_000, 'the render to start')
await waitFor(
  `[...document.querySelectorAll('.event .event-label')].some((node) => node.textContent.includes('Rendering with Quarto'))`,
  6_000,
  'the Quarto phase',
)
const keptScroll = await evaluate(`${threadList}.scrollTop`)
assert.ok(
  keptScroll < 8,
  `the conversation jumped to the bottom while streaming: scrollTop=${keptScroll}`,
)
await waitFor(`(${status}) === 'done'`, 10_000, 'the render to finish')
assert.ok(
  (await evaluate(
    `[...document.querySelectorAll('.turn')].some((node) => node.innerText.includes('Full Reveal.js deck rendered.'))`,
  )),
  'the full-deck turn is missing',
)
await evaluate(`(() => {
  const list = ${threadList}
  list.style.height = ''
  list.style.flex = ''
})()`)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))

// Closing the console leaves the preview usable.
await evaluate(click('Close'))
await sleep(300)
assert.equal(await evaluate(`${panel} ? 'open' : 'closed'`), 'closed', 'the console did not close')
assert.equal(
  await evaluate(`document.querySelector('.position')?.innerText ?? ''`),
  'Full deck',
  'the preview did not switch to the full deck',
)

console.log('console: opens on Build, streams phases, reasoning and tool calls')
console.log('stop: cancels a running build')
console.log('chat: keeps the session, answers and updates the deck')
console.log('render full: streams the master check and Quarto phases')
console.log(`screenshot: ${out}`)
socket.close()
