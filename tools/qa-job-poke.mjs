// QA helper: a decision whose job is still queued reads QUEUED, counts as
// executed (so it cannot be rewritten), and only a Poke talks to the cluster.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=decisions" &
//   node tools/qa-job-poke.mjs /tmp/job-poke.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'job-poke.png'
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
const clickTab = async (label) => {
  await evaluate(
    `[...document.querySelectorAll('button')].find((b) => b.innerText.trim() === ${JSON.stringify(label)})?.click()`,
  )
  await sleep(500)
}

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', { url: `${base}/demo.html?chapter=chapter-01&stage=decisions` })
await sleep(2500)

// Sign a proposal so it is a verified decision the queue accepts.
const id = '7d1f0c4a'
const row = `document.querySelector('tr[data-decision="${id}"]')`
await waitFor(`Boolean(${row})`, 5_000, 'the fixture decision row')
await evaluate(
  `[...${row}.querySelectorAll('button')].find((b) => b.innerText.trim() === 'Sign')?.click()`,
)
await waitFor(`${row}?.innerText.includes('SIGNED')`, 5_000, 'the signature')

// A submitted job that is still waiting in Slurm's queue.
await evaluate(`window.__NUMTAC_DEMO__.seedJob(${JSON.stringify(id)}, 'pending')`)
await clickTab('Instructions')
await clickTab('Decisions')
await waitFor(`Boolean(${row})`, 5_000, 'the decisions table')

const queued = await evaluate(`JSON.stringify({
  text: ${row}?.querySelector('.status')?.innerText ?? null,
  poke: [...${row}?.querySelectorAll('button') ?? []].some((b) => b.innerText.trim() === 'Poke'),
  edit: [...${row}?.querySelectorAll('button') ?? []].some((b) => b.innerText.trim() === 'Edit'),
})`)
const seen = JSON.parse(queued)
assert.equal(seen.text, 'SQUEUED', 'a pending job is not shown as SQUEUED')
assert.ok(seen.poke, 'a queued job has no Poke button')
assert.ok(!seen.edit, 'a submitted decision is still editable')

// Poke is the only thing that talks to the cluster.
await evaluate(
  `[...${row}.querySelectorAll('button')].find((b) => b.innerText.trim() === 'Poke')?.click()`,
)
await waitFor(`${row}?.querySelector('.status')?.innerText === 'RUNNING'`, 5_000, 'the Poke answer')
assert.match(
  await evaluate(`document.querySelector('.banner')?.innerText ?? ''`),
  /Job 481223 on prod: running/,
  'the Poke notice does not name the job',
)

// A waiting job keeps EXECUTE alive: Execute checks the job, not the agent.
const execute = `[...document.querySelectorAll('button')].find((b) => b.innerText.startsWith('EXECUTE'))`
assert.equal(
  await evaluate(`(${execute})?.disabled`),
  false,
  'EXECUTE is dead while a job waits',
)
assert.match(await evaluate(`(${execute})?.innerText ?? ''`), /EXECUTE 1/, 'the waiting job is not in the queue')

await evaluate(`(${execute})?.click()`)
await waitFor(
  `Boolean(document.querySelector('[aria-label="Build agent console"]'))`,
  5_000,
  'the console',
)
await waitFor(`${row}?.querySelector('.status')?.innerText === 'EXECUTED'`, 8_000, 'the job check')
await waitFor(
  `!(${execute})?.innerText.includes('EXECUTE 1')`,
  5_000,
  'the queue to empty',
)
assert.match(await evaluate(`(${execute})?.innerText ?? ''`), /EXECUTE 0/, 'a finished job still holds the queue')

const { data } = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(data, 'base64'))
console.log('job: a pending job reads SQUEUED and locks the decision')
console.log('job: Poke reads the cluster state and the row follows it')
console.log('job: a waiting job keeps EXECUTE alive and Execute checks it')
console.log(`screenshot: ${out}`)
socket.close()
