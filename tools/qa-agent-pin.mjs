// QA helper: the shared OpenCode pin shows in the editor scrollbar, the brace
// rim tracks it while scrolling, clicking the pin jumps to it, and the title
// bar names the selected chapter.
//
//   npm run dev
//   Google Chrome --headless=new --remote-debugging-port=9222 ...
//   node tools/qa-agent-pin.mjs [screenshot.png]
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-agent-pin.png'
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
const waitFor = async (expression, timeout = 8_000, label = expression) => {
  const started = Date.now()
  while (Date.now() - started < timeout) {
    if (await evaluate(expression)) return
    await sleep(100)
  }
  throw new Error(`timed out waiting for ${label}`)
}

const longDoc = Array.from(
  { length: 120 },
  (_, index) =>
    `## Section ${index + 1}\n\nParagraph ${index + 1} with enough text to make the document long and scrollable.\n`,
).join('\n')

const pinTitle = `document.querySelector('.editor-pin')?.getAttribute('title') ?? null`
const pinState = `document.querySelector('.brace-layer')?.getAttribute('data-pin-state') ?? null`
const bracePath = `document.querySelector('.brace-layer .brace path')?.getAttribute('d') ?? null`

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=results`,
})
await sleep(2400)
await waitFor(`Boolean(document.querySelector('.cm-content'))`, 6_000, 'the Results editor')

// Make sure the shared OpenCode pane is visible.
if (await evaluate(`Boolean(document.querySelector('.chat-rail'))`)) {
  await evaluate(`document.querySelector('.chat-rail .rail-toggle')?.click()`)
  await sleep(500)
}
await waitFor(`Boolean(document.querySelector('.opencode'))`, 5_000, 'the OpenCode pane')

await evaluate(`window.__NUMTAC_DEMO__.appSave('chapter-01', 'results', ${JSON.stringify(longDoc)})`)
await sleep(900)

// 1. The chapter name starts the title bar breadcrumb after study.
const breadcrumb = await evaluate(`(() => ({
  product: document.querySelector('.titlebar .product')?.innerText.trim(),
  study: document.querySelector('.titlebar .study')?.innerText.trim(),
  chapter: document.querySelector('.titlebar .chapter')?.innerText.trim(),
  paddingLeft: getComputedStyle(document.querySelector('.titlebar')).paddingLeft,
}))()`)
assert.equal(breadcrumb.product, 'NumTacStudio')
assert.ok(breadcrumb.study && breadcrumb.chapter, 'the title bar lacks study/chapter breadcrumb')
assert.ok(
  breadcrumb.chapter.startsWith('Turbulent channel flow'),
  `the chapter breadcrumb is wrong: ${breadcrumb.chapter}`,
)
assert.ok(
  parseFloat(breadcrumb.paddingLeft) < 20,
  `the title bar does not start near the left corner (${breadcrumb.paddingLeft})`,
)

// 2. The pin marker exists in the scrollbar and uses the stronger badge.
await waitFor(`Boolean(document.querySelector('.editor-pin'))`, 5_000, 'the editor pin marker')
assert.match(await evaluate(pinTitle), /results\.qmd line \d+$/, 'the pin tooltip lacks file/line')
const pinStyle = await evaluate(`(() => {
  const pin = document.querySelector('.editor-pin')
  const style = getComputedStyle(pin)
  return {
    width: parseFloat(style.width),
    height: parseFloat(style.height),
    radius: parseFloat(style.borderRadius),
    background: style.backgroundColor,
    color: style.color,
    weight: Number(style.fontWeight),
  }
})()`)
assert.ok(pinStyle.width >= 19.5 && pinStyle.height >= 21, `the pin badge is too small: ${JSON.stringify(pinStyle)}`)
assert.ok(pinStyle.radius >= 999 || pinStyle.radius >= pinStyle.height / 2, 'the pin badge is not rounded')
assert.ok(pinStyle.background !== 'rgba(0, 0, 0, 0)' && pinStyle.background !== 'transparent', 'the pin badge has no accent fill')
assert.equal(pinStyle.color, 'rgb(255, 255, 255)', 'the pin glyph is not white on the accent badge')
assert.ok(pinStyle.weight >= 700, 'the pin glyph is not bold')
const braceStyle = await evaluate(`(() => {
  const halo = document.querySelector('.brace-layer .brace .halo')
  const stroke = document.querySelector('.brace-layer .brace .stroke')
  return {
    halo: Boolean(halo),
    stroke: Boolean(stroke),
    haloWidth: halo ? parseFloat(getComputedStyle(halo).strokeWidth) : 0,
    strokeWidth: stroke ? parseFloat(getComputedStyle(stroke).strokeWidth) : 0,
  }
})()`)
assert.ok(braceStyle.halo && braceStyle.stroke, 'the brace is missing its halo or main stroke')
assert.ok(braceStyle.haloWidth >= 7 && braceStyle.strokeWidth >= 2.4, `the brace is not prominent: ${JSON.stringify(braceStyle)}`)

// Put the pin on the last line, then scroll to the top: it must clamp below.
await evaluate(`(() => {
  const scroller = document.querySelector('.cm-scroller')
  scroller.scrollTop = scroller.scrollHeight
})()`)
await sleep(500)
const bottomLine = await evaluate(`(() => {
  const lines = [...document.querySelectorAll('.cm-line')]
  const line = lines.find((node) => node.textContent.includes('Section 120')) ?? lines.at(-1)
  if (!line) return null
  const rect = line.getBoundingClientRect()
  return { x: rect.left + 30, y: rect.top + rect.height / 2 }
})()`)
assert.ok(bottomLine, 'could not find the end of the document')
await send('Input.dispatchMouseEvent', {
  type: 'mousePressed',
  x: bottomLine.x,
  y: bottomLine.y,
  button: 'left',
  clickCount: 1,
})
await send('Input.dispatchMouseEvent', {
  type: 'mouseReleased',
  x: bottomLine.x,
  y: bottomLine.y,
  button: 'left',
  clickCount: 1,
})
await sleep(250)
const beforeMove = await evaluate(pinTitle)
await evaluate(`document.querySelector('.pin-trigger')?.click()`)
await sleep(350)
const movedTitle = await evaluate(pinTitle)
assert.notEqual(movedTitle, beforeMove, 'the docbar Pin button did not move the pin')
assert.match(movedTitle, /results\.qmd line \d+$/)

await evaluate(`document.querySelector('.cm-scroller').scrollTop = 0`)
await sleep(500)
assert.equal(await evaluate(pinState), 'below', 'the off-screen bottom pin should clamp below the viewport')
assert.equal(
  await evaluate(`document.querySelector('.brace-layer .direction')?.innerText.trim()`),
  '▼',
  'the below-viewport brace has no direction arrow',
)
const braceBelow = await evaluate(bracePath)
assert.ok(braceBelow?.startsWith('M '), 'the brace path is missing')

// 3. Clicking the scrollbar pin jumps back without moving the selection.
const selectionBefore = await evaluate(`document.querySelector('.cm-activeLine')?.textContent ?? null`)
await evaluate(`document.querySelector('.editor-pin')?.click()`)
await sleep(500)
assert.equal(await evaluate(pinState), 'visible', 'clicking the pin did not scroll it into view')
const selectionAfter = await evaluate(`document.querySelector('.cm-activeLine')?.textContent ?? null`)
assert.equal(selectionAfter, selectionBefore, 'clicking the pin moved the editor selection')
assert.equal(
  await evaluate(`Boolean(document.querySelector('.brace-layer .direction'))`),
  false,
  'the direction arrow survived a jump back to the pin',
)

// 4. Move the pin to the top, scroll away: the brace clamps above and responds.
await evaluate(`document.querySelector('.cm-scroller').scrollTop = 0`)
await sleep(300)
const firstLine = await evaluate(`(() => {
  const line = [...document.querySelectorAll('.cm-line')].find((node) => node.textContent.includes('Section 1'))
  if (!line) return null
  const rect = line.getBoundingClientRect()
  return { x: rect.left + 30, y: rect.top + rect.height / 2 }
})()`)
assert.ok(firstLine, 'could not find a visible editor line')
await send('Input.dispatchMouseEvent', {
  type: 'mousePressed',
  x: firstLine.x,
  y: firstLine.y,
  button: 'left',
  clickCount: 1,
})
await send('Input.dispatchMouseEvent', {
  type: 'mouseReleased',
  x: firstLine.x,
  y: firstLine.y,
  button: 'left',
  clickCount: 1,
})
await sleep(250)
await evaluate(`document.querySelector('.pin-trigger')?.click()`)
await sleep(350)
const braceVisible = await evaluate(bracePath)
assert.equal(await evaluate(pinState), 'visible', 'moving the pin to a visible line hid the wrong state')
await evaluate(`(() => {
  const scroller = document.querySelector('.cm-scroller')
  scroller.scrollTop = scroller.scrollHeight
})()`)
await sleep(500)
assert.equal(await evaluate(pinState), 'above', 'scrolling away did not mark the pin above the viewport')
assert.equal(
  await evaluate(`document.querySelector('.brace-layer .direction')?.innerText.trim()`),
  '▲',
  'the above-viewport brace has no direction arrow',
)
const braceScrolled = await evaluate(bracePath)
assert.notEqual(braceScrolled, braceVisible, 'the brace path did not respond to scrolling')
assert.notEqual(braceScrolled, braceBelow, 'the brace path stayed at its clamped position')
await evaluate(`document.querySelector('.editor-pin')?.click()`)
await sleep(500)
assert.equal(await evaluate(pinState), 'visible', 'clicking the top pin did not return to it')

// 5. Option-click on a line moves the pin there.
const optionLine = await evaluate(`(() => {
  const line = [...document.querySelectorAll('.cm-line')].find((node) => /Section 2\\b/.test(node.textContent))
  if (!line) return null
  const rect = line.getBoundingClientRect()
  return { x: rect.left + 30, y: rect.top + rect.height / 2 }
})()`)
if (optionLine) {
  const beforeAlt = await evaluate(pinTitle)
  await send('Input.dispatchMouseEvent', {
    type: 'mousePressed',
    x: optionLine.x,
    y: optionLine.y,
    button: 'left',
    clickCount: 1,
    modifiers: 1,
  })
  await send('Input.dispatchMouseEvent', {
    type: 'mouseReleased',
    x: optionLine.x,
    y: optionLine.y,
    button: 'left',
    clickCount: 1,
    modifiers: 1,
  })
  await sleep(350)
  assert.notEqual(await evaluate(pinTitle), beforeAlt, 'Option-click did not move the pin')
}

// 7. A collapsed pane keeps a prominent accent pin badge on the rail.
await evaluate(`document.querySelector('.opencode .collapse')?.click()`)
await sleep(350)
assert.equal(
  await evaluate(`Boolean(document.querySelector('.chat-rail .rail-pin'))`),
  true,
  'the collapsed rail lost the pin glyph',
)
const railPin = await evaluate(`(() => {
  const pin = document.querySelector('.chat-rail .rail-pin')
  const style = getComputedStyle(pin)
  return { width: parseFloat(style.width), height: parseFloat(style.height), background: style.backgroundColor, color: style.color }
})()`)
assert.ok(railPin.width >= 21 && railPin.height >= 21, `the rail pin badge is too small: ${JSON.stringify(railPin)}`)
assert.ok(railPin.background !== 'rgba(0, 0, 0, 0)', 'the rail pin has no accent fill')
assert.equal(railPin.color, 'rgb(255, 255, 255)', 'the rail pin glyph is not white')
await evaluate(`document.querySelector('.chat-rail .rail-toggle')?.click()`)
await sleep(350)

// 8. The Draft source editor carries its own marker too.
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=draft`,
})
await sleep(2200)
await waitFor(`Boolean(document.querySelector('.cm-content'))`, 5_000, 'the Draft editor')
await evaluate(`window.__NUMTAC_DEMO__.appSave('chapter-01', 'draft', ${JSON.stringify(longDoc)})`)
await sleep(700)
await waitFor(`Boolean(document.querySelector('.editor-pin'))`, 4_000, 'the Draft pin marker')
assert.match(await evaluate(pinTitle), /draft\.qmd line \d+$/, 'the Draft pin names the wrong file')

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log('agent-pin: marker, brace scroll response, pin jump, rail glyph, chapter breadcrumb')
console.log(`screenshot: ${out}`)
socket.close()
