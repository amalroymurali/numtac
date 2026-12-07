// QA helper: checks the editor outline pane against the demo harness.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=scratchpad" &
//   node tools/qa-outline.mjs /tmp/outline.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'qa-outline.png'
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
  return result.result?.value
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=scratchpad`,
})
await sleep(2500)

const documentText = [
  '---',
  'title: Outline QA',
  '---',
  '',
  '# Top',
  'intro',
  '## Child A',
  '### Grandchild',
  '#### Deep',
  '##### Deeper',
  '###### Deepest',
  '```md',
  '# Not a heading',
  '```',
  '## Child B',
  '# Second top',
  '## Second child',
  '',
].join('\n')

await evaluate(`(() => {
  const content = document.querySelector('.cm-content')
  if (!content) throw new Error('the editor is missing')
  content.focus()
  document.execCommand('selectAll')
  document.execCommand('insertText', false, ${JSON.stringify(documentText)})
})()`)
await sleep(900)

const text = await evaluate(`document.querySelector('.outline')?.innerText ?? ''`)
for (const label of ['Top', 'Child A', 'Grandchild', 'Deep', 'Deeper', 'Deepest', 'Child B', 'Second top', 'Second child']) {
  assert.ok(text.includes(label), `the outline is missing ${label}`)
}
assert.ok(!text.includes('Not a heading'), 'a fenced code heading leaked into the outline')
assert.ok(text.includes('H6'), 'the outline should show all heading levels')
assert.ok(text.includes('Collapse all'), 'the Collapse all button is missing')

await evaluate(`document.querySelector('.collapse-all').click()`)
await sleep(300)
const collapsed = await evaluate(`document.querySelector('.outline')?.innerText ?? ''`)
assert.ok(collapsed.includes('Top'), 'the root heading disappeared')
assert.ok(collapsed.includes('Second top'), 'the second root heading disappeared')
assert.ok(!collapsed.includes('Grandchild'), 'Collapse all left a child visible')
assert.ok(collapsed.includes('Expand all'), 'the button did not switch to Expand all')

await evaluate(`document.querySelector('.collapse-all').click()`)
await sleep(300)
const expanded = await evaluate(`document.querySelector('.outline')?.innerText ?? ''`)
assert.ok(expanded.includes('Grandchild'), 'Expand all did not restore the children')

await evaluate(`(() => {
  const label = [...document.querySelectorAll('.outline .label')]
    .find((candidate) => candidate.innerText.includes('Second top'))
  if (!label) throw new Error('Second top is missing')
  label.click()
})()`)
await sleep(300)
const active = await evaluate(`document.querySelector('.outline .label.active')?.innerText ?? ''`)
assert.ok(active.includes('Second top'), 'clicking a heading did not mark it active')

await evaluate(`document.querySelector('.outline-toggle').click()`)
await sleep(250)
assert.equal(
  await evaluate(`document.querySelector('.outline') ? 'present' : 'hidden'`),
  'hidden',
  'the outline toggle did not hide the pane',
)
await evaluate(`document.querySelector('.outline-toggle').click()`)
await sleep(250)
assert.equal(
  await evaluate(`document.querySelector('.outline') ? 'present' : 'hidden'`),
  'present',
  'the outline toggle did not restore the pane',
)

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log('outline: 9 headings, H1–H6, fenced heading ignored')
console.log('collapse all / expand all: ok')
console.log('click to jump + active highlight: ok')
console.log('pane toggle: ok')
console.log(`screenshot: ${out}`)
socket.close()
