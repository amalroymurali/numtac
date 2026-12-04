// QA helper: types into the running demo page through the Chrome DevTools
// Protocol, then reports what the UI shows and captures a screenshot.
//
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1440,900 \
//     "http://localhost:5174/demo.html?chapter=chapter-01&stage=draft" &
//   node tools/qa-typing.mjs /tmp/shot.png " TYPED"
//
// Dev tooling only; not part of the app.

import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-typing.png'
const text = process.argv[3] ?? ' TYPED-BY-QA'

const pages = await (await fetch('http://127.0.0.1:9222/json')).json()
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
  return result.result?.value
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

await send('Page.enable')
await send('Runtime.enable')
await sleep(1500)

if (process.env.QA_STAGE) {
  const label = process.env.QA_STAGE
  await evaluate(`[...document.querySelectorAll('.tabs button')].find((b) => b.innerText === ${JSON.stringify(label)})?.click()`)
  await sleep(1400)

  const shot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out, Buffer.from(shot.data, 'base64'))
  console.log(`stage: ${label}`)
  console.log(`screenshot: ${out}`)
  socket.close()
  process.exit(0)
}

if (process.env.QA_TOOLBAR === '1') {
  const state = {}

  const clickAt = async (x, y) => {
    await send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', clickCount: 1 })
    await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', clickCount: 1 })
    await sleep(180)
  }

  const pointFor = async (needle) => evaluate(`(() => {
    const line = [...document.querySelectorAll('.cm-line')]
      .find((el) => el.innerText.includes(${JSON.stringify(needle)}))
    if (!line) return null
    const rect = line.getBoundingClientRect()
    return { x: rect.left + 24, y: rect.top + rect.height / 2 }
  })()`)

  const clickLine = async (needle) => {
    const point = await pointFor(needle)
    if (!point) return false
    await clickAt(point.x, point.y)
    return true
  }

  const clickTop = async () => {
    const point = await evaluate(`(() => {
      const line = document.querySelector('.cm-line')
      if (!line) return null
      const rect = line.getBoundingClientRect()
      return { x: rect.left + 24, y: rect.top + 8 }
    })()`)
    if (point) await clickAt(point.x, point.y)
  }

  const clickButton = async (title) => evaluate(`(() => {
    const button = [...document.querySelectorAll('.formatbar button')]
      .find((el) => el.getAttribute('title') === ${JSON.stringify(title)})
    button?.click()
    return Boolean(button)
  })()`)

  await sleep(1200)
  state.toolbar = await evaluate(`JSON.stringify({
    groups: document.querySelectorAll('.formatbar .format-group').length,
    buttons: [...document.querySelectorAll('.formatbar button')].map((el) => el.getAttribute('title')),
    styles: [...document.querySelectorAll('.style-select option')].map((el) => el.textContent),
  })`)

  // Heading: put the caret on a prose line and choose Heading 2.
  await clickLine('Working notes')
  await evaluate(`(() => {
    const select = document.querySelector('.style-select')
    select.value = '2'
    select.dispatchEvent(new Event('change', { bubbles: true }))
  })()`)
  await sleep(350)
  await clickTop()
  state.heading = await evaluate(`JSON.stringify({
    h2: Boolean([...document.querySelectorAll('.cm-line.cm-lp-h2')].find((el) => el.innerText.includes('Working notes'))),
  })`)

  // Bold: insert the placeholder, then move the caret away to render it.
  await clickLine('Free-form notes')
  await clickButton('Bold (⌘B)')
  await sleep(350)
  await clickTop()
  state.bold = await evaluate(`JSON.stringify({
    rendered: Boolean([...document.querySelectorAll('.cm-lp-strong')].find((el) => el.innerText.includes('bold text'))),
  })`)

  // Bullet list on a fresh line.
  await clickLine('Run log')
  await clickButton('Bullet list')
  await sleep(350)
  await clickTop()
  state.bullet = await evaluate(`JSON.stringify({
    rendered: Boolean(document.querySelector('.cm-lp-bullet')),
  })`)

  // Numbered list on a fresh line.
  await clickLine('2026-12-04 — M2 baseline')
  await clickButton('Numbered list')
  await sleep(350)
  await clickTop()
  state.numbered = await evaluate(`JSON.stringify({
    rendered: Boolean(document.querySelector('.cm-lp-number')),
  })`)

  // Table picker: choose 3 rows x 3 columns, insert, move the caret away.
  await clickLine('Run log')
  await clickButton('Insert a table')
  await sleep(250)
  state.tablePicker = await evaluate(`JSON.stringify({
    open: Boolean(document.querySelector('.table-pop')),
    inputs: [...document.querySelectorAll('.table-pop input')].map((el) => el.value),
  })`)
  await evaluate(`(() => {
    const inputs = [...document.querySelectorAll('.table-pop input')]
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
    setter.call(inputs[0], '3'); inputs[0].dispatchEvent(new Event('input', { bubbles: true }))
    setter.call(inputs[1], '3'); inputs[1].dispatchEvent(new Event('input', { bubbles: true }))
  })()`)
  await sleep(150)
  await evaluate("document.querySelector('.table-pop .primary')?.click()")
  await sleep(450)
  await clickTop()
  state.table = await evaluate(`JSON.stringify({
    rendered: Boolean(document.querySelector('.cm-lp-table-grid')),
    headers: document.querySelectorAll('.cm-lp-table-grid th').length,
    cells: document.querySelectorAll('.cm-lp-table-grid td').length,
  })`)

  // Image picker: only image files, then insert and render the SVG.
  await clickLine('Run log')
  await clickButton('Insert an image from plots/')
  await sleep(700)
  state.imagePicker = await evaluate(`JSON.stringify({
    names: [...document.querySelectorAll('.plot-pop .plot-name')].map((el) => el.innerText),
    title: document.querySelector('.plot-pop .plot-title')?.innerText ?? null,
  })`)
  await evaluate(`(() => {
    const button = [...document.querySelectorAll('.plot-pop .plot-list button')]
      .find((el) => el.innerText.includes('mesh-schematic.svg'))
    button?.click()
  })()`)
  await sleep(500)
  await clickTop()
  state.image = await evaluate(`JSON.stringify({
    rendered: Boolean(document.querySelector('.cm-lp-image')),
    src: document.querySelector('.cm-lp-image')?.getAttribute('src') ?? null,
  })`)

  // Plot picker: only HTML plots, then insert and render the iframe.
  await clickLine('Run log')
  await clickButton('Insert an HTML plot from plots/')
  await sleep(700)
  state.plotPicker = await evaluate(`JSON.stringify({
    names: [...document.querySelectorAll('.plot-pop .plot-name')].map((el) => el.innerText),
    title: document.querySelector('.plot-pop .plot-title')?.innerText ?? null,
  })`)
  await evaluate(`(() => {
    const button = [...document.querySelectorAll('.plot-pop .plot-list button')]
      .find((el) => el.innerText.includes('velocity-profile.html'))
    button?.click()
  })()`)
  await sleep(600)
  await clickTop()
  state.plot = await evaluate(`JSON.stringify({
    rendered: Boolean(document.querySelector('.cm-lp-plot')),
    src: document.querySelector('.cm-lp-plot')?.getAttribute('src') ?? null,
  })`)

  console.log(JSON.stringify(state, null, 1))
  const shot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out, Buffer.from(shot.data, 'base64'))
  console.log(`screenshot: ${out}`)
  socket.close()
  process.exit(0)
}

if (process.env.QA_PANELS === '1') {
  const state = {}

  const clickTab = async (label) => {
    await evaluate(`[...document.querySelectorAll('.tabs button')].find((b) => b.innerText === ${JSON.stringify(label)})?.click()`)
    await sleep(900)
  }

  state.tabs = await evaluate(`JSON.stringify(
    [...document.querySelectorAll('.tabs button')].map((el) => el.innerText)
  )`)

  // Direct switch between two live-editor panels reuses the component; the
  // new stage must still load.
  await clickTab('Instructions')
  state.instruct = await evaluate(`JSON.stringify({
    file: document.querySelector('.docbar .file')?.innerText,
    editor: Boolean(document.querySelector('.cm-editor')),
  })`)
  await clickTab('ScratchPad')
  state.directScratchpad = await evaluate(`JSON.stringify({
    file: document.querySelector('.docbar .file')?.innerText,
    editor: Boolean(document.querySelector('.cm-editor')),
    loading: (document.querySelector('.state')?.innerText ?? '').includes('Loading'),
  })`)
  await clickTab('Decisions')

  state.initial = await evaluate(`JSON.stringify({
    groups: [...document.querySelectorAll('.group-head h4')].map((el) => el.innerText),
    surpriseRows: document.querySelectorAll('.group:nth-child(1) tbody tr').length,
    decisionRows: document.querySelectorAll('.group:nth-child(2) tbody tr').length,
    composerKind: document.querySelector('.kind button.active')?.innerText,
    signDisabled: [...document.querySelectorAll('.composer .primary')][0]?.disabled,
    logHasSurprise: (document.querySelector('.log-body')?.innerText ?? '').includes('Surprise'),
  })`)

  await evaluate(`(() => {
    const el = document.querySelector('.composer textarea')
    const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
    setter.call(el, 'The wall-clock drift on M2 was larger than the reported error bar.')
    el.dispatchEvent(new Event('input', { bubbles: true }))
  })()`)
  await sleep(250)
  state.ready = await evaluate(`JSON.stringify({
    signDisabled: [...document.querySelectorAll('.composer .primary')][0]?.disabled,
  })`)

  await evaluate("document.querySelector('.composer .primary')?.click()")
  await sleep(900)
  state.added = await evaluate(`JSON.stringify({
    surpriseRows: document.querySelectorAll('.group:nth-child(1) tbody tr').length,
    notice: document.querySelector('.composer .ok-text')?.innerText ?? null,
    logHasDrift: (document.querySelector('.log-body')?.innerText ?? '').includes('wall-clock drift'),
  })`)

  await evaluate("[...document.querySelectorAll('.composer .ghost')].find((b) => b.innerText.includes('Ask agent'))?.click()")
  await sleep(1700)
  state.drafted = await evaluate(`JSON.stringify({
    text: document.querySelector('.composer textarea')?.value,
    notice: document.querySelector('.composer .ok-text')?.innerText ?? null,
  })`)

  const shot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out, Buffer.from(shot.data, 'base64'))

  await clickTab('ScratchPad')
  state.scratchpad = await evaluate(`JSON.stringify({
    file: document.querySelector('.docbar .file')?.innerText,
    editor: Boolean(document.querySelector('.cm-editor')),
    live: Boolean(document.querySelector('.cm-lp-h2')),
  })`)

  await clickTab('Dashboard')
  state.dashboard = await evaluate(`JSON.stringify({
    src: document.querySelector('.dashboard iframe')?.getAttribute('src'),
    title: (() => { try { return document.querySelector('.dashboard iframe')?.contentDocument?.title ?? null } catch { return null } })(),
    hasPlot: (() => { try { return Boolean(document.querySelector('.dashboard iframe')?.contentDocument?.querySelector('iframe')) } catch { return false } })(),
  })`)

  await clickTab('Results')
  state.results = await evaluate(`JSON.stringify({
    file: document.querySelector('.docbar .file')?.innerText,
    live: Boolean(document.querySelector('.cm-editor')),
    provenance: Boolean(document.querySelector('.pane.report .provenance')),
    figures: document.querySelectorAll('.pane.report .figures > li').length,
  })`)

  await clickTab('Draft')
  state.draft = await evaluate(`JSON.stringify({
    split: Boolean(document.querySelector('.split')),
    preview: Boolean(document.querySelector('.qmd-body')),
  })`)

  console.log(JSON.stringify(state, null, 1))
  socket.close()
  process.exit(0)
}

if (process.env.QA_SETTINGS === '1') {
  const state = {}

  await evaluate("document.querySelector('.settings')?.click()")
  await sleep(500)
  state.opened = await evaluate(`JSON.stringify({
    open: Boolean(document.querySelector('[role=dialog][aria-label=Settings]')),
    values: [...document.querySelectorAll('.settings-value, .row .value')].map((el) => el.innerText),
    ranges: document.querySelectorAll('.panel input[type=range]').length,
    checks: document.querySelectorAll('.panel input[type=checkbox]').length,
  })`)

  const setRange = async (index, value) => {
    await evaluate(`(() => {
      const el = document.querySelectorAll('.panel input[type=range]')[${index}]
      el.value = ${JSON.stringify(String(value))}
      el.dispatchEvent(new Event('input', { bubbles: true }))
    })()`)
    await sleep(250)
  }

  // 0 = size, 1 = editor width, 2 = preview width, 3 = sidebar, 4 = split
  await setRange(1, 56)
  await setRange(2, 34)
  state.widths = await evaluate(`JSON.stringify({
    editorVar: getComputedStyle(document.documentElement).getPropertyValue('--editor-width').trim(),
    previewVar: getComputedStyle(document.documentElement).getPropertyValue('--preview-width').trim(),
    editorMax: getComputedStyle(document.querySelector('.cm-scroller')).maxWidth,
    previewMax: getComputedStyle(document.querySelector('.qmd-body')).maxWidth,
    values: [...document.querySelectorAll('.row .value')].map((el) => el.innerText),
  })`)

  await evaluate("document.querySelectorAll('.panel input[type=checkbox]')[0].click()")
  await sleep(250)
  state.full = await evaluate(`JSON.stringify({
    editorVar: getComputedStyle(document.documentElement).getPropertyValue('--editor-width').trim(),
    disabled: document.querySelectorAll('.panel input[type=range]')[1].disabled,
    stored: localStorage.getItem('numtac.editorFull'),
  })`)

  const shot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out, Buffer.from(shot.data, 'base64'))

  await evaluate("[...document.querySelectorAll('.panel button')].find((b) => b.innerText === 'Reset text')?.click()")
  await sleep(350)
  state.reset = await evaluate(`JSON.stringify({
    font: getComputedStyle(document.documentElement).getPropertyValue('--doc-font').trim(),
    editorVar: getComputedStyle(document.documentElement).getPropertyValue('--editor-width').trim(),
    previewVar: getComputedStyle(document.documentElement).getPropertyValue('--preview-width').trim(),
    full: document.querySelectorAll('.panel input[type=checkbox]')[0].checked,
  })`)

  console.log(JSON.stringify(state, null, 1))
  socket.close()
  process.exit(0)
}

if (process.env.QA_LAYOUT === '1') {
  const state = {}

  const readLayout = () => evaluate(`JSON.stringify({
    docFont: getComputedStyle(document.documentElement).getPropertyValue('--doc-font').trim(),
    editorFont: getComputedStyle(document.querySelector('.cm-editor')).fontSize,
    previewFont: getComputedStyle(document.querySelector('.qmd-body')).fontSize,
    split: getComputedStyle(document.querySelector('.split')).gridTemplateColumns,
    body: getComputedStyle(document.querySelector('.body')).gridTemplateColumns,
    stored: localStorage.getItem('numtac.fontSize'),
  })`)

  state.initial = await readLayout()

  await evaluate("[...document.querySelectorAll('.fontsize .step')].find((b) => b.innerText === 'A+')?.click()")
  await sleep(200)
  await evaluate("[...document.querySelectorAll('.fontsize .step')].find((b) => b.innerText === 'A+')?.click()")
  await sleep(300)
  state.bigger = await readLayout()

  await evaluate("document.querySelector('.fontsize .value')?.click()")
  await sleep(300)
  state.reset = await readLayout()

  const drag = async (selector, fraction) => {
    const geometry = await evaluate(`(() => {
      const gutter = document.querySelector(${JSON.stringify(selector)})
      const container = gutter?.parentElement
      if (!gutter || !container) return null
      const g = gutter.getBoundingClientRect()
      const c = container.getBoundingClientRect()
      return { x: Math.round(g.left + g.width / 2), y: Math.round(g.top + g.height / 2), left: c.left, width: c.width }
    })()`)
    if (!geometry) throw new Error('no gutter for ' + selector)
    const target = Math.round(geometry.left + geometry.width * fraction)
    await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: geometry.x, y: geometry.y, button: 'left', clickCount: 1 })
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: target, y: geometry.y, button: 'left', buttons: 1 })
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: target + 1, y: geometry.y, button: 'left', buttons: 1 })
    await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: target + 1, y: geometry.y, button: 'left', clickCount: 1 })
    await sleep(350)
  }

  await drag('.split > .gutter', 0.72)
  state.splitDragged = await readLayout()

  await drag('.body > .gutter', 0.25)
  state.sidebarDragged = await evaluate(`JSON.stringify({
    body: getComputedStyle(document.querySelector('.body')).gridTemplateColumns,
    stored: localStorage.getItem('numtac.sidebarWidth'),
  })`)

  const shot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out, Buffer.from(shot.data, 'base64'))

  console.log(JSON.stringify(state, null, 1))
  socket.close()
  process.exit(0)
}

if (process.env.QA_PLOT === '1') {
  const state = {}

  await evaluate("document.querySelector('.plot-trigger')?.click()")
  await sleep(800)
  state.picker = await evaluate(`JSON.stringify({
    open: Boolean(document.querySelector('.plot-pop')),
    entries: [...document.querySelectorAll('.plot-list .plot-name')].map((el) => el.innerText),
    sizes: [...document.querySelectorAll('.plot-list .plot-size')].map((el) => el.innerText),
    foot: document.querySelector('.plot-foot')?.innerText,
  })`)

  await evaluate("document.querySelector('.plot-list button')?.click()")
  await sleep(2000)
  state.inserted = await evaluate(`JSON.stringify({
    closed: !document.querySelector('.plot-pop'),
    figures: document.querySelectorAll('.cm-lp-figure').length,
    iframe: document.querySelector('.cm-lp-figure iframe')?.getAttribute('src') ?? null,
    caption: document.querySelector('.cm-lp-figure figcaption')?.innerText ?? null,
    editButton: Boolean(document.querySelector('.cm-lp-figure-edit')),
    dirty: Boolean(document.querySelector('.dirty')),
    bytes: document.querySelector('.docbar .meta')?.innerText,
  })`)
  state.buffer = await evaluate(
    "JSON.stringify((window.__NUMTAC_DEMO__?.buffer('chapter-01', 'instruct') ?? '').split('\\n').filter((line) => line.includes('velocity-profile')).join('\\n'))",
  )

  const shot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out, Buffer.from(shot.data, 'base64'))

  // The edit affordance reveals the markdown source on that line.
  await evaluate("document.querySelector('.cm-lp-figure-edit')?.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }))")
  await sleep(500)
  state.editing = await evaluate(`JSON.stringify({
    figures: document.querySelectorAll('.cm-lp-figure').length,
    rawVisible: (document.querySelector('.cm-content')?.innerText ?? '').includes('plots/velocity-profile.html'),
  })`)

  console.log(JSON.stringify(state, null, 1))
  socket.close()
  process.exit(0)
}

if (process.env.QA_MATH === '1') {
  const state = {}
  const clickAt = async (expression) => {
    const point = await evaluate(`(() => {
      const el = ${expression}
      if (!el) return null
      const r = el.getBoundingClientRect()
      return { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) }
    })()`)
    if (!point) throw new Error('no element for ' + expression)
    await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: point.x, y: point.y, button: 'left', clickCount: 1 })
    await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: point.x, y: point.y, button: 'left', clickCount: 1 })
    await sleep(400)
  }

  state.rendered = await evaluate(`JSON.stringify({
    inline: document.querySelectorAll('.cm-lp-math').length,
    display: document.querySelectorAll('.cm-lp-math-block').length,
    katexInline: document.querySelectorAll('.cm-lp-math .katex').length,
    katexDisplay: document.querySelectorAll('.cm-lp-math-block .katex').length,
    title: document.querySelector('.cm-lp-math-block')?.getAttribute('title'),
  })`)

  // Click the inline equation in the Problem paragraph.
  await clickAt("document.querySelector('.cm-lp-math')")
  state.inlineEditor = await evaluate(`JSON.stringify({
    open: Boolean(document.querySelector('.math-pop')),
    title: document.querySelector('.math-pop .title')?.innerText,
    badge: document.querySelector('.math-pop .badge')?.innerText,
    tex: document.querySelector('.math-pop textarea')?.value,
    preview: document.querySelectorAll('.math-pop .preview .katex').length,
  })`)

  await evaluate(`(() => {
    const el = document.querySelector('.math-pop textarea')
    const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
    setter.call(el, ${JSON.stringify('Re_\\tau = 395')})
    el.dispatchEvent(new Event('input', { bubbles: true }))
  })()`)
  await sleep(300)
  state.typed = await evaluate(`JSON.stringify({
    value: document.querySelector('.math-pop textarea')?.value,
    preview: document.querySelector('.math-pop .preview .katex')?.innerText?.slice(0, 40) ?? null,
  })`)

  const shot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out, Buffer.from(shot.data, 'base64'))

  await evaluate("[...document.querySelectorAll('.math-pop .primary')].find((b) => b.innerText === 'Apply')?.click()")
  await sleep(500)
  state.applied = await evaluate(`JSON.stringify({
    closed: !document.querySelector('.math-pop'),
    inline: document.querySelectorAll('.cm-lp-math').length,
  })`)

  // Re-open it: the source must now hold the edited LaTeX.
  await clickAt("document.querySelector('.cm-lp-math')")
  state.reopened = await evaluate(`JSON.stringify({
    tex: document.querySelector('.math-pop textarea')?.value,
    badge: document.querySelector('.math-pop .badge')?.innerText,
  })`)
  await evaluate("[...document.querySelectorAll('.math-pop .ghost')].find((b) => b.innerText === 'Cancel')?.click()")
  await sleep(300)

  // Display equation: click the block widget.
  await clickAt("document.querySelector('.cm-lp-math-block')")
  state.displayEditor = await evaluate(`JSON.stringify({
    title: document.querySelector('.math-pop .title')?.innerText,
    badge: document.querySelector('.math-pop .badge')?.innerText,
    tex: (document.querySelector('.math-pop textarea')?.value ?? '').slice(0, 60),
  })`)
  await evaluate("[...document.querySelectorAll('.math-pop .ghost')].find((b) => b.innerText === 'Cancel')?.click()")
  await sleep(300)

  // Create a new inline equation from the toolbar.
  await evaluate("document.querySelector('.math-trigger')?.click()")
  await sleep(400)
  state.creating = await evaluate(`JSON.stringify({
    title: document.querySelector('.math-pop .title')?.innerText,
    tex: document.querySelector('.math-pop textarea')?.value,
    remove: Boolean(document.querySelector('.math-pop .remove')),
  })`)
  await evaluate(`(() => {
    const el = document.querySelector('.math-pop textarea')
    const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
    setter.call(el, ${JSON.stringify('\\alpha + \\beta')})
    el.dispatchEvent(new Event('input', { bubbles: true }))
  })()`)
  await sleep(250)
  await evaluate("[...document.querySelectorAll('.math-pop .primary')].find((b) => b.innerText === 'Apply')?.click()")
  await sleep(500)
  state.created = await evaluate(`JSON.stringify({
    closed: !document.querySelector('.math-pop'),
    inline: document.querySelectorAll('.cm-lp-math').length,
  })`)

  // Toggle the edited equation to display: it must become a block widget.
  await clickAt("document.querySelector('.cm-lp-math')")
  await evaluate("document.querySelector('.math-pop .badge')?.click()")
  await sleep(250)
  state.toggle = await evaluate("document.querySelector('.math-pop .badge')?.innerText")
  await evaluate("[...document.querySelectorAll('.math-pop .primary')].find((b) => b.innerText === 'Apply')?.click()")
  await sleep(600)
  state.displayed = await evaluate(`JSON.stringify({
    inline: document.querySelectorAll('.cm-lp-math').length,
    display: document.querySelectorAll('.cm-lp-math-block').length,
  })`)

  state.source = await evaluate(
    "JSON.stringify(window.__NUMTAC_DEMO__?.buffer('chapter-01', 'instruct') ?? null)",
  )

  const shot2 = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out.replace(/\.png$/, '-after.png'), Buffer.from(shot2.data, 'base64'))

  console.log(JSON.stringify(state, null, 1))
  socket.close()
  process.exit(0)
}

if (process.env.QA_INSTRUCT === '1') {
  const state = {}

  state.live = await evaluate(`JSON.stringify({
    instruct: Boolean(document.querySelector('.instruct')),
    split: Boolean(document.querySelector('.split')),
    h1: document.querySelectorAll('.cm-lp-h1').length,
    h2: document.querySelectorAll('.cm-lp-h2').length,
    code: document.querySelectorAll('.cm-lp-code').length,
    strong: document.querySelectorAll('.cm-lp-strong').length,
    math: document.querySelectorAll('.cm-lp-math').length,
    visibleText: (document.querySelector('.cm-content')?.innerText ?? '').slice(0, 120),
  })`)

  // Put the caret on the "Deliverables" list (line 19) by clicking it.
  const point = await evaluate(`(() => {
    const lines = [...document.querySelectorAll('.cm-line')]
    const line = lines.find((el) => el.innerText.includes('draft.qmd')) ?? lines[lines.length - 1]
    const rect = line.getBoundingClientRect()
    return { x: Math.round(rect.left + 60), y: Math.round(rect.top + rect.height / 2) }
  })()`)
  await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: point.x, y: point.y, button: 'left', clickCount: 1 })
  await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: point.x, y: point.y, button: 'left', clickCount: 1 })
  await sleep(400)

  await evaluate("document.querySelector('.agent-trigger')?.click()")
  await sleep(500)
  state.popover = await evaluate(`JSON.stringify({
    open: Boolean(document.querySelector('.agent-pop')),
    title: document.querySelector('.pop-title')?.innerText,
    anchor: (() => { const el = document.querySelector('.agent-pop'); if (!el) return null; const r = el.getBoundingClientRect(); return { left: Math.round(r.left), top: Math.round(r.top), inViewport: r.bottom <= innerHeight } })(),
    buttonDisabled: document.querySelector('.agent-pop .primary')?.disabled,
  })`)

  const popShot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out.replace(/\.png$/, '-pop.png'), Buffer.from(popShot.data, 'base64'))

  await evaluate(`(() => {
    const el = document.querySelector('.agent-pop textarea')
    const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
    setter.call(el, 'Add a short paragraph explaining why Re_tau = 180 is the baseline.')
    el.dispatchEvent(new Event('input', { bubbles: true }))
  })()`)
  await sleep(250)
  state.ready = await evaluate(`JSON.stringify({
    buttonDisabled: document.querySelector('.agent-pop .primary')?.disabled,
    button: document.querySelector('.agent-pop .primary')?.innerText,
  })`)

  await evaluate("document.querySelector('.agent-pop .primary')?.click()")
  await sleep(400)
  state.drafting = await evaluate(`JSON.stringify({
    button: document.querySelector('.agent-pop .primary')?.innerText,
    hint: document.querySelector('.pop-hint')?.innerText,
    readOnly: Boolean(document.querySelector('.cm-content[contenteditable=false]')),
  })`)

  await sleep(2200)
  state.done = await evaluate(`JSON.stringify({
    popover: Boolean(document.querySelector('.agent-pop')),
    notice: document.querySelector('.banner')?.innerText ?? null,
    dirty: Boolean(document.querySelector('.dirty')),
    inserted: (document.querySelector('.cm-content')?.innerText ?? '').includes('Why'),
    h2: document.querySelectorAll('.cm-lp-h2').length,
    math: document.querySelectorAll('.cm-lp-math').length,
    bytes: document.querySelector('.docbar .meta')?.innerText,
  })`)

  const shot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out, Buffer.from(shot.data, 'base64'))
  console.log(JSON.stringify(state, null, 1))

  // The signed decision and the insert block must be in the decisions log.
  await evaluate("[...document.querySelectorAll('button')].find((b) => b.innerText === 'Workbench')?.click()")
  await sleep(1200)
  state.log = await evaluate(`JSON.stringify({
    decisions: document.querySelector('.decisions .count')?.innerText,
    signed: [...document.querySelectorAll('tbody .status')].filter((el) => el.innerText === 'SIGNED').length,
    hasInsert: (document.querySelector('.log-body')?.innerText ?? '').includes('Inserted at the cursor'),
    bytes: document.querySelector('.log .meta')?.innerText,
  })`)
  console.log(JSON.stringify(state.log, null, 1))

  socket.close()
  process.exit(0)
}

if (process.env.QA_AGENT === '1') {
  const state = {}

  await evaluate("document.querySelector('.agent')?.click()")
  await sleep(900)
  state.opened = await evaluate(`JSON.stringify({
    dialog: Boolean(document.querySelector('[role=dialog]')),
    files: [...document.querySelectorAll('.files code')].map((el) => el.innerText),
    sizes: [...document.querySelectorAll('.files .bytes')].map((el) => el.innerText),
    total: document.querySelector('.brief .meta')?.innerText,
    buttonDisabled: document.querySelector('.send-row .primary')?.disabled,
  })`)

  await evaluate(`(() => {
    const el = document.querySelector('#agent-task')
    const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
    setter.call(el, 'Read results.qmd and tell me which dump files it cites. Do not modify anything.')
    el.dispatchEvent(new Event('input', { bubbles: true }))
  })()`)
  await sleep(250)
  state.ready = await evaluate(`JSON.stringify({
    buttonDisabled: document.querySelector('.send-row .primary')?.disabled,
    button: document.querySelector('.send-row .primary')?.innerText,
  })`)

  await evaluate("document.querySelector('.send-row .primary')?.click()")
  await sleep(400)
  state.running = await evaluate(`JSON.stringify({
    spinner: Boolean(document.querySelector('.spinner')),
    button: document.querySelector('.send-row .primary')?.innerText,
    meta: document.querySelector('.send-row .meta')?.innerText,
  })`)

  await sleep(2600)
  state.done = await evaluate(`JSON.stringify({
    outcome: document.querySelector('.outcome')?.innerText,
    tools: [...document.querySelectorAll('.result tbody tr td:first-child')].map((el) => el.innerText),
    calls: document.querySelectorAll('.result tbody tr').length,
    output: (document.querySelector('.output')?.innerText ?? '').slice(0, 120),
    stillRunning: Boolean(document.querySelector('.spinner')),
  })`)

  const shot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out, Buffer.from(shot.data, 'base64'))
  console.log(JSON.stringify(state, null, 1))

  await evaluate("[...document.querySelectorAll('button')].find((b) => b.innerText === 'Open decisions log')?.click()")
  await sleep(900)
  state.log = await evaluate(`JSON.stringify({
    stage: document.querySelector('.file')?.innerText,
    bytes: document.querySelector('.log .meta')?.innerText,
    hasAgent: (document.querySelector('.log-body')?.innerText ?? '').includes('Agent'),
    hasCalls: (document.querySelector('.log-body')?.innerText ?? '').includes('tool-calls'),
    decisions: document.querySelector('.decisions .count')?.innerText,
  })`)
  console.log(JSON.stringify(state.log, null, 1))

  const logShot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out.replace(/\.png$/, '-log.png'), Buffer.from(logShot.data, 'base64'))

  socket.close()
  process.exit(0)
}

if (process.env.QA_WORKBENCH === '1') {
  const state = {}

  await evaluate("document.querySelector('.pick')?.click()")
  await sleep(300)
  state.before = await evaluate(`JSON.stringify({
    runDisabled: document.querySelector('.run')?.disabled,
    hint: document.querySelector('.hint')?.innerText,
    status: document.querySelector('tbody tr .status')?.innerText,
  })`)

  await evaluate("[...document.querySelectorAll('.actions button')].find((b) => b.innerText === 'Sign')?.click()")
  await sleep(1200)
  state.afterSign = await evaluate(`JSON.stringify({
    runDisabled: document.querySelector('.run')?.disabled,
    hint: document.querySelector('.hint')?.innerText,
    status: document.querySelector('tbody tr .status')?.innerText,
    verified: Boolean(document.querySelector('tbody tr .tick')),
    banner: document.querySelector('.banner')?.innerText ?? null,
  })`)

  await evaluate("document.querySelector('.run')?.click()")
  await sleep(1500)
  state.afterRun = await evaluate(`JSON.stringify({
    banner: document.querySelector('.banner')?.innerText ?? null,
    logHasRun: (document.querySelector('.log-body')?.innerText ?? '').includes('NumTacStudio smoke test'),
    logBytes: document.querySelector('.log .meta')?.innerText ?? null,
  })`)

  console.log(JSON.stringify(state, null, 1))

  const shot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out, Buffer.from(shot.data, 'base64'))
  console.log(`screenshot: ${out}`)
  socket.close()
  process.exit(0)
}

if (process.env.QA_QUEUE === '1') {
  const state = {}

  const clickTab = async (label) =>
    evaluate(
      `[...document.querySelectorAll('.tabs button')].find((b) => b.innerText.includes(${JSON.stringify(label)}))?.click()`,
    )
  const rowFor = async (needle) =>
    evaluate(`(() => {
      const row = [...document.querySelectorAll('tbody tr')]
        .find((tr) => tr.innerText.includes(${JSON.stringify(needle)}))
      if (!row) return null
      return {
        text: row.innerText.replace(/\\s+/g, ' ').trim(),
        status: row.querySelector('.status')?.innerText ?? null,
        signature: row.children[4]?.innerText ?? null,
        exec: row.querySelector('.history-btn')?.innerText.trim() ?? null,
        actions: [...row.querySelectorAll('.actions button')].map((b) => b.innerText.trim()),
      }
    })()`)

  await clickTab('Decisions')
  await sleep(700)

  state.unverified = await evaluate(`(() => {
    const row = [...document.querySelectorAll('tbody tr')]
      .find((tr) => tr.innerText.includes('Increase the domain length'))
    if (!row) return null
    const sign = [...row.querySelectorAll('.actions button')]
      .find((b) => b.innerText.trim() === 'Sign')
    return {
      status: row.querySelector('.status')?.innerText ?? null,
      verified: row.querySelector('.tick') !== null,
      signDisabled: sign?.disabled ?? null,
    }
  })()`)

  await evaluate(`(() => {
    const textarea = document.querySelector('.composer textarea')
    if (!textarea) return false
    textarea.focus()
    const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
    setter.call(textarea, 'Rerun the mesh at Re_tau = 395')
    textarea.dispatchEvent(new Event('input', { bubbles: true }))
    return true
  })()`)
  await sleep(150)
  await evaluate(
    `[...document.querySelectorAll('.composer-actions button')].find((b) => b.innerText.includes('Add proposal'))?.click()`,
  )
  await sleep(700)

  state.proposed = await rowFor('Rerun the mesh at Re_tau = 395')
  state.proposedExecute = await evaluate(
    `[...document.querySelectorAll('.panel-head button')].find((b) => b.innerText.includes('EXECUTE'))?.innerText ?? null`,
  )

  await evaluate(`(() => {
    const row = [...document.querySelectorAll('tbody tr')]
      .find((tr) => tr.innerText.includes('Rerun the mesh at Re_tau = 395'))
    const sign = [...(row?.querySelectorAll('.actions button') ?? [])]
      .find((b) => b.innerText.trim() === 'Sign')
    sign?.click()
  })()`)
  await sleep(700)

  state.signed = await rowFor('Rerun the mesh at Re_tau = 395')
  state.signedExecute = await evaluate(
    `[...document.querySelectorAll('.panel-head button')].find((b) => b.innerText.includes('EXECUTE'))?.innerText ?? null`,
  )

  await evaluate(
    `[...document.querySelectorAll('.panel-head button')].find((b) => b.innerText.includes('EXECUTE'))?.click()`,
  )
  await sleep(500)
  state.running = await evaluate(`JSON.stringify({
    button: [...document.querySelectorAll('.panel-head button')].find((b) => b.innerText.includes('EXECUTING'))?.innerText ?? null,
    hint: document.querySelector('.panel-head .hint')?.innerText ?? null,
  })`)

  await sleep(1900)
  state.executed = await rowFor('Rerun the mesh at Re_tau = 395')
  state.executedExecute = await evaluate(
    `[...document.querySelectorAll('.panel-head button')].find((b) => b.innerText.includes('EXECUTE'))?.innerText ?? null`,
  )

  await evaluate(`(() => {
    const row = [...document.querySelectorAll('tbody tr')]
      .find((tr) => tr.innerText.includes('Rerun the mesh at Re_tau = 395'))
    row?.querySelector('.history-btn')?.click()
  })()`)
  await sleep(500)
  state.history = await evaluate(`JSON.stringify({
    entries: document.querySelectorAll('.exec-list .exec').length,
    kind: document.querySelector('.exec .kind')?.innerText ?? null,
    status: document.querySelector('.exec .status')?.innerText ?? null,
    output: document.querySelector('.exec .output')?.innerText.replace(/\\s+/g, ' ').trim() ?? null,
    tools: document.querySelector('.exec .tools summary')?.innerText ?? null,
  })`)

  console.log(JSON.stringify(state, null, 1))
  const shot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out, Buffer.from(shot.data, 'base64'))
  console.log(`screenshot: ${out}`)
  socket.close()
  process.exit(0)
}

if (process.env.QA_CHAT === '1') {
  const state = {}

  await evaluate(
    `[...document.querySelectorAll('.tabs button')].find((b) => b.innerText.includes('ScratchPad'))?.click()`,
  )
  await sleep(700)
  await evaluate(
    `[...document.querySelectorAll('.mode-tabs button')].find((b) => b.innerText.includes('Chat'))?.click()`,
  )
  await sleep(400)

  state.empty = await evaluate(`JSON.stringify({
    tabs: [...document.querySelectorAll('.mode-tabs button')].map((el) => el.innerText.trim()),
    hint: document.querySelector('.chat-head .hint')?.innerText ?? null,
    empty: document.querySelector('.empty')?.innerText.replace(/\\s+/g, ' ').trim() ?? null,
    hasAgentSelect: Boolean(document.querySelector('.chat-head select')),
  })`)

  await evaluate(`(() => {
    const textarea = document.querySelector('.composer textarea')
    if (!textarea) return false
    textarea.focus()
    const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
    setter.call(textarea, 'What is the mesh size?')
    textarea.dispatchEvent(new Event('input', { bubbles: true }))
    return true
  })()`)
  await sleep(150)
  state.composer = await evaluate(`JSON.stringify({
    value: document.querySelector('.composer textarea')?.value ?? null,
    sendDisabled: document.querySelector('.composer .primary')?.disabled ?? null,
  })`)

  await evaluate("document.querySelector('.composer .primary')?.click()")
  await sleep(450)
  state.thinking = await evaluate(`JSON.stringify({
    thinking: Boolean(document.querySelector('.thinking')),
    user: document.querySelector('.bubble.user')?.innerText ?? null,
  })`)

  await sleep(1800)
  state.reply = await evaluate(`JSON.stringify({
    thinking: Boolean(document.querySelector('.thinking')),
    user: document.querySelector('.bubble.user')?.innerText ?? null,
    assistant: document.querySelector('.bubble.assistant')?.innerText.replace(/\\s+/g, ' ').trim() ?? null,
    signed: document.querySelector('.signed')?.innerText ?? null,
    tools: document.querySelector('.tools summary')?.innerText ?? null,
  })`)

  const shot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out, Buffer.from(shot.data, 'base64'))

  await evaluate("document.querySelector('.signed')?.click()")
  await sleep(600)
  state.decisions = await evaluate(`JSON.stringify({
    stage: document.querySelector('.decisions-stage') !== null,
    buildAgent: [...document.querySelectorAll('button')].some((el) => el.innerText.includes('Build agent')),
    globalAgent: [...document.querySelectorAll('button')].some((el) => el.innerText.trim() === 'Agent…'),
  })`)

  console.log(JSON.stringify(state, null, 1))
  console.log(`screenshot: ${out}`)
  socket.close()
  process.exit(0)
}

if (process.env.QA_FIX === '1') {
  const picked = await evaluate(`(() => {
    const select = document.querySelector('.fix select')
    if (!select) return 'no select'
    select.value = 'data/re180-profile.csv'
    select.dispatchEvent(new Event('change', { bubbles: true }))
    return 'selected'
  })()`)
  await sleep(300)
  await evaluate("document.querySelector('.fix button')?.click()")
  await sleep(600)

  const state = await evaluate(`JSON.stringify({
    picked: ${JSON.stringify(picked)},
    dirty: Boolean(document.querySelector('.dirty')),
    docbar: document.querySelector('.docbar')?.innerText.replace(/\\s+/g, ' ').trim(),
    bufferHasFix: (document.querySelector('.cm-content')?.innerText ?? '').includes('data: \\\`data/re180-profile.csv\\\`'),
  })`)
  console.log(state)

  const shot = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(out, Buffer.from(shot.data, 'base64'))
  console.log(`screenshot: ${out}`)
  socket.close()
  process.exit(0)
}

await evaluate("document.querySelector('.cm-content')?.focus()")
await sleep(150)
await evaluate(
  `document.execCommand('insertText', false, ${JSON.stringify(text)})`,
)
await sleep(700)

const state = await evaluate(`JSON.stringify({
  docbar: document.querySelector('.docbar')?.innerText.replace(/\\s+/g, ' ').trim(),
  heading: document.querySelector('.qmd-body h2')?.innerText,
  dirty: Boolean(document.querySelector('.dirty')),
  saveDisabled: document.querySelector('.save')?.disabled ?? null,
  editorHasText: (document.querySelector('.cm-content')?.innerText ?? '').includes(${JSON.stringify(text.trim())}),
})`)

console.log(state)

if (process.env.QA_SAVE === '1') {
  await evaluate("document.querySelector('.save')?.click()")
  await sleep(800)
  const saved = await evaluate(`JSON.stringify({
    docbar: document.querySelector('.docbar')?.innerText.replace(/\\s+/g, ' ').trim(),
    dirty: Boolean(document.querySelector('.dirty')),
    notice: document.querySelector('.ok')?.innerText ?? null,
    saveDisabled: document.querySelector('.save')?.disabled ?? null,
    error: document.querySelector('.doc-error')?.innerText ?? null,
  })`)
  console.log(saved)
}

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log(`screenshot: ${out}`)

socket.close()
