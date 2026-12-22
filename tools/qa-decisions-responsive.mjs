// QA helper: Decisions stays usable through display rotation / narrow widths.
// Checks the table does not overflow horizontally, action buttons remain inside
// the viewport and clickable, and the toolbar, compose bar and tabs stay
// reachable.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=decisions" &
//   node tools/qa-decisions-responsive.mjs /tmp/decisions-responsive.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'decisions-responsive.png'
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

const overflowReport = `(() => {
  const viewport = innerWidth;
  const wraps = [...document.querySelectorAll('.table-wrap')].map((wrap) => ({
    clientWidth: wrap.clientWidth,
    scrollWidth: wrap.scrollWidth,
  }));
  const actionButtons = [...document.querySelectorAll('.actions button')].map((button) => {
    const rect = button.getBoundingClientRect();
    return { text: button.innerText.trim(), left: rect.left, right: rect.right, width: rect.width, height: rect.height };
  });
  const buttonsOutside = actionButtons.filter((b) =>
    b.width <= 0 || b.height <= 0 || b.left < -1 || b.right > viewport + 1
  );
  const headerButtons = [...document.querySelectorAll('.panel-head button, .compose-bar button')].map((button) => {
    const rect = button.getBoundingClientRect();
    return { text: button.innerText.trim(), left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom };
  });
  const headerOutside = headerButtons.filter((b) => b.left < -1 || b.right > viewport + 1);
  const tabs = [...document.querySelectorAll('.tabs button')].map((button) => {
    const rect = button.getBoundingClientRect();
    return { text: button.innerText.trim(), left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom };
  });
  const tabsOutside = tabs.filter((b) => b.left < -1 || b.right > viewport + 1);
  const firstAction = document.querySelector('.actions button');
  let clickable = false;
  if (firstAction) {
    const rect = firstAction.getBoundingClientRect();
    const hit = document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2);
    clickable = hit === firstAction || firstAction.contains(hit);
  }
  return {
    width: viewport,
    stageWidth: Math.round(document.querySelector('.decisions-stage')?.getBoundingClientRect().width ?? 0),
    docOverflow: document.documentElement.scrollWidth > viewport,
    wraps,
    buttonsOutside,
    headerOutside,
    tabsOutside,
    clickable,
    actionCount: actionButtons.length,
  };
})()`

async function checkWidth(label) {
  await sleep(350)
  const report = await evaluate(overflowReport)
  assert.equal(report.docOverflow, false, `${label}: page has horizontal overflow`)
  assert.equal(
    report.wraps.every((wrap) => wrap.scrollWidth <= wrap.clientWidth + 1),
    true,
    `${label}: a decisions table overflows horizontally: ${JSON.stringify(report.wraps)}`,
  )
  assert.ok(report.actionCount > 0, `${label}: no action buttons found`)
  assert.deepEqual(
    report.buttonsOutside,
    [],
    `${label}: action buttons are outside the viewport`,
  )
  assert.deepEqual(
    report.headerOutside,
    [],
    `${label}: toolbar or compose buttons are outside the viewport`,
  )
  assert.deepEqual(
    report.tabsOutside,
    [],
    `${label}: stage tabs are outside the viewport`,
  )
  assert.equal(report.clickable, true, `${label}: the first action button is not hit-testable`)
  console.log(`decisions-responsive: ${label} (${report.width}px viewport, ${report.stageWidth}px stage) ok`)
}

await send('Page.enable')
await send('Runtime.enable')
await send('Emulation.setDeviceMetricsOverride', {
  width: 1199,
  height: 1908,
  deviceScaleFactor: 1,
  mobile: false,
})
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=decisions`,
})
await sleep(2400)
await evaluate(`localStorage.removeItem('numtac.sidebarOpen')`)
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=decisions`,
})
await sleep(2000)
await waitFor(`Boolean(document.querySelector('.decisions-stage'))`, 6_000, 'the Decisions stage')

await checkWidth('portrait 1199x1908')
await send('Emulation.setDeviceMetricsOverride', {
  width: 1000,
  height: 1908,
  deviceScaleFactor: 1,
  mobile: false,
})
await checkWidth('portrait 1000x1908')
await send('Emulation.setDeviceMetricsOverride', {
  width: 900,
  height: 1600,
  deviceScaleFactor: 1,
  mobile: false,
})
await checkWidth('portrait 900x1600')
await send('Emulation.setDeviceMetricsOverride', {
  width: 720,
  height: 1200,
  deviceScaleFactor: 1,
  mobile: false,
})
await checkWidth('narrow 720x1200')

// A prose panel at the same narrow width must keep both the editor and the
// shared OpenCode pane on screen rather than squeezing the editor to zero.
await evaluate(`document.querySelector('[data-stage="instruct"]')?.click()`)
await sleep(900)
const proseLayout = await evaluate(`(() => {
  const pane = document.querySelector('.editor-pane')?.getBoundingClientRect();
  const chat = document.querySelector('.chat-pane')?.getBoundingClientRect();
  return {
    editorWidth: Math.round(pane?.width ?? 0),
    chatWidth: Math.round(chat?.width ?? 0),
    chatRight: Math.round(chat?.right ?? 0),
    viewport: innerWidth,
  };
})()`)
assert.ok(proseLayout.editorWidth >= 120, `narrow prose editor collapsed: ${JSON.stringify(proseLayout)}`)
assert.ok(proseLayout.chatWidth >= 120, `narrow OpenCode pane collapsed: ${JSON.stringify(proseLayout)}`)
assert.ok(proseLayout.chatRight <= proseLayout.viewport + 1, `OpenCode pane is off-screen: ${JSON.stringify(proseLayout)}`)
console.log(`decisions-responsive: prose panel stays usable at 720px (${JSON.stringify(proseLayout)})`)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log('decisions-responsive: actions, toolbar, compose bar and tabs remain reachable after rotation')
console.log(`screenshot: ${out}`)
socket.close()
