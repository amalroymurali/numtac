// QA helper: checks that an unsigned proposal can be deleted and a signed
// decision cannot. Dev tooling only; not part of the app.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=decisions" &
//   node tools/qa-decisions-delete.mjs /tmp/decisions-delete.png

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-decisions-delete.png'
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

const row = (text) =>
  `[...document.querySelectorAll('tbody tr')].find((tr) => tr.innerText.includes(${JSON.stringify(text)}))`

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=decisions`,
})
await sleep(2500)

const proposed = row('Run the Re_tau = 180 baseline')
const signed = row('Increase the domain length')

await waitFor(`Boolean(${proposed})`, 5_000, 'the unsigned proposal row')
await waitFor(`Boolean(${signed})`, 5_000, 'the signed decision row')

assert.ok(
  await evaluate(`Boolean(${proposed}.querySelector('button.delete'))`),
  'the unsigned proposal has no Delete button',
)
assert.equal(
  await evaluate(`${signed}.querySelector('button.delete') ? 'delete' : 'none'`),
  'none',
  'a signed decision offered a Delete button',
)

// First click arms the confirmation; the row must not disappear yet.
await evaluate(`${proposed}.querySelector('button.delete').click()`)
await waitFor(
  `${proposed}.querySelector('button.delete')?.textContent.trim() === 'Confirm'`,
  3_000,
  'the delete confirmation',
)
assert.ok(await evaluate(`Boolean(${proposed})`), 'the row disappeared on the first click')

// Second click deletes the proposal and reloads the log.
await evaluate(`${proposed}.querySelector('button.delete').click()`)
await waitFor(
  `![...document.querySelectorAll('tbody tr')].some((tr) => tr.innerText.includes('Run the Re_tau = 180 baseline'))`,
  5_000,
  'the unsigned proposal to disappear',
)
await waitFor(
  `document.querySelector('.banner.ok')?.textContent.includes('Deleted unsigned proposal')`,
  3_000,
  'the deletion notice',
)
assert.ok(
  await evaluate(`Boolean(${signed})`),
  'the signed decision disappeared with the proposal',
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))

console.log('delete: an unsigned proposal needs a confirmation and is removed')
console.log('guard: a signed decision offers no Delete button')
console.log(`screenshot: ${out}`)
socket.close()
