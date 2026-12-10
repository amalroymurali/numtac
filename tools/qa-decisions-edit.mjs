// QA helper: a decision can be edited until it is executed. Editing a signed
// decision clears its signature and returns it to PROPOSED, so it must be
// signed again; an executed decision offers no Edit button at all.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=decisions" &
//   node tools/qa-decisions-edit.mjs /tmp/decisions-edit.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'decisions-edit.png'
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
  if (result.exceptionDetails) throw new Error(result.exceptionDetails.text ?? 'evaluation failed')
  return result.result?.value
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
async function waitFor(expression, timeout = 10_000, label = expression) {
  const deadline = Date.now() + timeout
  while (Date.now() < deadline) {
    if (await evaluate(expression)) return
    await sleep(100)
  }
  throw new Error(`timed out waiting for ${label}`)
}

const row = (id) => `document.querySelector('[data-decision="${id}"]')`

async function editRow(id, action) {
  await evaluate(`${row(id)}.querySelector('button.edit').click()`)
  await waitFor(`Boolean(document.querySelector('.dialog'))`, 3_000, 'the editor popup')
  await evaluate(`(() => {
    const input = document.querySelector('.dialog input[type="text"]')
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
    setter.call(input, ${JSON.stringify(action)})
    input.dispatchEvent(new Event('input', { bubbles: true }))
  })()`)
  await sleep(200)
  await evaluate(`document.querySelector('.dialog footer .primary')?.click()`)
  await waitFor(`!document.querySelector('.dialog')`, 5_000, 'the editor popup to close')
  await sleep(400)
}

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', { url: `${base}/demo.html?chapter=chapter-01&stage=decisions` })
await sleep(2500)

// An unsigned proposal: editing keeps it a proposal.
await editRow('7d1f0c4a', 'Run the Re_tau = 180 baseline on the M3 mesh')
assert.equal(
  await evaluate(`${row('7d1f0c4a')}.querySelector('td.entry').innerText.trim()`),
  'Run the Re_tau = 180 baseline on the M3 mesh',
  'the proposal text was not replaced',
)
assert.equal(
  await evaluate(`${row('7d1f0c4a')}.querySelector('.status').innerText.trim()`),
  'PROPOSED',
  'editing a proposal changed its status',
)

// A signed decision: editing clears the signature and needs a new one.
const signedBefore = await evaluate(`${row('c2b8e510')}.querySelector('.status').innerText.trim()`)
assert.equal(signedBefore, 'SIGNED', 'the signed fixture is missing')
await editRow('c2b8e510', 'Increase the domain length to 10 pi and rerun')
assert.equal(
  await evaluate(`${row('c2b8e510')}.querySelector('.status').innerText.trim()`),
  'PROPOSED',
  'editing a signed decision did not return it to PROPOSED',
)
assert.equal(
  await evaluate(`${row('c2b8e510')}.querySelectorAll('td')[5].innerText.trim()`),
  '—',
  'the signature cell still shows a signature',
)
assert.match(
  await evaluate(`document.body.innerText`),
  /signature was cleared; sign it again/,
  'the scientist was not told to sign again',
)

// The list shows What; Why appears only when the row is opened.
await evaluate(`${row('7d1f0c4a')}.querySelector('button.what').click()`)
await waitFor(`Boolean(document.querySelector('.log-dialog.viewer'))`, 3_000, 'the viewer popup')
const viewed = await evaluate(`document.querySelector('.log-dialog.viewer .viewer-body')?.innerText ?? ''`)
assert.match(viewed, /What/, 'the viewer has no What section')
assert.match(viewed, /cheapest one that resolves the buffer layer/, 'the viewer lost the Why text')
await evaluate(`document.querySelector('.log-dialog.viewer header .ghost')?.click()`)
await sleep(300)

// A rejected decision is still a draft: it can be rewritten and proposed again.
await evaluate(`${row('7d1f0c4a')}.querySelector('button[title^="Reject"]')?.click() ?? null`)
await sleep(700)
assert.equal(
  await evaluate(`${row('7d1f0c4a')}.querySelector('.status').innerText.trim()`),
  'REJECTED',
  'the fixture row did not reject',
)
await editRow('7d1f0c4a', 'Run the Re_tau = 180 baseline on the M4 mesh')
assert.equal(
  await evaluate(`${row('7d1f0c4a')}.querySelector('.status').innerText.trim()`),
  'PROPOSED',
  'editing a rejected decision did not return it to PROPOSED',
)

// The editor popup keeps what is typed into What and Why, and the viewer
// shows the Why. New decisions are drafted in the ScratchPad now, so this
// exercises the same dialog through Edit.
const what = 'Distinct what line for the QA'
const why = 'Because the QA needs a why that only the viewer shows.'
await evaluate(`${row('7d1f0c4a')}.querySelector('button.edit')?.click()`)
await waitFor(`Boolean(document.querySelector('.dialog'))`, 3_000, 'the editor popup')
await evaluate(`(() => {
  const el = document.querySelector('.dialog input[type="text"]')
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
  setter.call(el, '')
  el.dispatchEvent(new Event('input', { bubbles: true }))
})()`)
await evaluate(`document.querySelector('.dialog input[type="text"]')?.focus()`)
await send('Input.insertText', { text: what })
await evaluate(`document.querySelector('.dialog .cm-content')?.focus()`)
await send('Input.insertText', { text: why })
await sleep(300)
assert.equal(
  await evaluate(`document.querySelector('.dialog input[type="text"]')?.value`),
  what,
  'the What field did not keep what was typed',
)
assert.match(
  await evaluate(`document.querySelector('.dialog .cm-content')?.innerText ?? ''`),
  /only the viewer shows/,
  'the Why editor did not keep what was typed',
)
await evaluate(`document.querySelector('.dialog footer .primary')?.click()`)
await waitFor(`!document.querySelector('.dialog')`, 5_000, 'the editor popup to close')
await waitFor(`${row('7d1f0c4a')}?.innerText.includes('Distinct what line')`, 5_000, 'the edited row')
await evaluate(`${row('7d1f0c4a')}.querySelector('button.what').click()`)
await waitFor(`Boolean(document.querySelector('.log-dialog.viewer'))`, 3_000, 'the viewer')
assert.match(
  await evaluate(`document.querySelector('.log-dialog.viewer .viewer-body')?.innerText ?? ''`),
  /only the viewer shows/,
  'the viewer does not show the Why that was typed',
)
await evaluate(`document.querySelector('.log-dialog.viewer header .ghost')?.click()`)
await sleep(300)

// Executed decisions are locked: no Edit button.
assert.equal(
  await evaluate(`(() => {
    const rows = [...document.querySelectorAll('tbody tr[data-decision]')]
    const executed = rows.find((tr) => tr.querySelector('.executed'))
    return executed ? Boolean(executed.querySelector('button.edit')) : 'none'
  })()`),
  false,
  'an executed decision still offers Edit',
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))

console.log('edit: an unsigned proposal is replaced in place and stays PROPOSED')
console.log('edit: a signed decision loses its signature and must be signed again')
console.log('view: the list shows What, the viewer shows Why')
console.log('draft: typing into What and Why works, and both survive into the block')
console.log('edit: a rejected decision can be rewritten and proposed again')
console.log('edit: an executed decision offers no Edit button')
console.log(`screenshot: ${out}`)
socket.close()
