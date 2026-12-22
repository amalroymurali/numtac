// QA helper: the startup flashcard paints on the desktop startup page with the
// rocket image and licence line, stays for a few seconds, honours "Don't show
// again", and never appears in the demo/QA harness.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=instruct" &
//   node tools/qa-startup-splash.mjs /tmp/startup-splash.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'startup-splash.png'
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

await send('Page.enable')
await send('Runtime.enable')
await send('Emulation.setDeviceMetricsOverride', {
  width: 1199,
  height: 1908,
  deviceScaleFactor: 1,
  mobile: false,
})
await send('Page.navigate', { url: `${base}/` })
await sleep(700)
await evaluate(`localStorage.removeItem('numtac.splashDontShow')`)
await send('Page.navigate', { url: `${base}/` })

await waitFor(`Boolean(document.querySelector('#startup-splash'))`, 2_000, 'the startup splash')
await waitFor(
  `(() => { const img = document.querySelector('#startup-splash img.splash-card'); return Boolean(img && img.complete && img.naturalWidth > 0) })()`,
  3_000,
  'the startup splash image to load',
)
const splash = await evaluate(`(() => {
  const root = document.querySelector('#startup-splash');
  const text = root?.innerText ?? '';
  const box = document.querySelector('#startup-splash-dont-show');
  const rect = root?.getBoundingClientRect();
  return {
    text,
    box: Boolean(box && box.type === 'checkbox' && !box.checked),
    visible: Boolean(root && getComputedStyle(root).display !== 'none'),
    imageSrc: document.querySelector('#startup-splash img.splash-card')?.getAttribute('src'),
    viewport: innerWidth,
    docWidth: document.documentElement.scrollWidth,
    cardWidth: Math.round(document.querySelector('#startup-splash img.splash-card')?.getBoundingClientRect().width ?? 0),
    rect: rect ? { left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom } : null,
  };
})()`)
assert.equal(splash.visible, true, 'the startup splash is not visible')
assert.equal(splash.imageSrc, '/startup-card.jpg', 'the startup splash uses the wrong image')
assert.match(splash.text, /© 2026 A\. R\. Murali/, 'the author/licence line is missing or wrong')
assert.match(splash.text, /Open source under the MIT License/, 'the MIT licence line is missing')
assert.equal(splash.box, true, "the Don't show again checkbox is missing")
assert.equal(
  await evaluate(`document.querySelector('#startup-splash-close')?.innerText.trim() ?? null`),
  'Enter NumTacStudio',
  'the startup splash close button is missing',
)
assert.equal(splash.docWidth, splash.viewport, 'the startup splash caused horizontal overflow')
assert.ok(splash.cardWidth > 100 && splash.rect.left >= -1 && splash.rect.right <= splash.viewport + 1, 'the splash card is outside the viewport')

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))

// It must stay open until the scientist closes it, while the app loads behind it.
await sleep(3300)
assert.equal(
  await evaluate(`Boolean(document.querySelector('#startup-splash') && !document.querySelector('#startup-splash').classList.contains('is-leaving'))`),
  true,
  'the splash closed automatically instead of waiting for the close button',
)
assert.equal(
  await evaluate(`Boolean(document.querySelector('.app'))`),
  true,
  'the app did not mount behind the splash',
)

// The checkbox persists and can be toggled back off.
await evaluate(`document.querySelector('#startup-splash-dont-show')?.click()`)
assert.equal(await evaluate(`localStorage.getItem('numtac.splashDontShow')`), '1', "checking Don't show again did not persist")
await evaluate(`document.querySelector('#startup-splash-dont-show')?.click()`)
assert.equal(await evaluate(`localStorage.getItem('numtac.splashDontShow')`), null, "unchecking Don't show again did not clear the flag")
await evaluate(`document.querySelector('#startup-splash-dont-show')?.click()`)
assert.equal(await evaluate(`localStorage.getItem('numtac.splashDontShow')`), '1', "re-checking Don't show again did not persist")

await evaluate(`document.querySelector('#startup-splash-close')?.click()`)
await waitFor(`!document.querySelector('#startup-splash')`, 2_000, 'the splash to close')

// Next launch with the checkbox set skips the splash.
await send('Page.navigate', { url: `${base}/` })
await sleep(700)
assert.equal(
  await evaluate(`document.documentElement.classList.contains('splash-skip')`),
  true,
  'the saved skip preference was not applied before paint',
)
assert.equal(
  await evaluate(`(() => { const s = document.querySelector('#startup-splash'); return !s || getComputedStyle(s).display === 'none' })()`),
  true,
  'the splash showed despite the saved skip preference',
)

// The demo/QA harness never shows the startup splash.
await evaluate(`localStorage.removeItem('numtac.splashDontShow')`)
await send('Page.navigate', { url: `${base}/demo.html?chapter=chapter-01&stage=instruct` })
await sleep(1000)
assert.equal(
  await evaluate(`Boolean(document.querySelector('#startup-splash'))`),
  false,
  'the startup splash appeared in the demo harness',
)

console.log('startup-splash: image, author/licence line and checkbox render on the desktop entry')
console.log("startup-splash: stays until Enter NumTacStudio is clicked; Don't show again persists and skips the next launch")
console.log('startup-splash: demo/QA harness is unaffected')
console.log(`screenshot: ${out}`)
socket.close()
