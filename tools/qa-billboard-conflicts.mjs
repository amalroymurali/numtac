// QA helper: BillBoard values-only validation, prose and semantic code
// conflict blocking, the prefilled ScratchPad Decision draft, clean re-scan
// after the resolving edit, and ScratchPad latest-assignment history scope.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=billboard" &
//   node tools/qa-billboard-conflicts.mjs /tmp/billboard-conflicts.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'billboard-conflicts.png'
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
const openTab = async (stage) => {
  await evaluate(`document.querySelector('[data-stage="${stage}"]')?.click()`)
  await sleep(500)
}
const decisionRowExpr = (needle, status = null) =>
  `[...document.querySelectorAll('tr[data-decision]')].find((r) => r.innerText.includes(${JSON.stringify(needle)})${status ? ` && r.innerText.includes(${JSON.stringify(status)})` : ''}) ?? null`
const clickDecisionButton = (needle, label, status = null) =>
  evaluate(`(() => {
    const row = ${decisionRowExpr(needle, status)}
    if (!row) return false
    const button = [...row.querySelectorAll('button')].find((b) => b.innerText.trim() === ${JSON.stringify(label)})
    if (!button || button.disabled) return false
    button.click()
    return true
  })()`)
const demoInvoke = (command, args = {}) =>
  evaluate(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)})`)
const demoError = (command, args = {}) =>
  evaluate(
    `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)}).then(() => null, (error) => error)`,
  )
const editorText = () => evaluate(`document.querySelector('.cm-content')?.innerText ?? ''`)
const clickCardButton = (title, label) =>
  evaluate(`(() => {
    const card = ${cardExpr(title)}
    if (!card) return false
    const button = [...card.querySelectorAll('button')].find((b) => b.innerText.trim() === ${JSON.stringify(label)})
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
const submitComposer = async () => {
  await evaluate(`document.querySelector('.card-composer .submit-card')?.click()`)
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
  await submitComposer()
  await waitFor(stateIs(title, 'draft'), 5_000, `the new card "${title}"`)
}

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=billboard`,
})
await sleep(2400)
await waitFor(`Boolean(document.querySelector('.billboard-stage'))`, 6_000, 'the BillBoard stage')

// 1. Values-only validation: composer inline error, backend rejection, and the
//    parenthetical-note edge case allowed.
await openAdd()
await setFields({
  '.card-composer [data-field="section"]': 'QA',
  '.card-composer [data-field="title"]': 'Values QA',
  '.card-composer [data-field="variable"]': 'psd.n_averages',
  '.card-composer [data-field="value"]': '1 + (N - nperseg) // hop (5 for N = 39267)',
})
await waitFor(
  `Boolean(document.querySelector('.card-composer .row-error')?.innerText.includes('Values only'))`,
  3_000,
  'the inline values-only error',
)
assert.equal(
  await evaluate(`document.querySelector('.card-composer .submit-card')?.disabled`),
  true,
  'the composer allowed a formula value',
)
await setFields({
  '.card-composer [data-field="value"]': '50 Dj = 2.5 m',
})
await waitFor(
  `Boolean(document.querySelector('.card-composer .row-error')?.innerText.includes('equation or assignment'))`,
  3_000,
  'the equation inline error',
)
assert.equal(
  await evaluate(`document.querySelector('.card-composer .submit-card')?.disabled`),
  true,
  'the composer allowed an equation value',
)
await setFields({
  '.card-composer [data-field="value"]': '72.0022 Hz (target 72 Hz)',
})
await waitFor(
  `!document.querySelector('.card-composer .row-error')`,
  3_000,
  'the parenthetical note to be accepted',
)
assert.equal(
  await evaluate(`document.querySelector('.card-composer .submit-card')?.disabled`),
  false,
  'the composer refused a value with a parenthetical note',
)
await submitComposer()
await waitFor(stateIs('Values QA', 'draft'), 5_000, 'the values-only card')
assert.ok(
  await evaluate(`(${cardExpr('Values QA')})?.innerText.includes('72.0022 Hz (target 72 Hz)')`),
  'the note value was not saved',
)
assert.equal(
  await evaluate(`Boolean((${cardExpr('Values QA')})?.querySelector('.value-error'))`),
  false,
  'a valid note value was flagged',
)

const formulaError = await demoError('billboard_add_card', {
  chapterPath: '/demo/chapter-01',
  section: 'QA',
  title: 'Formula backend QA',
  rows: [{ variable: 'psd.n_averages', value: '1 + (N - nperseg) // hop' }],
  source: null,
})
assert.equal(formulaError?.code, 'formulaValue', 'backend accepted a formula card')
assert.ok(formulaError.message.includes('values only'), formulaError.message)
const updateError = await demoError('billboard_update_card', {
  chapterPath: '/demo/chapter-01',
  title: 'Values QA',
  rows: [{ variable: 'psd.n_averages', value: 'St = f Dj / Uj' }],
  revise: false,
  newTitle: null,
})
assert.equal(updateError?.code, 'formulaValue', 'backend accepted a formula edit')
assert.ok(updateError.message.includes('values only'), updateError.message)

// 2. Prose conflict: no sign_card proposal; prefilled Decision draft in the
//    ScratchPad; push/sign it; simulate the resolving edit; clean re-scan signs.
const originalInstruct = await evaluate(`window.__NUMTAC_DEMO__.doc('chapter-01::instruct')`)
await evaluate(
  `window.__NUMTAC_DEMO__.externalEdit('chapter-01', 'instruct', ${JSON.stringify(originalInstruct + '\nmesh.nx = 64\n')})`,
)
await addCard('Prose conflict QA', 'QA', 'mesh.nx', '128')
assert.equal(await clickCardButton('Prose conflict QA', 'Sign card…'), true)
await waitFor(`${activeStage} === 'scratchpad'`, 5_000, 'the ScratchPad conflict draft')
await waitFor(
  `(document.querySelector('.cm-content')?.innerText ?? '').includes('Resolve BillBoard conflicts for "Prose conflict QA"')`,
  5_000,
  'the prefilled prose conflict draft',
)
let text = await editorText()
assert.match(text, /Decision draft/, 'the conflict draft lacks a heading')
assert.ok(text.includes('mesh.nx = 64 (card expects 128)'), 'the prose conflict is not listed in the draft')
assert.ok(text.includes('instruct.qmd:'), 'the prose conflict lacks a file:line')
assert.ok(
  await evaluate(`Boolean(document.querySelector('.billboard-stage') === null)`),
  'the app stayed on BillBoard instead of opening the draft',
)
let decisions = await demoInvoke('list_decisions', { chapterPath: '/demo/chapter-01' })
assert.equal(
  decisions.some((item) => item.what === 'Sign BillBoard card "Prose conflict QA"'),
  false,
  'a conflicted card was proposed despite the prose conflict',
)
assert.equal(
  await clickDecisionButton('Sign BillBoard card "Prose conflict QA"', 'Sign'),
  false,
  'no sign button should exist for the blocked card',
)

// Push the prefilled draft as a normal Decision proposal and sign it.
assert.ok(
  await evaluate(`[...document.querySelectorAll('button')].some((b) => b.innerText.includes('Push as proposal'))`),
  'Push as proposal is missing in the ScratchPad',
)
await evaluate(
  `[...document.querySelectorAll('button')].find((b) => b.innerText.includes('Push as proposal'))?.click()`,
)
await waitFor(`${activeStage} === 'decisions'`, 5_000, 'Decisions after pushing the conflict draft')
await waitFor(
  `Boolean(${decisionRowExpr('Resolve BillBoard conflicts for "Prose conflict QA"', 'PROPOSED')})`,
  5_000,
  'the conflict-resolution decision proposal',
)
decisions = await demoInvoke('list_decisions', { chapterPath: '/demo/chapter-01' })
const resolution = decisions.find(
  (item) => item.what === 'Resolve BillBoard conflicts for "Prose conflict QA"',
)
assert.ok(resolution?.id, 'the resolution decision was not recorded')
assert.ok(
  String(resolution.details ?? '').includes('mesh.nx = 64 (card expects 128)'),
  'the resolution decision lost the conflict details',
)
assert.equal(
  resolution.action,
  'Resolve BillBoard conflicts for "Prose conflict QA"',
  'the resolution action is not the What line',
)
assert.equal(await clickDecisionButton('Resolve BillBoard conflicts for "Prose conflict QA"', 'Sign'), true)
await waitFor(
  `(${decisionRowExpr('Resolve BillBoard conflicts for "Prose conflict QA"')})?.innerText.includes('SIGNED')`,
  5_000,
  'the signed resolution decision',
)

// Simulate the build agent applying the edit, then re-scan by signing again.
await evaluate(
  `window.__NUMTAC_DEMO__.externalEdit('chapter-01', 'instruct', ${JSON.stringify(originalInstruct + '\nmesh.nx = 128\n')})`,
)
await openTab('billboard')
await waitFor(stateIs('Prose conflict QA', 'draft'), 4_000, 'the prose card after the fix')
assert.equal(await clickCardButton('Prose conflict QA', 'Sign card…'), true)
await waitFor(`${activeStage} === 'decisions'`, 5_000, 'the clean re-scan to propose the card')
await waitFor(
  `Boolean(${decisionRowExpr('Sign BillBoard card "Prose conflict QA"', 'PROPOSED')})`,
  5_000,
  'the prose card sign proposal after the fix',
)
assert.equal(
  await clickDecisionButton('Sign BillBoard card "Prose conflict QA"', 'Sign'),
  true,
)
await waitFor(
  `(${decisionRowExpr('Sign BillBoard card "Prose conflict QA"')})?.innerText.includes('SIGNED')`,
  5_000,
  'the prose card to sign cleanly',
)

// 3. Semantic code conflict: blocks propose and sign; fixed code re-scans clean.
await openTab('billboard')
await evaluate(
  `window.__NUMTAC_DEMO__.setCodeFile('chapter-01', 'code/psd.py', 'psd.nfft = 8192\\n')`,
)
await addCard('Code conflict QA', 'QA', 'psd.nfft', '11452')
assert.equal(await clickCardButton('Code conflict QA', 'Sign card…'), true)
await waitFor(`${activeStage} === 'scratchpad'`, 5_000, 'the ScratchPad code conflict draft')
await waitFor(
  `(document.querySelector('.cm-content')?.innerText ?? '').includes('Resolve BillBoard conflicts for "Code conflict QA"')`,
  5_000,
  'the prefilled code conflict draft',
)
text = await editorText()
assert.ok(text.includes('Code conflicts:'), 'the draft lacks the code conflicts section')
assert.ok(text.includes('code/psd.py:1'), 'the code conflict lacks file:line')
assert.ok(
  text.includes('psd.nfft = 8192 (card expects 11452)'),
  'the code conflict values are missing from the draft',
)
decisions = await demoInvoke('list_decisions', { chapterPath: '/demo/chapter-01' })
assert.equal(
  decisions.some((item) => item.what === 'Sign BillBoard card "Code conflict QA"'),
  false,
  'a code-conflicted card was proposed',
)

await evaluate(
  `window.__NUMTAC_DEMO__.setCodeFile('chapter-01', 'code/psd.py', 'psd.nfft = 11452\\n')`,
)
await openTab('billboard')
assert.equal(await clickCardButton('Code conflict QA', 'Sign card…'), true)
await waitFor(`${activeStage} === 'decisions'`, 5_000, 'the clean code re-scan')
await waitFor(
  `Boolean(${decisionRowExpr('Sign BillBoard card "Code conflict QA"', 'PROPOSED')})`,
  5_000,
  'the code card proposal after the fix',
)

// A code conflict introduced before Sign blocks the sign transition too.
await evaluate(
  `window.__NUMTAC_DEMO__.setCodeFile('chapter-01', 'code/psd.py', 'psd.nfft = 8192\\n')`,
)
assert.equal(
  await clickDecisionButton('Sign BillBoard card "Code conflict QA"', 'Sign', 'PROPOSED'),
  true,
)
await waitFor(`${activeStage} === 'scratchpad'`, 5_000, 'the ScratchPad draft at sign time')
await waitFor(
  `((document.querySelector('.cm-content')?.innerText ?? '').match(/Resolve BillBoard conflicts for "Code conflict QA"/g) ?? []).length >= 2`,
  5_000,
  'a second shared code conflict draft at sign time',
)
decisions = await demoInvoke('list_decisions', { chapterPath: '/demo/chapter-01' })
const codeProposal = decisions.find((item) => item.what === 'Sign BillBoard card "Code conflict QA"')
assert.equal(codeProposal?.status, 'PROPOSED', 'the conflicted card was signed anyway')

await evaluate(
  `window.__NUMTAC_DEMO__.setCodeFile('chapter-01', 'code/psd.py', 'psd.nfft = 11452\\n')`,
)
await openTab('decisions')
for (let attempt = 0; attempt < 8; attempt += 1) {
  if (await clickDecisionButton('Sign BillBoard card "Code conflict QA"', 'Sign', 'PROPOSED')) break
  await sleep(400)
}
await waitFor(
  `(${decisionRowExpr('Sign BillBoard card "Code conflict QA"')})?.innerText.includes('SIGNED')`,
  5_000,
  'the code card to sign after the second clean re-scan',
)
await openTab('billboard')
await waitFor(stateIs('Code conflict QA', 'signed'), 5_000, 'the signed code card')

// 4. ScratchPad history scope: only the latest explicit assignment counts.
await demoInvoke('billboard_add_card', {
  chapterPath: '/demo/chapter-01',
  section: 'QA',
  title: 'History QA',
  rows: [{ variable: 'hist.var', value: '7' }],
  source: null,
})
const scratchBefore = await evaluate(`window.__NUMTAC_DEMO__.doc('chapter-01::scratchpad')`)
await evaluate(
  `window.__NUMTAC_DEMO__.externalEdit('chapter-01', 'scratchpad', ${JSON.stringify(scratchBefore + '\n\nhist.var = 2\n\nhist.var = 7\n')})`,
)
let historyReport = await demoInvoke('billboard_check_sign', {
  chapterPath: '/demo/chapter-01',
  title: 'History QA',
})
assert.equal(historyReport.clean, true, 'superseded ScratchPad history blocked the card')
assert.equal(historyReport.prose.length, 0, 'the old ScratchPad assignment was treated as current')

await evaluate(
  `window.__NUMTAC_DEMO__.externalEdit('chapter-01', 'scratchpad', ${JSON.stringify(scratchBefore + '\n\nhist.var = 2\n\nhist.var = 7\n\nhist.var = 9\n')})`,
)
historyReport = await demoInvoke('billboard_check_sign', {
  chapterPath: '/demo/chapter-01',
  title: 'History QA',
})
assert.equal(historyReport.clean, false, 'the latest ScratchPad conflict did not block')
assert.equal(historyReport.prose.length, 1, 'expected one latest-assignment conflict')
assert.equal(historyReport.prose[0].file, 'scratchpad.qmd')
assert.equal(historyReport.prose[0].variable, 'hist.var')
assert.equal(historyReport.prose[0].found, '9')
assert.ok(historyReport.draft.includes('Resolve BillBoard conflicts for "History QA"'))
const blocked = await demoError('billboard_propose_sign', {
  chapterPath: '/demo/chapter-01',
  title: 'History QA',
})
assert.equal(blocked?.code, 'billboardConflict', 'propose_sign accepted a conflicting ScratchPad')

await evaluate(
  `window.__NUMTAC_DEMO__.externalEdit('chapter-01', 'scratchpad', ${JSON.stringify(scratchBefore + '\n\nhist.var = 2\n\nhist.var = 7\n\nhist.var = 9\n\nhist.var = 7\n')})`,
)
historyReport = await demoInvoke('billboard_check_sign', {
  chapterPath: '/demo/chapter-01',
  title: 'History QA',
})
assert.equal(historyReport.clean, true, 'the newest matching ScratchPad assignment did not supersede the conflict')
const proposed = await demoInvoke('billboard_propose_sign', {
  chapterPath: '/demo/chapter-01',
  title: 'History QA',
})
assert.ok(proposed.decision?.id, 'the clean history card was not proposed')

const shot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(shot.data, 'base64'))
console.log('billboard-conflicts: values only — formulas refused inline and in the backend, parenthetical notes allowed')
console.log('billboard-conflicts: prose conflict blocks propose; Decision draft pushed/signed; clean re-scan signs')
console.log('billboard-conflicts: code conflict blocks propose and sign; fixed code re-scans clean')
console.log('billboard-conflicts: ScratchPad superseded history ignored; latest assignment wins')
console.log(`screenshot: ${out}`)
socket.close()
