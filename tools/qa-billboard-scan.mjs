// QA helper: BillBoard sign scan banner, elapsed time, duplicate-click guard,
// disabled sibling Sign buttons, Decisions scan banner, and cache reuse.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=billboard" &
//   node tools/qa-billboard-scan.mjs /tmp/billboard-scan.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'billboard-scan.png'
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
  if (result.exceptionDetails) {
    throw new Error(result.exceptionDetails.exception?.description ?? JSON.stringify(result.exceptionDetails))
  }
  return result.result?.value
}
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
async function waitFor(expression, timeout = 8_000, label = expression) {
  const started = Date.now()
  while (Date.now() - started < timeout) {
    if (await evaluate(expression)) return
    await sleep(100)
  }
  throw new Error(`timed out waiting for ${label}`)
}

const activeStage = `document.querySelector('[data-stage][aria-selected="true"]')?.dataset.stage ?? null`
const cardExpr = (title) =>
  `[...document.querySelectorAll('article.card')].find((c) => c.dataset.cardTitle === ${JSON.stringify(title)}) ?? null`
const cardState = (title) => `(${cardExpr(title)})?.dataset.state ?? null`
const stateIs = (title, state) =>
  `((${cardExpr(title)})?.dataset.state ?? null) === ${JSON.stringify(state)}`
const decisionRowExpr = (needle) =>
  `[...document.querySelectorAll('tr[data-decision]')].find((r) => r.innerText.includes(${JSON.stringify(needle)})) ?? null`
const clickDecisionButton = (needle, label) =>
  evaluate(`(() => {
    const row = ${decisionRowExpr(needle)}
    if (!row) return false
    const button = [...row.querySelectorAll('button')].find((b) => b.innerText.trim() === ${JSON.stringify(label)})
    if (!button || button.disabled) return false
    button.click()
    return true
  })()`)
const setFields = (fields) =>
  evaluate(`(() => {
    const set = (selector, value) => {
      const input = document.querySelector(selector)
      if (!input) throw new Error('missing ' + selector)
      input.value = value
      input.dispatchEvent(new Event('input', { bubbles: true }))
    }
    ${Object.entries(fields)
      .map(([selector, value]) => `set(${JSON.stringify(selector)}, ${JSON.stringify(value)})`)
      .join('\n    ')}
  })()`)
const openAdd = async () => {
  await evaluate(`document.querySelector('.add-card-btn')?.click()`)
  await waitFor(`Boolean(document.querySelector('.card-composer'))`, 4_000, 'the card composer')
}
const addCard = async (title, section, variable, value) => {
  await openAdd()
  await setFields({
    '.card-composer [data-field="section"]': section,
    '.card-composer [data-field="title"]': title,
    '.card-composer [data-field="variable"]': variable,
    '.card-composer [data-field="value"]': value,
  })
  await sleep(120)
  await evaluate(`document.querySelector('.card-composer .submit-card')?.click()`)
  await waitFor(stateIs(title, 'draft'), 5_000, `the new card "${title}"`)
}
const cardButton = (title, label) =>
  `(() => {
    const card = ${cardExpr(title)}
    if (!card) return null
    return [...card.querySelectorAll('button')].find((b) => b.innerText.trim() === ${JSON.stringify(label)}) ?? null
  })()`
const scanCount = () => evaluate(`window.__NUMTAC_DEMO__.codeScanCount()`)

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=billboard`,
})
await sleep(2400)
await waitFor(`Boolean(document.querySelector('.billboard-stage'))`, 6_000, 'the BillBoard stage')

await addCard('Scan latency QA', 'QA', 'scan.alpha', '1')
await addCard('Other scan QA', 'QA', 'scan.beta', '2')

await evaluate(`window.__NUMTAC_DEMO__.setCodeScanDelay(1500)`)
await evaluate(`window.__NUMTAC_DEMO__.resetCodeScanCount()`)

// 1. Double-click Sign: one scan, visible banner with elapsed time, sibling
//    Sign buttons disabled.
assert.equal(
  await evaluate(`(() => {
    const button = ${cardButton('Scan latency QA', 'Sign card…')}
    if (!button || button.disabled) return false
    button.click()
    button.click()
    return true
  })()`),
  true,
  'the Sign card button was missing or disabled',
)
await waitFor(`Boolean(document.querySelector('[data-scan-banner]'))`, 1_500, 'the scan banner')
assert.match(
  await evaluate(`document.querySelector('[data-scan-banner]')?.innerText ?? ''`),
  /Scan latency QA/,
  'the scan banner does not name the card',
)
await waitFor(
  `(() => {
    const button = ${cardButton('Scan latency QA', 'Scanning conflicts…')}
    return Boolean(button?.disabled)
  })()`,
  2_000,
  'the scanning button state',
)
assert.equal(
  await evaluate(`Boolean(${cardButton('Other scan QA', 'Sign card…')}?.disabled)`),
  true,
  'a sibling Sign card button stayed enabled during the scan',
)
await sleep(150)
assert.equal(await scanCount(), 1, 'a double click started more than one scan')
await waitFor(
  `/[1-9]\\d*s/.test(document.querySelector('[data-scan-banner]')?.innerText ?? '')`,
  3_000,
  'the elapsed seconds in the scan banner',
)

await waitFor(`${activeStage} === 'decisions'`, 6_000, 'the Decisions stage after the scan')
await waitFor(
  `Boolean(${decisionRowExpr('Sign BillBoard card "Scan latency QA"')})`,
  5_000,
  'the sign_card proposal row',
)
await waitFor(`!document.querySelector('[data-scan-banner]')`, 2_000, 'the scan banner to clear')
assert.equal(await scanCount(), 1, 'the proposal step started another scan')

// 2. Signing the proposal in Decisions reuses the cached clean scan even with
//    the simulated scan delay still enabled.
const startedCached = Date.now()
assert.equal(
  await clickDecisionButton('Sign BillBoard card "Scan latency QA"', 'Sign'),
  true,
  'the proposal Sign button was missing',
)
await waitFor(
  `((${decisionRowExpr('Sign BillBoard card "Scan latency QA"')})?.querySelector('.status')?.innerText.trim() ?? null) === 'SIGNED'`,
  3_000,
  'the proposal to sign from cache',
)
const cachedElapsed = Date.now() - startedCached
assert.ok(cachedElapsed < 1_000, `cached sign took ${cachedElapsed} ms`)
assert.equal(await scanCount(), 1, 'signing the proposal repeated the code scan')

// 3. A fresh scan from the Decisions panel shows the same banner with elapsed
//    time.
await evaluate(`document.querySelector('[data-stage="billboard"]')?.click()`)
await waitFor(`Boolean(document.querySelector('.billboard-stage'))`, 4_000, 'BillBoard after signing')
await evaluate(`window.__NUMTAC_DEMO__.setCodeScanDelay(0)`)
assert.equal(
  await evaluate(`(() => {
    const button = ${cardButton('Other scan QA', 'Sign card…')}
    if (!button || button.disabled) return false
    button.click()
    return true
  })()`),
  true,
  'the second card Sign button was missing',
)
await waitFor(`${activeStage} === 'decisions'`, 4_000, 'the Decisions stage for the second proposal')
await waitFor(
  `Boolean(${decisionRowExpr('Sign BillBoard card "Other scan QA"')})`,
  4_000,
  'the second proposal row',
)

await evaluate(`window.__NUMTAC_DEMO__.clearCodeScanCache()`)
await evaluate(`window.__NUMTAC_DEMO__.setCodeScanDelay(1500)`)
await evaluate(`window.__NUMTAC_DEMO__.resetCodeScanCount()`)
assert.equal(
  await clickDecisionButton('Sign BillBoard card "Other scan QA"', 'Sign'),
  true,
  'the Decisions Sign button was missing',
)
await waitFor(`Boolean(document.querySelector('[data-scan-banner]'))`, 1_500, 'the Decisions scan banner')
assert.match(
  await evaluate(`document.querySelector('[data-scan-banner]')?.innerText ?? ''`),
  /Other scan QA/,
  'the Decisions scan banner does not name the card',
)
await waitFor(
  `/[1-9]\\d*s/.test(document.querySelector('[data-scan-banner]')?.innerText ?? '')`,
  3_000,
  'the elapsed seconds in the Decisions scan banner',
)
await waitFor(
  `((${decisionRowExpr('Sign BillBoard card "Other scan QA"')})?.querySelector('.status')?.innerText.trim() ?? null) === 'SIGNED'`,
  5_000,
  'the decision signed after the Decisions scan',
)
assert.equal(await scanCount(), 1, 'the Decisions scan did not run once')

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log('billboard-scan: banner names card and counts elapsed seconds while scanning')
console.log('billboard-scan: repeated Sign clicks start one scan; sibling Sign buttons disable')
console.log('billboard-scan: cached clean scan lets Decisions sign without waiting or re-scanning')
console.log('billboard-scan: fresh Decisions sign shows the elapsed banner and completes')
console.log(`screenshot: ${out}`)
socket.close()
