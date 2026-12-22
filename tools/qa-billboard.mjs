// QA helper: BillBoard canvas, signed-card states, proposal/revise/retire
// flows, missing-mandate restore, editor card composer and audit conflict.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=billboard" &
//   node tools/qa-billboard.mjs /tmp/billboard.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'billboard.png'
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
  if (result.exceptionDetails) {
    throw new Error(result.exceptionDetails.text ?? JSON.stringify(result.exceptionDetails))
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
const cardState = (title) =>
  `(${cardExpr(title)})?.dataset.state ?? null`
const stateIs = (title, state) =>
  `((${cardExpr(title)})?.dataset.state ?? null) === ${JSON.stringify(state)}`
const openTab = async (stage) => {
  await evaluate(`document.querySelector('[data-stage="${stage}"]')?.click()`)
  await sleep(500)
}
const clickCardButton = (title, label) =>
  evaluate(`(() => {
    const card = ${cardExpr(title)}
    if (!card) return false
    const button = [...card.querySelectorAll('button')].find((b) => b.innerText.trim() === ${JSON.stringify(label)})
    if (!button || button.disabled) return false
    button.click()
    return true
  })()`)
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

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', {
  url: `${base}/demo.html?chapter=chapter-01&stage=billboard`,
})
await sleep(2400)
await waitFor(`Boolean(document.querySelector('.billboard-stage'))`, 6_000, 'the BillBoard stage')

// 1. Stage tab, sections, states, signed seal and missing mandate placeholder.
assert.equal(
  await evaluate(activeStage),
  'billboard',
  'BillBoard is not the active stage',
)
assert.ok(
  await evaluate(`Boolean(document.querySelector('.tabs [data-stage="billboard"]'))`),
  'the BillBoard tab is missing',
)
assert.equal(await evaluate(cardState('Domain baseline')), 'signed')
assert.equal(await evaluate(cardState('Near-wall resolution')), 'draft')
assert.equal(await evaluate(cardState('Legacy calibration')), 'missing')
assert.ok(
  await evaluate(`Boolean((${cardExpr('Domain baseline')})?.querySelector('.seal'))`),
  'the signed card has no seal',
)
assert.ok(
  await evaluate(
    `[...document.querySelectorAll('.section-band')].some((s) => s.dataset.section === 'Domain')`,
  ),
  'the Domain section is missing',
)
assert.ok(
  await evaluate(
    `(${cardExpr('Near-wall resolution')})?.innerText.includes('UNSIGNED')`,
  ),
  'the draft card does not say it is unsigned',
)

// 2. Missing mandate placeholder restores into Recovered and becomes signed.
assert.equal(await clickCardButton('Legacy calibration', 'Restore card'), true)
await waitFor(stateIs('Legacy calibration', 'signed'), 5_000, 'restored missing card')
assert.ok(
  await evaluate(
    `[...document.querySelectorAll('.section-band')].some((s) => s.dataset.section === 'Recovered')`,
  ),
  'restoring a missing mandate did not create the Recovered section',
)
assert.ok(
  await evaluate(`(${cardExpr('Legacy calibration')})?.innerText.includes('347.19')`),
  'the restored card lost its signed rows',
)

// 3. Add a card, edit its title and value, then sign it through a Decision.
await evaluate(`document.querySelector('.add-card-btn')?.click()`)
await waitFor(`Boolean(document.querySelector('.card-composer'))`, 4_000, 'the card composer')
await evaluate(`(() => {
  const set = (selector, value) => {
    const input = document.querySelector(selector)
    input.value = value
    input.dispatchEvent(new Event('input', { bubbles: true }))
  }
  set('.card-composer [data-field="section"]', 'QA')
  set('.card-composer [data-field="title"]', 'QA tunnel')
  set('.card-composer [data-field="variable"]', 'qa_rate')
  set('.card-composer [data-field="value"]', '41')
})()`)
await sleep(150)
await evaluate(`document.querySelector('.card-composer .submit-card')?.click()`)
await waitFor(stateIs('QA tunnel', 'draft'), 5_000, 'the new draft card')
await clickCardButton('QA tunnel', 'Edit')
await waitFor(`Boolean(document.querySelector('.card-composer'))`, 4_000, 'the edit composer')
await evaluate(`(() => {
  const set = (selector, value) => {
    const input = document.querySelector(selector)
    input.value = value
    input.dispatchEvent(new Event('input', { bubbles: true }))
  }
  set('.card-composer [data-field="title"]', 'QA tunnel renamed')
  set('.card-composer [data-field="value"]', '42')
})()`)
await sleep(150)
await evaluate(`document.querySelector('.card-composer .submit-card')?.click()`)
await waitFor(stateIs('QA tunnel renamed', 'draft'), 5_000, 'the edited draft card')
assert.ok(
  await evaluate(`(${cardExpr('QA tunnel renamed')})?.innerText.includes('42')`),
  'editing the draft did not update the value',
)

// Sign card proposes a Decision and takes the scientist to Decisions.
assert.equal(await clickCardButton('QA tunnel renamed', 'Sign card…'), true)
await waitFor(`${activeStage} === 'decisions'`, 5_000, 'navigation to Decisions after proposing')
await waitFor(
  `Boolean(${decisionRowExpr('Sign BillBoard card "QA tunnel renamed"')})`,
  5_000,
  'the proposed sign_card Decision',
)
assert.ok(
  await evaluate(`(${decisionRowExpr('Sign BillBoard card "QA tunnel renamed"')})?.innerText.includes('PROPOSED')`),
  'the BillBoard proposal did not start PROPOSED',
)
assert.ok(
  await evaluate(`Boolean(document.querySelector('.banner.ok')?.innerText.includes('Proposed signing BillBoard card'))`),
  'the proposal notice is missing in Decisions',
)
assert.equal(
  await evaluate(`(() => {
    const row = ${decisionRowExpr('Sign BillBoard card "QA tunnel renamed"')}
    return [...row.querySelectorAll('button')].some((b) => b.innerText.trim() === 'Edit')
  })()`),
  false,
  'lifecycle Decisions must not show Edit',
)
const decisions = await demoInvoke('list_decisions', { chapterPath: '/demo/chapter-01' })
const proposal = decisions.find(
  (item) => item.what === 'Sign BillBoard card "QA tunnel renamed"',
)
assert.ok(proposal, 'the proposed sign_card Decision is missing from the log')
assert.equal(proposal.action, 'sign_card')
assert.deepEqual(JSON.parse(proposal.parameters), { card: 'QA tunnel renamed' })
assert.equal(proposal.values[0].name, 'qa_rate')
assert.equal(proposal.values[0].value, '42')

// Signing the proposal moves the card to signed.
assert.equal(await clickDecisionButton('Sign BillBoard card "QA tunnel renamed"', 'Sign'), true)
await waitFor(
  `(${decisionRowExpr('Sign BillBoard card "QA tunnel renamed"')})?.innerText.includes('SIGNED')`,
  5_000,
  'the signed proposal',
)
await openTab('billboard')
await waitFor(stateIs('QA tunnel renamed', 'signed'), 5_000, 'the card to become signed')
assert.ok(
  await evaluate(`Boolean((${cardExpr('QA tunnel renamed')})?.querySelector('.seal'))`),
  'the newly signed card has no seal',
)

// 4. A conflicting ordinary Decision is refused at signing.
const conflicting = await demoInvoke('propose_entry', {
  chapterPath: '/demo/chapter-01',
  kind: 'decision',
  what: 'Conflicting run Re_tau = 395',
  why: 'QA conflict check',
  action: 'Run Re_tau = 395',
  parameters: '{}',
  details: '',
  values: [{ name: 'Re_tau', value: '395' }],
})
await openTab('decisions')
await waitFor(`Boolean(${decisionRowExpr('Conflicting run Re_tau = 395')})`, 5_000, 'the conflicting Decision')
assert.equal(await clickDecisionButton('Conflicting run Re_tau = 395', 'Sign'), true)
await waitFor(
  `Boolean(document.querySelector('.decisions-stage .banner.error'))`,
  5_000,
  'the mandateConflict banner',
)
const conflictText = await evaluate(`document.querySelector('.decisions-stage .banner.error')?.innerText ?? ''`)
assert.ok(conflictText.includes('mandateConflict') || conflictText.includes('mandates Re_tau = 180'), conflictText)
assert.ok(conflictText.includes('Domain baseline'), conflictText)
assert.ok(
  await evaluate(`(${decisionRowExpr('Conflicting run Re_tau = 395')})?.innerText.includes('PROPOSED')`),
  'the refused Decision changed status',
)
await demoInvoke('delete_entry', { chapterPath: '/demo/chapter-01', decisionId: conflicting.id })

// 5. Proposal drift is refused when the card changed after proposing.
await openTab('billboard')
assert.equal(await clickCardButton('Mesh baseline draft', 'Sign card…'), true)
await waitFor(`${activeStage} === 'decisions'`, 5_000, 'the mesh draft proposal')
await openTab('billboard')
await clickCardButton('Mesh baseline draft', 'Edit')
await waitFor(`Boolean(document.querySelector('.card-composer'))`, 4_000, 'the drift edit composer')
await evaluate(`(() => {
  const input = document.querySelector('.card-composer [data-field="value"]')
  input.value = '1.75 mm'
  input.dispatchEvent(new Event('input', { bubbles: true }))
  document.querySelector('.card-composer .submit-card')?.click()
})()`)
await sleep(400)
await openTab('decisions')
await waitFor(
  `Boolean(${decisionRowExpr('Sign BillBoard card "Mesh baseline draft"')})`,
  5_000,
  'the drifted proposal row',
)
assert.equal(await clickDecisionButton('Sign BillBoard card "Mesh baseline draft"', 'Sign'), true)
await waitFor(
  `Boolean(document.querySelector('.decisions-stage .banner.error'))`,
  5_000,
  'the cardChanged banner',
)
const driftText = await evaluate(`document.querySelector('.decisions-stage .banner.error')?.innerText ?? ''`)
assert.ok(driftText.includes('cardChanged') || driftText.includes('changed after'), driftText)
assert.ok(
  await evaluate(`(${decisionRowExpr('Sign BillBoard card "Mesh baseline draft"')})?.innerText.includes('PROPOSED')`),
  'the drifted proposal was signed anyway',
)
const allDecisions = await demoInvoke('list_decisions', { chapterPath: '/demo/chapter-01' })
const drifted = allDecisions.find((item) => item.what === 'Sign BillBoard card "Mesh baseline draft"')
if (drifted?.id) {
  await demoInvoke('delete_entry', { chapterPath: '/demo/chapter-01', decisionId: drifted.id })
}

// 6. Revise & sign -> revising, delete the proposal -> stale, restore -> signed.
await openTab('billboard')
await clickCardButton('Domain baseline', 'Revise & sign')
await waitFor(`Boolean(document.querySelector('.card-composer'))`, 4_000, 'the revise composer')
assert.equal(
  await evaluate(`document.querySelector('.card-composer [data-field="title"]')?.disabled`),
  true,
  'the revise composer unlocked the signed title',
)
await evaluate(`(() => {
  const input = document.querySelectorAll('.card-composer [data-field="value"]')[1]
  input.value = '30 mm'
  input.dispatchEvent(new Event('input', { bubbles: true }))
})()`)
await sleep(150)
await evaluate(`document.querySelector('.card-composer .submit-card')?.click()`)
await waitFor(`${activeStage} === 'decisions'`, 5_000, 'the revision proposal')
await waitFor(
  `Boolean(${decisionRowExpr('Sign BillBoard card "Domain baseline"')})`,
  5_000,
  'the Domain baseline revision proposal',
)
await openTab('billboard')
await waitFor(stateIs('Domain baseline', 'revising'), 5_000, 'the revising state')
const revisingText = await evaluate(`(${cardExpr('Domain baseline')})?.innerText ?? ''`)
assert.ok(
  revisingText.toUpperCase().includes('IN FORCE') &&
    revisingText.toUpperCase().includes('PROPOSED'),
  revisingText,
)
assert.ok(revisingText.includes('25 mm') && revisingText.includes('30 mm'), revisingText)

const afterRevise = await demoInvoke('list_decisions', { chapterPath: '/demo/chapter-01' })
const reviseProposal = [...afterRevise]
  .reverse()
  .find((item) => item.status === 'PROPOSED' && item.what === 'Sign BillBoard card "Domain baseline"')
assert.ok(reviseProposal?.id, 'the revision proposal is missing')
await demoInvoke('delete_entry', {
  chapterPath: '/demo/chapter-01',
  decisionId: reviseProposal.id,
})
await evaluate(`document.querySelector('.refresh-board')?.click()`)
await waitFor(stateIs('Domain baseline', 'stale'), 5_000, 'the stale state')
const staleText = await evaluate(`(${cardExpr('Domain baseline')})?.innerText ?? ''`)
assert.ok(staleText.includes('signed 25 mm') && staleText.includes('board 30 mm'), staleText)
assert.equal(await clickCardButton('Domain baseline', 'Restore signed values'), true)
await waitFor(stateIs('Domain baseline', 'signed'), 5_000, 'restored signed values')
assert.ok(
  await evaluate(`(${cardExpr('Domain baseline')})?.innerText.includes('25 mm')`),
  'restoring did not put the signed value back',
)

// Revise again and sign the new Decision; the new value goes into force.
await clickCardButton('Domain baseline', 'Revise & sign')
await waitFor(`Boolean(document.querySelector('.card-composer'))`, 4_000, 'the second revise composer')
await evaluate(`(() => {
  const input = document.querySelectorAll('.card-composer [data-field="value"]')[1]
  input.value = '30 mm'
  input.dispatchEvent(new Event('input', { bubbles: true }))
  document.querySelector('.card-composer .submit-card')?.click()
})()`)
await waitFor(`${activeStage} === 'decisions'`, 5_000, 'the second revision proposal')
await waitFor(
  `Boolean(${decisionRowExpr('Sign BillBoard card "Domain baseline"', 'PROPOSED')})`,
  5_000,
  'the second revision proposal row',
)
assert.equal(
  await clickDecisionButton('Sign BillBoard card "Domain baseline"', 'Sign', 'PROPOSED'),
  true,
)
await waitFor(
  `!${decisionRowExpr('Sign BillBoard card "Domain baseline"', 'PROPOSED')}`,
  5_000,
  'the signed revision',
)
await openTab('billboard')
await waitFor(stateIs('Domain baseline', 'signed'), 5_000, 'the re-signed card')
assert.ok(
  await evaluate(`(${cardExpr('Domain baseline')})?.innerText.includes('30 mm')`),
  'the signed revision did not replace the old rows',
)
assert.ok(
  await evaluate(`(${cardExpr('Domain baseline')})?.innerText.includes('Re_tau')`),
  'the signed revision lost a row',
)

// 7. Retire through a Decision: the card becomes ordinary board data.
await clickCardButton('QA tunnel renamed', 'Retire')
await waitFor(`${activeStage} === 'decisions'`, 5_000, 'the retire proposal')
await waitFor(
  `Boolean(${decisionRowExpr('Retire BillBoard card "QA tunnel renamed"')})`,
  5_000,
  'the retire Decision row',
)
assert.equal(
  await evaluate(`(() => {
    const row = ${decisionRowExpr('Retire BillBoard card "QA tunnel renamed"')}
    return [...row.querySelectorAll('button')].some((b) => b.innerText.trim() === 'Edit')
  })()`),
  false,
  'retire_card Decisions must not show Edit',
)
assert.equal(await clickDecisionButton('Retire BillBoard card "QA tunnel renamed"', 'Sign'), true)
await waitFor(
  `(${decisionRowExpr('Retire BillBoard card "QA tunnel renamed"')})?.innerText.includes('SIGNED')`,
  5_000,
  'the signed retire Decision',
)
await openTab('billboard')
await waitFor(stateIs('QA tunnel renamed', 'retired'), 5_000, 'the retired state')
const mandates = await demoInvoke('billboard_mandates', { chapterPath: '/demo/chapter-01' })
assert.equal(
  mandates.some((mandate) => mandate.title === 'QA tunnel renamed'),
  false,
  'the retired card is still an active mandate',
)

// 8. Card from selection in Instructions -> draft composer -> BillBoard.
await openTab('instruct')
await waitFor(`Boolean(document.querySelector('.cm-content'))`, 5_000, 'the Instructions editor')
await evaluate(
  `window.__NUMTAC_DEMO__.appSave('chapter-01', 'instruct', '# Instructions\\n\\nRe_tau = 180\\n')`,
)
await waitFor(
  `Boolean([...document.querySelectorAll('.cm-line')].find((line) => line.textContent.includes('Re_tau = 180')))`,
  5_000,
  'the instruction line',
)
const linePoint = await evaluate(`(() => {
  const line = [...document.querySelectorAll('.cm-line')].find((item) => item.textContent.includes('Re_tau = 180'))
  if (!line) return null
  const rect = line.getBoundingClientRect()
  return { x: rect.left + 24, y: rect.top + rect.height / 2 }
})()`)
assert.ok(linePoint, 'could not place the cursor on the instruction line')
await send('Input.dispatchMouseEvent', {
  type: 'mousePressed',
  x: linePoint.x,
  y: linePoint.y,
  button: 'left',
  clickCount: 1,
})
await send('Input.dispatchMouseEvent', {
  type: 'mouseReleased',
  x: linePoint.x,
  y: linePoint.y,
  button: 'left',
  clickCount: 1,
})
await sleep(250)
assert.ok(
  await evaluate(`Boolean(document.querySelector('.card-trigger'))`),
  'Card from selection is missing in Instructions',
)
await evaluate(`document.querySelector('.card-trigger')?.click()`)
await waitFor(`Boolean(document.querySelector('.card-composer'))`, 6_000, 'the selection card composer')
assert.equal(
  await evaluate(`document.querySelector('.card-composer [data-field="variable"]')?.value`),
  'Re_tau',
  'the card agent did not extract the variable',
)
assert.equal(
  await evaluate(`document.querySelector('.card-composer [data-field="value"]')?.value`),
  '180',
  'the card agent did not extract the value',
)
await evaluate(`(() => {
  const title = document.querySelector('.card-composer [data-field="title"]')
  title.value = 'Selection card QA'
  title.dispatchEvent(new Event('input', { bubbles: true }))
  const section = document.querySelector('.card-composer [data-field="section"]')
  section.value = 'Domain'
  section.dispatchEvent(new Event('input', { bubbles: true }))
  document.querySelector('.card-composer .submit-card')?.click()
})()`)
await waitFor(`Boolean(document.querySelector('.banner.ok')?.innerText.includes('Selection card QA'))`, 5_000, 'the added selection card notice')
await openTab('billboard')
await waitFor(stateIs('Selection card QA', 'draft'), 5_000, 'the selection draft card on BillBoard')
await openTab('scratchpad')
assert.ok(
  await evaluate(`Boolean(document.querySelector('.card-trigger'))`),
  'Card from selection is missing in ScratchPad',
)

// 9. The shared-pane audit surfaces a conflict banner immediately.
// Domain baseline still mandates Re_tau = 180.
await openTab('results')
await waitFor(`Boolean(document.querySelector('.opencode'))`, 5_000, 'the shared OpenCode pane')
await sleep(900)
await evaluate(`window.__NUMTAC_DEMO__.externalEdit('chapter-01', 'results', 'Re_tau = 395\\n')`)
await waitFor(
  `Boolean(document.querySelector('.opencode .banner.error')?.innerText.includes('BillBoard conflict'))`,
  6_000,
  'the audit conflict banner',
)
const auditText = await evaluate(`document.querySelector('.opencode .banner.error')?.innerText ?? ''`)
assert.ok(auditText.includes('Re_tau = 180'), auditText)
assert.ok(auditText.includes('395'), auditText)

// 10. Screenshots in paper/light and dark themes.
await openTab('billboard')
await sleep(500)
await send('Emulation.setEmulatedMedia', {
  features: [{ name: 'prefers-color-scheme', value: 'light' }],
})
await sleep(400)
const lightShot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(lightShot.data, 'base64'))
const darkOut = out.replace(/\.png$/i, '-dark.png')
await send('Emulation.setEmulatedMedia', {
  features: [{ name: 'prefers-color-scheme', value: 'dark' }],
})
await sleep(400)
const darkShot = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(darkOut, Buffer.from(darkShot.data, 'base64'))

console.log('billboard: sections, signed seal, draft, missing restore, sign via Decision')
console.log('billboard: conflict refused, drift refused, revising/stale/restore, retire, retired')
console.log('billboard: card from selection, lifecycle edit hidden, audit conflict banner')
console.log(`screenshots: ${out}, ${darkOut}`)
socket.close()
