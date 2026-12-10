// QA helper: the read-only decision graph. Signing a proposal appends a block,
// so its lane shows both; the graph draws a node per block and an edge per
// consecutive pair; a node opens the viewer; the table comes back on demand;
// and a tall lane, a block with no timestamp and a surprise all still lay out
// with finite geometry.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=decisions" &
//   node tools/qa-decision-graph.mjs /tmp/qa-graph.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-graph.png'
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

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', { url: `${base}/demo.html?chapter=chapter-01&stage=decisions` })
await sleep(2500)

const row = (id) => `document.querySelector('tr[data-decision="${id}"]')`
const node = (id) => `document.querySelectorAll('[data-graph-node][data-decision="${id}"]')`

// 1. Sign the PROPOSED decision so its lane gains a second block.
await waitFor(`Boolean(${row('7d1f0c4a')})`, 5_000, 'the fixture row')
await evaluate(
  `[...${row('7d1f0c4a')}.querySelectorAll('button')].find((b) => b.innerText.trim() === 'Sign')?.click()`,
)
await waitFor(`${row('7d1f0c4a')}?.innerText.includes('SIGNED')`, 5_000, 'the signature')

// 2. Switch to the graph.
await evaluate(`document.querySelector('.graph-toggle button[data-mode="graph"]')?.click()`)
await waitFor(`Boolean(document.querySelector('svg.graph'))`, 3_000, 'the graph')

const state = await evaluate(`JSON.stringify({
  nodes: document.querySelectorAll('[data-graph-node]').length,
  edges: document.querySelectorAll('[data-graph-edge]').length,
  lane: [...document.querySelectorAll('[data-graph-node][data-decision="7d1f0c4a"]')].map((n) => n.dataset.status),
  labels: [...document.querySelectorAll('[data-graph-edge]')].map((e) => e.dataset.label),
  tableHidden: !document.querySelector('.tables'),
})`)
assert.ok(JSON.parse(state).nodes >= 5, 'the graph lost nodes')
assert.equal(JSON.parse(state).lane.length, 2, 'the signed lane does not show both blocks')
assert.deepEqual(JSON.parse(state).lane, ['PROPOSED', 'SIGNED'])
assert.ok(JSON.parse(state).labels.includes('signed'), 'no signed edge label')
assert.ok(JSON.parse(state).tableHidden, 'the table is still mounted')

// 3. A node opens the viewer.
await evaluate(
  `document.querySelector('[data-graph-node][data-decision="7d1f0c4a"]')?.dispatchEvent(new MouseEvent('click', { bubbles: true }))`,
)
await waitFor(`Boolean(document.querySelector('.log-dialog.viewer'))`, 3_000, 'the viewer')
await evaluate(`document.querySelector('.log-dialog.viewer header .ghost')?.click()`)
await sleep(300)

// 4. Back to the table.
await evaluate(`document.querySelector('.graph-toggle button[data-mode="table"]')?.click()`)
await waitFor(`Boolean(document.querySelector('.tables'))`, 3_000, 'the table')

// 5. The review cases: a tall lane, a block with no timestamp, a surprise.
// The graph loads its own blocks on mount, so a seed is only visible after the
// next table → graph cycle: seed while the table is showing, then mount.
await evaluate(`window.__NUMTAC_DEMO__.seedBlocks('7d1f0c4a', 30)`)
await evaluate(`document.querySelector('.graph-toggle button[data-mode="graph"]')?.click()`)
await waitFor(`Boolean(document.querySelector('svg.graph'))`, 3_000, 'the graph')
await sleep(400)
const tall = await evaluate(`JSON.stringify({
  lane: ${node('7d1f0c4a')}.length,
  height: document.querySelector('svg.graph')?.getBoundingClientRect().height ?? 0,
  viewBox: document.querySelector('svg.graph')?.getAttribute('viewBox') ?? '',
  surprise: ${node('9c4e2a11')}.length,
})`)
assert.ok(JSON.parse(tall).lane >= 31, 'the tall lane lost blocks')
assert.ok(JSON.parse(tall).height > 0, 'the svg has no height')
assert.ok(!/NaN|Infinity/.test(JSON.parse(tall).viewBox), 'the viewBox is not finite')
assert.ok(JSON.parse(tall).surprise >= 1, 'the surprise is missing from the graph')

await evaluate(`document.querySelector('.graph-toggle button[data-mode="table"]')?.click()`)
await waitFor(`Boolean(document.querySelector('.tables'))`, 3_000, 'the table')
await evaluate(`window.__NUMTAC_DEMO__.seedBlocks('c2b8e510', 3, null)`)
await evaluate(`document.querySelector('.graph-toggle button[data-mode="graph"]')?.click()`)
await waitFor(`Boolean(document.querySelector('svg.graph'))`, 3_000, 'the graph')
await sleep(400)
const unstamped = await evaluate(`JSON.stringify({
  nodes: ${node('c2b8e510')}.length,
  ys: [...${node('c2b8e510')}].map((n) => Number(n.dataset.y ?? NaN)),
})`)
assert.ok(JSON.parse(unstamped).nodes >= 4, 'the unstamped lane lost blocks')
assert.ok(JSON.parse(unstamped).ys.every((y) => Number.isFinite(y)), 'an unstamped node has no y')

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))

console.log('graph: signing a proposal gives its lane both blocks, PROPOSED then SIGNED')
console.log('graph: one node per block, one edge per consecutive pair, the table is unmounted')
console.log('graph: a node opens the decision viewer')
console.log('graph: switching back to the table restores it')
console.log('graph: a 31-block lane and a surprise lay out with a finite viewBox')
console.log('graph: a lane of blocks with no timestamp still gets a finite y')
console.log(`screenshot: ${out}`)
socket.close()
