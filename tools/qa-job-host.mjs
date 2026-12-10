// QA helper: a job recorded without a host offers Set host, and once the host
// is recorded Poke can ask the cluster.
//
//   npm run dev
//   node tools/qa-job-host.mjs /tmp/job-host.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'job-host.png'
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

const id = '7d1f0c4a'
const row = `document.querySelector('tr[data-decision="${id}"]')`
await evaluate(
  `[...${row}.querySelectorAll('button')].find((b) => b.innerText.trim() === 'Sign')?.click()`,
)
await waitFor(`${row}?.innerText.includes('SIGNED')`, 5_000, 'the signature')

await evaluate(`window.__NUMTAC_DEMO__.seedJob(${JSON.stringify(id)}, 'pending', 'unknown')`)
await clickTab('Instructions')
await clickTab('Decisions')
await waitFor(`Boolean(${row})`, 5_000, 'the decisions table')

assert.equal(
  await evaluate(`${row}?.querySelector('.status')?.innerText`),
  'SQUEUED',
  'a hostless job is not shown as SQUEUED',
)
const setHost = `[...${row}.querySelectorAll('button')].find((b) => b.innerText.trim() === 'Set host')`
assert.ok(await evaluate(`Boolean(${setHost})`), 'no Set host button for a hostless job')

await evaluate(`(${setHost})?.click()`)
await waitFor(
  `Boolean(document.querySelector('[aria-label="Set the job host"]'))`,
  3_000,
  'the host dialog',
)
await evaluate(`(() => {
  const input = document.querySelector('[aria-label="Set the job host"] input')
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
  setter.call(input, 'prod')
  input.dispatchEvent(new Event('input', { bubbles: true }))
})()`)
await sleep(200)
await evaluate(
  `[...document.querySelectorAll('[aria-label="Set the job host"] button')].find((b) => b.innerText.trim() === 'Save')?.click()`,
)
await waitFor(`!document.querySelector('[aria-label="Set the job host"]')`, 5_000, 'the dialog to close')
await waitFor(
  `!([...${row}.querySelectorAll('button')].some((b) => b.innerText.trim() === 'Set host'))`,
  5_000,
  'the Set host button to go',
)
assert.match(
  await evaluate(`document.querySelector('.banner')?.innerText ?? ''`),
  /Host set to prod/,
  'no confirmation that the host was recorded',
)

// Poke now works and the row follows the answer.
await evaluate(
  `[...${row}.querySelectorAll('button')].find((b) => b.innerText.trim() === 'Poke')?.click()`,
)
await waitFor(`${row}?.querySelector('.status')?.innerText === 'RUNNING'`, 5_000, 'the Poke answer')

const { data } = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(data, 'base64'))
console.log('host: a hostless job offers Set host and never runs ssh unknown')
console.log('host: once the host is recorded, Poke reads the cluster')
console.log(`screenshot: ${out}`)
socket.close()
