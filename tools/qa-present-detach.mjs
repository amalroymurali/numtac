// QA helper: checks the detached Present preview window in the demo harness.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=present" &
//   node tools/qa-present-detach.mjs /tmp/present-detach.png /tmp/present-detach-window.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const outMain = process.argv[2] ?? 'qa-present-detach.png'
const outPopup = process.argv[3] ?? '/tmp/qa-present-detach-window.png'
const port = process.env.QA_PORT ?? '9222'
const base = process.env.QA_BASE ?? 'http://localhost:1420'
const cdp = `http://127.0.0.1:${port}`

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

async function listPages() {
  const pages = await (await fetch(`${cdp}/json`)).json()
  return pages.filter((candidate) => candidate.type === 'page')
}

async function closeTarget(id) {
  try {
    await fetch(`${cdp}/json/close/${id}`)
  } catch {
    // Already gone.
  }
}

async function cleanupPopupTargets() {
  for (const page of await listPages()) {
    if (page.url.includes('present-preview=1')) await closeTarget(page.id)
  }
  const started = Date.now()
  while (Date.now() - started < 3000) {
    if (!(await listPages()).some((page) => page.url.includes('present-preview=1'))) return
    await sleep(100)
  }
}

class Cdp {
  constructor(socket) {
    this.socket = socket
    this.nextId = 1
    this.pending = new Map()
    this.closed = false
    socket.addEventListener('message', (event) => {
      const message = JSON.parse(event.data)
      if (message.id && this.pending.has(message.id)) {
        const { resolve, reject } = this.pending.get(message.id)
        this.pending.delete(message.id)
        if (message.error) reject(new Error(JSON.stringify(message.error)))
        else resolve(message.result)
      }
    })
    socket.addEventListener('close', () => {
      this.closed = true
      for (const { reject } of this.pending.values()) {
        reject(new Error('CDP target closed'))
      }
      this.pending.clear()
    })
  }

  send(method, params = {}) {
    const id = this.nextId++
    this.socket.send(JSON.stringify({ id, method, params }))
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject }))
  }

  async evaluate(expression) {
    const result = await this.send('Runtime.evaluate', {
      expression,
      returnByValue: true,
      awaitPromise: true,
    })
    if (result.exceptionDetails) {
      throw new Error(
        result.exceptionDetails.exception?.description ??
          result.exceptionDetails.text ??
          'evaluation failed',
      )
    }
    return result.result?.value
  }

  async waitFor(expression, timeout = 12_000, label = expression) {
    const started = Date.now()
    while (Date.now() - started < timeout) {
      try {
        if (await this.evaluate(expression)) return
      } catch {
        // Target may be mid-navigation; retry until the timeout.
      }
      await sleep(120)
    }
    throw new Error(`timed out waiting for ${label}`)
  }

  clickButton(label) {
    return this.evaluate(`(() => {
      const button = [...document.querySelectorAll('button')]
        .find((candidate) => candidate.textContent.trim() === ${JSON.stringify(label)})
      if (!button) throw new Error('button not found: ' + ${JSON.stringify(label)})
      button.click()
    })()`)
  }

  async clickButtonTrusted(label) {
    const point = await this.evaluate(`(() => {
      const button = [...document.querySelectorAll('button')]
        .find((candidate) => candidate.textContent.trim() === ${JSON.stringify(label)})
      if (!button) throw new Error('button not found: ' + ${JSON.stringify(label)})
      button.scrollIntoView({ block: 'center', inline: 'center' })
      const rect = button.getBoundingClientRect()
      return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 }
    })()`)
    await this.send('Input.dispatchMouseEvent', {
      type: 'mousePressed',
      x: point.x,
      y: point.y,
      button: 'left',
      clickCount: 1,
    })
    await this.send('Input.dispatchMouseEvent', {
      type: 'mouseReleased',
      x: point.x,
      y: point.y,
      button: 'left',
      clickCount: 1,
    })
  }

  async screenshot(path) {
    const shot = await this.send('Page.captureScreenshot', { format: 'png' })
    writeFileSync(path, Buffer.from(shot.data, 'base64'))
  }

  close() {
    try {
      this.socket.close()
    } catch {
      // Ignore.
    }
  }
}

async function connectTarget(page) {
  const socket = new WebSocket(page.webSocketDebuggerUrl)
  await new Promise((resolve, reject) => {
    socket.addEventListener('open', resolve, { once: true })
    socket.addEventListener('error', reject, { once: true })
  })
  const client = new Cdp(socket)
  await client.send('Page.enable')
  await client.send('Runtime.enable')
  return client
}

async function waitForPopupTarget(timeout = 10_000) {
  const started = Date.now()
  while (Date.now() - started < timeout) {
    const page = (await listPages()).find((candidate) =>
      candidate.url.includes('present-preview=1'),
    )
    if (page) {
      const client = await connectTarget(page)
      await client.waitFor(
        `document.querySelector('.detached-preview') ? true : false`,
        10_000,
        'the detached preview to mount',
      )
      return { page, client }
    }
    await sleep(120)
  }
  throw new Error('the detached preview window did not open')
}

await cleanupPopupTargets()

const mainPage = (await listPages()).find(
  (candidate) => !candidate.url.includes('present-preview=1'),
)
if (!mainPage) throw new Error('no page target; is Chrome running with --remote-debugging-port?')
const main = await connectTarget(mainPage)
await main.send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=present`,
})
await sleep(2500)
assert.equal(
  await main.evaluate(`document.querySelector('.present') ? 'present' : 'missing'`),
  'present',
  'the Present panel did not mount',
)

// Detach before a deck exists: the detached window waits for the main window.
// A trusted click supplies the user gesture that allows window.open.
await main.clickButtonTrusted('Detach')
const first = await waitForPopupTarget()
let popup = first.client
assert.equal(
  await popup.evaluate(
    `getComputedStyle(document.getElementById('startup-splash')).display`,
  ),
  'none',
  'the startup splash should not appear in the detached preview',
)
assert.equal(
  await popup.evaluate(`document.querySelector('.position')?.textContent.trim()`),
  'No deck',
  'the detached preview should start with no deck',
)
assert.ok(
  (await popup.evaluate(`document.querySelector('.empty p')?.textContent ?? ''`)).includes(
    'No deck yet',
  ),
  'the detached preview should explain that the deck is not built yet',
)
assert.equal(
  await main.evaluate(
    `document.querySelector('.empty.detached')?.textContent.includes('Preview is in another window') ?? false`,
  ),
  true,
  'the main preview should show the detached placeholder',
)
assert.equal(
  await main.evaluate(
    `[...document.querySelectorAll('.preview .head button')].some((b) => b.textContent.trim() === 'Re-attach')`,
  ),
  true,
  'the main preview toolbar should offer Re-attach while detached',
)
assert.equal(
  await main.evaluate(`document.querySelector('.preview-body iframe.deck') ? 'iframe' : 'none'`),
  'none',
  'the main preview should not duplicate the detached iframe',
)
console.log('detach: opens a separate window and shows the detached placeholder in main')

// Building the deck in the main window updates the detached preview live.
await main.evaluate(`document.querySelector('.side-foot .build').click()`)
await main.waitFor(
  `document.querySelector('.panel[aria-label="Present build console"] .status')?.textContent.trim() === 'done'`,
  12_000,
  'the Present build to finish',
)
await main.evaluate(`(() => {
  const panel = document.querySelector('.panel[aria-label="Present build console"]')
  const close = [...panel.querySelectorAll('button')]
    .find((candidate) => candidate.textContent.trim() === 'Close')
  close?.click()
})()`)
await popup.waitFor(
  `document.querySelector('.position')?.textContent.trim() === 'Slide 1 of 3'`,
  8_000,
  'the detached preview to show the built deck position',
)
assert.ok(
  (await popup.evaluate(`document.querySelector('.empty p')?.textContent ?? ''`)).includes(
    'not been rendered',
  ),
  'the detached preview should show the not-rendered state for a new slide',
)
console.log('detach: building a deck updates the detached preview')

// Rendering a slide in main appears in the detached window.
await main.clickButton('Render slide')
await popup.waitFor(
  `document.querySelector('iframe.deck')?.src.includes('title=Overview')`,
  10_000,
  'the Overview preview in the detached window',
)

// Navigation from the detached window drives the main selection and render.
await popup.evaluate(`document.querySelector('button[aria-label="Next slide"]').click()`)
await popup.waitFor(
  `document.querySelector('.position')?.textContent.trim() === 'Slide 2 of 3'`,
  5_000,
  'the detached preview to move to the Details slide',
)
await main.waitFor(
  `document.querySelectorAll('.slide-row')[1]?.classList.contains('active')`,
  5_000,
  'the main slide list to follow the detached window',
)
await popup.waitFor(
  `document.querySelector('iframe.deck') ? false : true`,
  5_000,
  'the unrendered Details slide to hide the old preview',
)
await main.clickButton('Render slide')
await popup.waitFor(
  `document.querySelector('iframe.deck')?.src.includes('title=Details')`,
  10_000,
  'the Details preview in the detached window',
)

// The detached slide picker also updates the main selection.
await popup.evaluate(`(() => {
  const select = document.querySelector('.slide-select')
  select.value = '0'
  select.dispatchEvent(new Event('change', { bubbles: true }))
})()`)
await popup.waitFor(
  `document.querySelector('.position')?.textContent.trim() === 'Slide 1 of 3'`,
  5_000,
  'the detached picker to select Overview',
)
await main.waitFor(
  `document.querySelectorAll('.slide-row')[0]?.classList.contains('active')`,
  5_000,
  'the main slide list to select Overview',
)
await popup.waitFor(
  `document.querySelector('iframe.deck')?.src.includes('title=Overview')`,
  5_000,
  'the Overview preview after picking it from the detached window',
)
console.log('detach: slide navigation and rendering stay in sync both ways')

// Render-Full from the main window fills the detached preview.
await main.evaluate(`document.querySelector('.slide-item.full').click()`)
await popup.waitFor(
  `document.querySelector('.position')?.textContent.trim() === 'Full deck'`,
  5_000,
  'the detached preview to switch to Full deck',
)
assert.ok(
  (await popup.evaluate(`document.querySelector('.empty p')?.textContent ?? ''`)).includes(
    'Render-Full',
  ),
  'the detached full deck should prompt for Render-Full',
)
await main.clickButton('Render-Full')
await popup.waitFor(
  `document.querySelector('iframe.deck')?.src.includes('/demo-present.html')`,
  12_000,
  'the full deck in the detached window',
)
assert.equal(
  await main.evaluate(
    `document.querySelector('.empty.detached')?.textContent.includes('Preview is in another window') ?? false`,
  ),
  true,
  'the main window should keep the detached placeholder while Render-Full runs',
)
// Close the build console so the preview toolbar is uncovered for later clicks.
await main.evaluate(`(() => {
  const panel = document.querySelector('.panel[aria-label="Present build console"]')
  if (!panel) return
  const close = [...panel.querySelectorAll('button')]
    .find((candidate) => candidate.textContent.trim() === 'Close')
  close?.click()
})()`)
await sleep(200)
console.log('detach: Render-Full updates the detached window')

// Full screen must enter and leave inside the detached window.
await popup.clickButton('Full screen')
await popup.waitFor(
  `[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Exit full screen')`,
  3_000,
  'the detached full screen mode',
)
await popup.clickButton('Exit full screen')
await popup.waitFor(
  `[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Full screen')`,
  3_000,
  'leaving detached full screen mode',
)
console.log('detach: full screen works inside the detached window')

// Re-attach from the detached window restores the inline preview.
await popup.clickButton('Re-attach')
await main.waitFor(
  `document.querySelector('.empty.detached') ? false : true`,
  5_000,
  'the main inline preview to return after Re-attach',
)
await main.waitFor(
  `document.querySelector('.preview-body iframe.deck')?.src.includes('/demo-present.html')`,
  5_000,
  'the inline full deck after Re-attach',
)
await main.waitFor(
  `[...document.querySelectorAll('.preview .head button')].some((b) => b.textContent.trim() === 'Detach')`,
  5_000,
  'the Detach button to return to the main toolbar',
)
popup.close()
await sleep(300)
assert.equal(
  (await listPages()).some((page) => page.url.includes('present-preview=1')),
  false,
  'the detached window should close after Re-attach',
)
console.log('reattach: Re-attach restores the inline preview and closes the window')

// Closing the detached window from its own window chrome also restores main.
await main.clickButtonTrusted('Detach')
const second = await waitForPopupTarget()
popup = second.client
await popup.waitFor(
  `document.querySelector('iframe.deck')?.src.includes('/demo-present.html')`,
  8_000,
  'the reopened detached full deck',
)
// Simulate another display resolution: the detached preview should fill it.
await popup.send('Emulation.setDeviceMetricsOverride', {
  width: 960,
  height: 540,
  deviceScaleFactor: 1,
  mobile: false,
})
await sleep(250)
const deckBox = await popup.evaluate(`(() => {
  const frame = document.querySelector('iframe.deck')?.getBoundingClientRect()
  return frame ? { width: frame.width, height: frame.height } : null
})()`)
assert.ok(
  deckBox && deckBox.width > 800 && deckBox.height > 400,
  `the detached preview did not fill the resized window: ${JSON.stringify(deckBox)}`,
)
await popup.screenshot(outPopup)
await closeTarget(second.page.id)
await main.waitFor(
  `document.querySelector('.empty.detached') ? false : true`,
  5_000,
  'the main inline preview to return after closing the detached window',
)
await main.waitFor(
  `document.querySelector('.preview-body iframe.deck')?.src.includes('/demo-present.html')`,
  5_000,
  'the inline full deck after closing the detached window',
)
popup.close()
console.log('detach: closing the window restores the inline preview at any resolution')

// Bring back from the main placeholder closes the detached window.
await sleep(300)
await main.clickButtonTrusted('Detach')
const third = await waitForPopupTarget()
popup = third.client
await popup.waitFor(
  `document.querySelector('iframe.deck')?.src.includes('/demo-present.html')`,
  8_000,
  'the detached full deck on the third open',
)
await main.clickButton('Bring back')
await main.waitFor(
  `document.querySelector('.empty.detached') ? false : true`,
  5_000,
  'the main inline preview to return after Bring back',
)
await sleep(500)
assert.equal(
  (await listPages()).some((page) => page.url.includes('present-preview=1')),
  false,
  'Bring back should close the detached window',
)
popup.close()
console.log('reattach: Bring back in the main window closes the detached window')

await main.screenshot(outMain)
console.log(`screenshots: ${outMain}, ${outPopup}`)
main.close()
