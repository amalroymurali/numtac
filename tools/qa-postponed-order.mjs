// QA helper: a decision has a time only once it is decided, and a postponed
// decision leaves the timeline for a Backlog section at the bottom. Signing or
// rejecting it stamps a decision time and puts it back in Decisions.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=decisions" &
//   node tools/qa-postponed-order.mjs /tmp/postponed.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'postponed.png'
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
const waitFor = async (expression, timeout, label) => {
  const deadline = Date.now() + timeout
  while (Date.now() < deadline) {
    if (await evaluate(expression)) return
    await sleep(100)
  }
  throw new Error(`timed out waiting for ${label}`)
}

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=decisions`,
})
await sleep(2500)
await waitFor(
  `[...document.querySelectorAll('.group')].some((s) => (s.querySelector('h4')?.textContent ?? '').trim().toLowerCase() === 'decisions')`,
  5_000,
  'the decisions table',
)

// Page-side helpers: find a group by its heading and a row by its id.
await evaluate(`(() => {
  window.__qa = {
    section(title) {
      return [...document.querySelectorAll('.group')]
        .find((s) => (s.querySelector('h4')?.textContent ?? '').trim().toLowerCase() === title.toLowerCase()) ?? null
    },
    ids(title) {
      const section = this.section(title)
      if (!section) return []
      return [...section.querySelectorAll('tbody tr[data-decision]')].map((row) => row.dataset.decision)
    },
    inSection(title, id) {
      return this.ids(title).includes(id)
    },
    row(id) {
      return document.querySelector('tr[data-decision="' + id + '"]')
    },
    time(id) {
      const row = this.row(id)
      return row ? row.children[0].innerText.trim() : null
    },
    status(id) {
      const row = this.row(id)
      return row ? (row.querySelector('.status')?.innerText.trim() ?? null) : null
    },
    click(id, label) {
      const row = this.row(id)
      if (!row) return false
      const button = [...row.querySelectorAll('button')].find((b) => b.innerText.trim() === label)
      if (!button) return false
      button.click()
      return true
    },
    columnHeaders() {
      return [...document.querySelectorAll('.group thead th')].map((th) => th.innerText.trim())
    },
  }
})()`)

// 0. The table shows only what a scientist reads, and no Backlog while empty.
assert.deepEqual(
  await evaluate(`window.__qa.columnHeaders().slice(0, 5)`),
  ['Decision time', 'What', 'Status', 'Exec', 'Actions'],
  'the table still shows internal columns',
)
assert.equal(
  await evaluate(`window.__qa.section('Backlog')`),
  null,
  'an empty Backlog section is shown',
)

// 1. The proposal has no decision time and waits at the end of Decisions.
const decisionIds = await evaluate(`window.__qa.ids('Decisions')`)
assert.equal(decisionIds.at(-1), '7d1f0c4a', 'the undecided proposal is not last')
assert.equal(await evaluate(`window.__qa.status('7d1f0c4a')`), 'PROPOSED')
assert.equal(await evaluate(`window.__qa.time('7d1f0c4a')`), '—', 'a proposal shows a time')
console.log('backlog: a proposal has no decision time and waits at the end')

// 2. Postponing moves the row out of Decisions into the Backlog, with no time.
await evaluate(`window.__qa.click('e5c82b5e-43fc-463e-9e48-882cf8a6f69f', 'Postpone')`)
await waitFor(`window.__qa.inSection('Backlog', 'e5c82b5e-43fc-463e-9e48-882cf8a6f69f')`, 5_000, 'the Backlog entry')
assert.equal(
  await evaluate(`window.__qa.inSection('Decisions', 'e5c82b5e-43fc-463e-9e48-882cf8a6f69f')`),
  false,
  'a postponed decision is still in Decisions',
)
assert.equal(await evaluate(`window.__qa.time('e5c82b5e-43fc-463e-9e48-882cf8a6f69f')`), '—', 'a postponed row kept its time')
console.log('backlog: postponing moves the decision to the Backlog with no time')

// 3. Signing it takes it out of the Backlog and stamps a decision time.
await evaluate(`window.__qa.click('e5c82b5e-43fc-463e-9e48-882cf8a6f69f', 'Sign')`)
await waitFor(`window.__qa.inSection('Decisions', 'e5c82b5e-43fc-463e-9e48-882cf8a6f69f')`, 5_000, 'the signed row back')
assert.equal(
  await evaluate(`window.__qa.inSection('Backlog', 'e5c82b5e-43fc-463e-9e48-882cf8a6f69f')`),
  false,
  'a signed decision is still in the Backlog',
)
assert.match(
  await evaluate(`window.__qa.time('e5c82b5e-43fc-463e-9e48-882cf8a6f69f')`),
  /^\d{4}-\d{2}-\d{2}T/,
  'signing did not stamp a decision time',
)
console.log('backlog: signing returns the decision with a fresh time')

// 4. The proposal can go to the Backlog too, and Reject brings it back.
await evaluate(`window.__qa.click('7d1f0c4a', 'Postpone')`)
await waitFor(`window.__qa.inSection('Backlog', '7d1f0c4a')`, 5_000, 'the postponed proposal')
assert.equal(await evaluate(`window.__qa.time('7d1f0c4a')`), '—')
await evaluate(`window.__qa.click('7d1f0c4a', 'Reject')`)
await waitFor(`window.__qa.inSection('Decisions', '7d1f0c4a')`, 5_000, 'the rejected row')
assert.match(
  await evaluate(`window.__qa.time('7d1f0c4a')`),
  /^\d{4}-\d{2}-\d{2}T/,
  'rejecting did not stamp a time',
)
console.log('backlog: rejecting returns the decision with a time')

const { data } = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(data, 'base64'))
console.log(`screenshot: ${out}`)
socket.close()
