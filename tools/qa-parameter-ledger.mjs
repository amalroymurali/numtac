// QA helper: the parameter ledger — the value in force, the pending opinions,
// the history behind each value, the links between histories and the "as of"
// state.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=decisions" &
//   node tools/qa-parameter-ledger.mjs /tmp/ledger.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'ledger.png'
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

const row = (name) => `document.querySelector('[data-parameter="${name}"]')`
const valueOf = (name) => `${row(name)}?.querySelector('.value')?.innerText.trim() ?? null`
const statusOf = (name) => `${row(name)}?.querySelector('.status')?.innerText.trim() ?? null`

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=decisions`,
})
await sleep(2500)

await evaluate(`document.querySelector('.graph-toggle button[data-mode="ledger"]')?.click()`)
await waitFor(`Boolean(${row('mesh.dx')})`, 5_000, 'the parameter ledger')

// 1. The value in force is the latest settled one, grouped by category.
assert.equal(await evaluate(valueOf('mesh.dx')), '1.0 mm', 'the wrong value is in force')
assert.equal(await evaluate(statusOf('mesh.dx')), 'SIGNED')
const groups = await evaluate(
  `[...document.querySelectorAll('.ledger .category')].map((node) => node.innerText.trim())`,
)
assert.ok(groups.map((name) => name.toLowerCase()).includes('mesh'), 'the mesh category is missing')
assert.ok(groups.map((name) => name.toLowerCase()).includes('domain'), 'the domain category is missing')
console.log('ledger: grouped parameters show the value in force')

// 2. The history is behind a click, newest first.
await evaluate(`${row('mesh.dx')}.querySelector('.row')?.click()`)
await waitFor(`Boolean(${row('mesh.dx')}.querySelector('.hist'))`, 3_000, 'the history')
const history = await evaluate(
  `[...${row('mesh.dx')}.querySelectorAll('.hist')].map((node) => ({
    value: node.querySelector('.hvalue')?.innerText.trim(),
    status: node.querySelector('.hstatus')?.innerText.trim(),
    when: node.querySelector('.hwhen')?.innerText.trim(),
    link: node.querySelector('.hlink')?.innerText.trim() ?? null,
  }))`,
)
assert.deepEqual(
  history.map((entry) => entry.value),
  ['1.0 mm', '1.6 mm', '3.2 mm'],
  'the history is not newest first',
)
assert.equal(history[0].status, 'SIGNED')
assert.match(history[0].when, /\d{2} \w{3} \d{2}:\d{2}/, 'the decision time is not readable')
assert.equal(history[1].link, 'changed with domain.length', 'the link to the co-changed value is missing')
console.log('ledger: the history is reverse-chronological with readable times and links')

// 2b. The index agent is explicit, and its reading is marked and linked.
assert.equal(
  await evaluate(`Boolean(${row('recording.fwh_period')})`),
  false,
  'a block with no recorded values is already in the ledger',
)
await evaluate(
  `[...document.querySelectorAll('.index-bar button')].find((b) => /Index with the agent/.test(b.innerText))?.click()`,
)
await waitFor(`Boolean(${row('recording.fwh_period')})`, 5_000, 'the inferred parameter')
assert.equal(
  await evaluate(valueOf('recording.fwh_period')),
  '~16',
  'the inferred value is not shown with its mark',
)
assert.ok(
  await evaluate(
    `${row('recording.fwh_period')}?.querySelector('.value')?.classList.contains('inferred')`,
  ),
  'an inferred value is not marked',
)
await evaluate(`${row('recording.fwh_period')}.querySelector('.row')?.click()`)
await waitFor(
  `Boolean(${row('recording.fwh_period')}.querySelector('.hist'))`,
  3_000,
  'the inferred history',
)
assert.match(
  await evaluate(`${row('recording.fwh_period')}.querySelector('.hdep')?.innerText ?? ''`),
  /depends on mesh\.dx/,
  'the inferred dependency is missing',
)
await evaluate(`${row('recording.fwh_period')}.querySelector('.row')?.click()`)
assert.match(
  await evaluate(`document.querySelector('.index-bar .index-done')?.innerText ?? ''`),
  /current/,
  'the index does not say its reading is current',
)
console.log('ledger: the index agent fills unindexed blocks and marks its reading')

// 3. Hovering a parameter highlights what changed with it.
await evaluate(`${row('domain.length')}.querySelector('.row')?.dispatchEvent(new MouseEvent('mouseenter', { bubbles: false }))`)
await sleep(150)
assert.ok(
  await evaluate(`${row('mesh.dx')}?.classList.contains('linked')`),
  'the co-changed parameter is not highlighted',
)
assert.ok(
  await evaluate(`${row('inlet.profile')}?.classList.contains('dimmed')`),
  'an unrelated parameter is not dimmed',
)
await evaluate(`${row('domain.length')}.querySelector('.row')?.dispatchEvent(new MouseEvent('mouseleave', { bubbles: false }))`)
console.log('ledger: focusing a parameter highlights the histories it links to')

// 4. "As of" rewinds the whole ledger to a point in the log.
await evaluate(`(() => {
  const slider = document.querySelector('.ledger-bar input[type="range"]')
  slider.value = '0'
  slider.dispatchEvent(new Event('input', { bubbles: true }))
})()`)
await waitFor(`${valueOf('mesh.dx')} === '3.2 mm'`, 3_000, 'the rewound value')
assert.equal(
  await evaluate(valueOf('domain.length')),
  '—',
  'a value decided later must read as undecided when rewound before it',
)
assert.match(
  await evaluate(`document.querySelector('.asof-label')?.innerText ?? ''`),
  /as of/,
  'the ledger does not say it is rewound',
)
await evaluate(`[...document.querySelectorAll('.ledger-bar button')].find((b) => b.innerText.trim() === 'Now')?.click()`)
await waitFor(`${valueOf('mesh.dx')} === '1.0 mm'`, 3_000, 'the value back at now')
console.log('ledger: the as-of control shows the state at any point of the log')

// 5. Search narrows the ledger.
await evaluate(`(() => {
  const input = document.querySelector('.ledger-bar input[type="search"]')
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
  setter.call(input, 'mesh')
  input.dispatchEvent(new Event('input', { bubbles: true }))
})()`)
await waitFor(`!${row('domain.length')}`, 3_000, 'the filtered ledger')
assert.ok(await evaluate(`Boolean(${row('mesh.dx')})`), 'the searched parameter disappeared')
console.log('ledger: the search filters by parameter name')

// 6. A history entry opens the decision.
await evaluate(`(() => {
  const input = document.querySelector('.ledger-bar input[type="search"]')
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
  setter.call(input, '')
  input.dispatchEvent(new Event('input', { bubbles: true }))
})()`)
await evaluate(`${row('mesh.dx')}.querySelector('.row')?.click()`)
await waitFor(`Boolean(${row('mesh.dx')}.querySelector('.hist'))`, 3_000, 'the history again')
await evaluate(`${row('mesh.dx')}.querySelectorAll('.hist')[1]?.click()`)
await waitFor(`Boolean(document.querySelector('.log-dialog.viewer'))`, 3_000, 'the viewer')
assert.match(
  await evaluate(`document.querySelector('.log-dialog.viewer .viewer-body')?.innerText ?? ''`),
  /What/,
  'the viewer did not open from the history',
)
await evaluate(`document.querySelector('.log-dialog.viewer header .ghost')?.click()`)
console.log('ledger: a history entry opens its decision')

const { data } = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(data, 'base64'))
console.log(`screenshot: ${out}`)
socket.close()
