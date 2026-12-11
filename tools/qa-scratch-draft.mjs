// QA helper: New decision opens the ScratchPad with a What/Why template, and
// Push as proposal creates an UNSIGNED proposal and lands on Decisions.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=decisions" &
//   node tools/qa-scratch-draft.mjs /tmp/scratch-draft.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'scratch-draft.png'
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

const activeStage = () =>
  evaluate(`document.querySelector('[data-stage][aria-selected="true"]')?.dataset.stage ?? null`)
const editorText = () => evaluate(`document.querySelector('.cm-content')?.innerText ?? ''`)

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', { url: `${base}/demo.html?chapter=chapter-01&stage=decisions` })
await sleep(2500)

// New decision lands in the ScratchPad with the template.
await evaluate(
  `[...document.querySelectorAll('button')].find((b) => b.innerText.trim() === 'New decision')?.click()`,
)
await waitFor(
  `document.querySelector('[data-stage][aria-selected="true"]')?.dataset.stage === 'scratchpad'`,
  5_000,
  'the ScratchPad',
)
await waitFor(
  `(document.querySelector('.cm-content')?.innerText ?? '').includes('Decision draft')`,
  5_000,
  'the decision template',
)
const template = await editorText()
assert.match(template, /Decision draft/, 'the template has no heading')
assert.match(template, /What/, 'the template has no What section')
assert.match(template, /Why/, 'the template has no Why section')
assert.match(template, /Details/, 'the template has no Details section')

// The caret is under What, so typing fills it.
const what = 'Rerun the Re_tau = 395 sweep on the M3 mesh'
await evaluate(`document.querySelector('.cm-content')?.focus()`)
await send('Input.insertText', { text: what })
await sleep(300)
assert.match(await editorText(), new RegExp(what.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')), 'typing did not reach the What line')

// Push as proposal: unsigned, and we land on Decisions.
await evaluate(
  `[...document.querySelectorAll('button')].find((b) => b.innerText.includes('Push as proposal'))?.click()`,
)
await waitFor(
  `document.querySelector('[data-stage][aria-selected="true"]')?.dataset.stage === 'decisions'`,
  5_000,
  'the Decisions panel',
)
await waitFor(
  `Boolean([...document.querySelectorAll('tr[data-decision]')].find((row) => row.innerText.includes(${JSON.stringify(what)})))`,
  5_000,
  'the new proposal row',
)

const row = await evaluate(`(() => {
  const tr = [...document.querySelectorAll('tr[data-decision]')].find((r) => r.innerText.includes(${JSON.stringify(what)}))
  return JSON.stringify({
    status: tr?.querySelector('.status')?.innerText ?? null,
    signed: (tr?.innerText ?? '').includes('✓'),
    edit: [...tr?.querySelectorAll('button') ?? []].some((b) => b.innerText.trim() === 'Edit'),
  })
})()`)
const seen = JSON.parse(row)
assert.equal(seen.status, 'PROPOSED', 'the pushed proposal is not PROPOSED')
assert.ok(!seen.signed, 'the proposal was signed silently')
assert.ok(seen.edit, 'the unsigned proposal is not editable')

// The draft stays in the ScratchPad.
await evaluate(
  `[...document.querySelectorAll('[data-stage="scratchpad"]')][0]?.click()`,
)
await sleep(600)
assert.match(await editorText(), new RegExp(what.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')), 'the draft left the ScratchPad')

// A draft whose What text sits on the heading line — `### What Rerun …` — is
// still a draft. It used to parse as empty and leave the button silently dead.
const inline = 'Inline heading draft QA'
const doc = await evaluate(`window.__NUMTAC_DEMO__.doc('chapter-01::scratchpad')`)
assert.ok(doc, 'the ScratchPad fixture is missing')
const inlineDoc =
  `\n\n## Decision draft — inline\n\n### What ${inline}\n\n### Why written on the heading line\n` + doc
await evaluate(
  `window.__NUMTAC_DEMO__.externalEdit('chapter-01', 'scratchpad', ${JSON.stringify(inlineDoc)})`,
)
await waitFor(
  `(document.querySelector('.cm-content')?.innerText ?? '').includes(${JSON.stringify(inline)})`,
  5_000,
  'the inline draft to reach the editor',
)
await evaluate(
  `[...document.querySelectorAll('button')].find((b) => b.innerText.includes('Push as proposal'))?.click()`,
)
await waitFor(
  `document.querySelector('[data-stage][aria-selected="true"]')?.dataset.stage === 'decisions'`,
  5_000,
  'the Decisions panel after the inline push',
)
await waitFor(
  `Boolean([...document.querySelectorAll('tr[data-decision]')].find((row) => row.innerText.includes(${JSON.stringify(inline)})))`,
  5_000,
  'the inline draft proposal',
)

// A draft with no What says so in the panel instead of doing nothing.
await evaluate(`[...document.querySelectorAll('[data-stage="scratchpad"]')][0]?.click()`)
await sleep(600)
await evaluate(
  `window.__NUMTAC_DEMO__.externalEdit('chapter-01', 'scratchpad', ${JSON.stringify('\n\n## Decision draft — empty\n\n### What\n\n### Why nothing written yet\n')})`,
)
await waitFor(
  `(document.querySelector('.cm-content')?.innerText ?? '').includes('Decision draft — empty')`,
  5_000,
  'the empty draft',
)
await evaluate(
  `[...document.querySelectorAll('button')].find((b) => b.innerText.includes('Push as proposal'))?.click()`,
)
await waitFor(
  `[...document.querySelectorAll('.banner.warn')].some((b) => b.innerText.includes('Write a What line'))`,
  5_000,
  'a visible complaint about the empty What',
)
assert.equal(
  await evaluate(
    `document.querySelector('[data-stage][aria-selected="true"]')?.dataset.stage`,
  ),
  'scratchpad',
  'an empty draft should not leave the ScratchPad',
)

// A Details section is optional, signed with the decision and shown in the
// viewer.
await evaluate(`[...document.querySelectorAll('[data-stage="scratchpad"]')][0]?.click()`)
await sleep(600)
await evaluate(
  `window.__NUMTAC_DEMO__.externalEdit('chapter-01', 'scratchpad', ${JSON.stringify('\n\n## Decision draft\n\n### What Details QA\n\n### Why the mesh changed\n\n### Details\n\ndx = 2 mm, y+ = 0.6, 4 nodes x 192 ranks\n')})`,
)
await waitFor(
  `(document.querySelector('.cm-content')?.innerText ?? '').includes('Details QA')`,
  5_000,
  'the Details draft',
)
await evaluate(
  `[...document.querySelectorAll('button')].find((b) => b.innerText.includes('Push as proposal'))?.click()`,
)
await waitFor(
  `document.querySelector('[data-stage][aria-selected="true"]')?.dataset.stage === 'decisions'`,
  5_000,
  'the Decisions panel',
)
const detailsRow = `[...document.querySelectorAll('tr[data-decision]')].find((row) => row.innerText.includes('Details QA'))`
await waitFor(`Boolean(${detailsRow})`, 5_000, 'the Details proposal')
await evaluate(`${detailsRow}.querySelector('button.what')?.click()`)
await waitFor(`Boolean(document.querySelector('.log-dialog.viewer'))`, 3_000, 'the viewer')
const viewed = await evaluate(
  `document.querySelector('.log-dialog.viewer .viewer-body')?.innerText ?? ''`,
)
assert.match(viewed, /Details/, 'the viewer has no Details heading')
assert.match(viewed, /dx = 2 mm/, 'the Details text is missing from the viewer')
await evaluate(`document.querySelector('.log-dialog.viewer header .ghost')?.click()`)

const { data } = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(data, 'base64'))
console.log('draft: New decision opens the ScratchPad with a What/Why template')
console.log('draft: Push as proposal creates an unsigned PROPOSED decision and lands there')
console.log('draft: a What written on the heading line is pushed, not ignored')
console.log('draft: an empty What is reported in the panel, not silently dropped')
console.log('details: a Details section is pushed and shown in the viewer')
console.log(`screenshot: ${out}`)
socket.close()
