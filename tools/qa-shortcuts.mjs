// QA helper: default panel shortcuts, the editable ⌘/ shortcut sheet
// (capture, conflict Replace, reserved chords, clear, reset, persistence), and
// the Preferences entry.
//
//   npm run dev
//   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
//     --headless=new --remote-debugging-port=9222 --window-size=1600,1000 \
//     "http://localhost:1420/demo.html?chapter=chapter-01&stage=instruct" &
//   node tools/qa-shortcuts.mjs /tmp/shortcuts.png
//
// Dev tooling only; not part of the app.

import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'

const out = process.argv[2] ?? 'shortcuts.png'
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
const waitFor = async (expression, timeout = 6_000, label = expression) => {
  const started = Date.now()
  while (Date.now() - started < timeout) {
    if (await evaluate(expression)) return
    await sleep(100)
  }
  throw new Error(`timed out waiting for ${label}`)
}
const dispatch = (init) =>
  evaluate(
    `window.dispatchEvent(new KeyboardEvent('keydown', ${JSON.stringify({ bubbles: true, ...init })}))`,
  )
const press = async (key, init = {}) => {
  await dispatch({ key, ...init })
  await sleep(250)
}
const activeStage = () =>
  evaluate(
    `document.querySelector('[data-stage][aria-selected="true"]')?.dataset.stage ?? null`,
  )
const dialogOpen = () =>
  evaluate(`Boolean(document.querySelector('.panel[aria-label="Keyboard shortcuts"]'))`)
const bindingText = (action) =>
  evaluate(
    `[...document.querySelectorAll('[data-action="${action}"] .binding kbd')].map((k) => k.innerText.trim()).join('')`,
  )
const clickBinding = (action) =>
  evaluate(`document.querySelector('[data-action="${action}"] .binding')?.click()`)
const clickRowReset = (action) =>
  evaluate(`document.querySelector('[data-action="${action}"] .reset')?.click()`)
const stored = () =>
  evaluate(`JSON.parse(localStorage.getItem('numtac.keybindings') ?? '{}')`)

await send('Page.enable')
await send('Runtime.enable')

// A previous QA may leave overrides or a moved tab strip; start from defaults.
await send('Page.navigate', { url: `${base}/demo.html?chapter=chapter-01&stage=instruct` })
await sleep(1500)
await evaluate(`localStorage.removeItem('numtac.stageOrder'); localStorage.removeItem('numtac.keybindings')`)
await send('Page.navigate', { url: `${base}/demo.html?chapter=chapter-01&stage=instruct` })
await sleep(2500)

const expected = [
  ['1', 'instruct'],
  ['2', 'scratchpad'],
  ['3', 'results'],
  ['4', 'present'],
  ['5', 'draft'],
  ['6', 'publish'],
  ['7', 'dashboard'],
  ['8', 'billboard'],
  ['9', 'decisions'],
]

for (const [key, stage] of expected) {
  await press(key, { metaKey: true })
  assert.equal(await activeStage(), stage, `⌘${key} did not select ${stage}`)
}

// ⌘/ opens the editable sheet.
await press('/', { metaKey: true })
assert.ok(await dialogOpen(), '⌘/ did not open the keyboard shortcuts sheet')

// All editor actions and consoles are listed.
for (const action of ['save', 'go-results', 'toggle-opencode', 'toggle-outline', 'open-decisions-console', 'open-present-console', 'bold', 'italic', 'insert-math']) {
  assert.ok(
    await evaluate(`Boolean(document.querySelector('[data-action="${action}"]'))`),
    `the shortcut sheet is missing action ${action}`,
  )
}
assert.equal(await bindingText('go-results'), '⌘3')
assert.equal(await bindingText('toggle-outline'), '')

// Edit a panel shortcut: old chord stops firing, new chord fires.
await clickBinding('go-results')
await dispatch({ key: 'r', code: 'KeyR', metaKey: true, altKey: true })
await sleep(200)
assert.equal(await bindingText('go-results'), '⌘⌥R', 'the new chord was not captured')
assert.equal((await stored())['go-results'], 'Meta+Alt+KeyR', 'the override was not persisted')

// Esc closes the sheet when not capturing.
await press('Escape')
assert.equal(await dialogOpen(), false, 'Escape did not close the shortcut sheet')
await evaluate(`document.querySelector('[data-stage="instruct"]')?.click()`)
await sleep(250)
await press('3', { metaKey: true })
assert.equal(await activeStage(), 'instruct', 'the old ⌘3 shortcut still switched panels')
await press('r', { metaKey: true, altKey: true })
assert.equal(await activeStage(), 'results', 'the new ⌘⌥R shortcut did not switch panels')

// Reopen the sheet for the editing rules.
await press('/', { metaKey: true })
assert.ok(await dialogOpen(), '⌘/ did not reopen the sheet')

// Conflict: assign ⌘I (Italic) to Bold -> warn, then Replace unbinds Italic.
await clickBinding('bold')
await dispatch({ key: 'i', code: 'KeyI', metaKey: true })
await sleep(200)
assert.ok(
  await evaluate(`Boolean(document.querySelector('.conflict'))`),
  'a conflicting chord did not warn',
)
assert.ok(
  await evaluate(`document.querySelector('.conflict')?.innerText.includes('Italic')`),
  'the conflict warning does not name the other action',
)
await evaluate(`document.querySelector('.conflict .replace')?.click()`)
await sleep(200)
assert.equal(await bindingText('bold'), '⌘I', 'Replace did not assign the chord')
assert.equal(
  await evaluate(`Boolean(document.querySelector('[data-action="italic"] .unassigned'))`),
  true,
  'Replace did not clear the other action',
)
assert.equal((await stored())['italic'], null, 'Replace did not persist the cleared action')

// Resetting a row whose default is held by another action warns too.
await clickRowReset('italic')
await sleep(200)
assert.ok(
  await evaluate(`document.querySelector('.conflict')?.innerText.includes('Bold')`),
  'resetting a conflicted default did not warn',
)
await evaluate(`document.querySelector('.conflict .replace')?.click()`)
await sleep(200)
assert.equal(await bindingText('italic'), '⌘I', 'Replace did not restore the default row')
assert.equal(
  await evaluate(`Boolean(document.querySelector('[data-action="bold"] .unassigned'))`),
  true,
  'Replace did not clear Bold',
)

// Reserved chord is refused and capture stays active.
await clickBinding('bold')
await dispatch({ key: 'c', code: 'KeyC', metaKey: true })
await sleep(200)
assert.ok(
  await evaluate(`document.querySelector('.feedback.error')?.innerText.includes('reserved')`),
  'a reserved editing chord was not refused',
)
// Esc cancels capture without closing the dialog.
await press('Escape')
assert.ok(await dialogOpen(), 'Esc while capturing closed the whole sheet')
assert.equal(await bindingText('bold'), '', 'the cancelled row kept an unassigned state')

// Backspace clears a shortcut; per-row reset restores its default.
await clickBinding('go-draft')
await dispatch({ key: 'Backspace', code: 'Backspace' })
await sleep(200)
assert.equal(
  await evaluate(`Boolean(document.querySelector('[data-action="go-draft"] .unassigned'))`),
  true,
  'Backspace did not clear the shortcut',
)
await clickRowReset('go-draft')
await sleep(200)
assert.equal(await bindingText('go-draft'), '⌘5', 'per-row reset did not restore the default')

// A function key is accepted for an unbound action.
await clickBinding('toggle-outline')
await dispatch({ key: 'F2', code: 'F2' })
await sleep(200)
assert.equal(await bindingText('toggle-outline'), 'F2', 'a bare function key was not accepted')
await clickRowReset('toggle-outline')
await sleep(200)
assert.equal(await bindingText('toggle-outline'), '', 'reset did not unbind the outline action')

// Reset all restores every default.
await evaluate(
  `[...document.querySelectorAll('.panel[aria-label="Keyboard shortcuts"] .foot button')].find((b) => b.innerText.trim() === 'Reset all')?.click()`,
)
await sleep(250)
assert.equal(await bindingText('bold'), '⌘B', 'Reset all did not restore Bold')
assert.equal(await bindingText('go-results'), '⌘3', 'Reset all did not restore go-results')
assert.deepEqual(await stored(), {}, 'Reset all did not clear stored overrides')

// Done closes the sheet; Preferences has a Shortcuts entry that opens it.
await evaluate(
  `[...document.querySelectorAll('.panel[aria-label="Keyboard shortcuts"] .foot button')].find((b) => b.innerText.trim() === 'Done')?.click()`,
)
await sleep(200)
assert.equal(await dialogOpen(), false, 'Done did not close the sheet')
await evaluate(`document.querySelector('button[aria-label="Preferences"]')?.click()`)
await waitFor(
  `document.querySelector('.panel[role="dialog"]')?.getAttribute('aria-label') === 'Preferences'`,
  3_000,
  'the Preferences dialog',
)
await evaluate(`(() => {
  const row = [...document.querySelectorAll('.panel[role="dialog"] .row')]
    .find((r) => r.querySelector('.label')?.textContent.trim() === 'Keyboard')
  row?.querySelector('button')?.click()
})()`)
await waitFor(`Boolean(document.querySelector('.panel[aria-label="Keyboard shortcuts"]'))`, 3_000, 'the shortcuts sheet from Preferences')
assert.equal(
  await evaluate(`Boolean(document.querySelector('.panel[aria-label="Preferences"]'))`),
  false,
  'Preferences stayed open behind the shortcuts sheet',
)

const { data } = await send('Page.captureScreenshot', { format: 'png' })
writeFileSync(out, Buffer.from(data, 'base64'))
console.log('shortcuts: ⌘1…⌘9 select the nine panels (6 left, 3 pinned right)')
console.log('shortcuts: editing, conflict Replace, reserved refusal, clear, reset and persistence')
console.log('shortcuts: reachable from Preferences as well as ⌘/')
console.log(`screenshot: ${out}`)
socket.close()
