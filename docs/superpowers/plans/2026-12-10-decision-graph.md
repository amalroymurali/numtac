# Decision Graph Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a read-only, top-down time graph of a chapter's decision log to the Decisions panel, without changing the decision model.

**Architecture:** `list_decisions` collapses the log to one row per id, so the graph needs the raw blocks. A new read-only command `list_decision_blocks` returns every parsed block in file order; a new `DecisionGraph.svelte` groups them into lanes by id, lays them out top-down by timestamp and draws the transitions as an SVG. The existing viewer popup is reused.

**Tech Stack:** Rust (Tauri command), Svelte 5, hand-written SVG, headless-Chrome QA via CDP.

**Spec:** `docs/superpowers/specs/2026-12-10-decision-graph-design.md`

## Global Constraints

- **Do not rebuild or relaunch the app.** This ships with the v2 build. `npm run check`, `cargo test --lib --offline` and the QA scripts only.
- Read-only: no command in this plan writes a file.
- No new dependency: the graph is hand-drawn SVG.
- No schema change, no signature change, nothing re-signed.
- Blocks without `### What` fall back to `action`, exactly like the table.
- Every Rust test run uses `PATH=$HOME/.cargo/bin:$PATH cargo test --lib --offline`.

## Review Focus

- A log where one id has 30+ blocks: the lane is tall, the panel scrolls, nothing is clipped.
- Blocks with no timestamp (`UNMARKED`): equal vertical steps, no overlap.
- An id with a single block: one node, no edge.
- A surprise block: drawn like a decision, coloured by status.
- An id edited after signing: the old block is gone from the log, so the lane has no phantom node.

---

### Task 1: Read every block of the log

**Files:**
- Modify: `src-tauri/src/decision_log.rs` (add `list_blocks` beside `list_decisions`)
- Modify: `src-tauri/src/commands.rs` (add `list_decision_blocks`)
- Modify: `src-tauri/src/lib.rs` (register the command)
- Modify: `src/lib/api.ts` (add `listDecisionBlocks`)

**Interfaces:**
- Produces: `pub fn list_blocks(chapter: &Path) -> AppResult<Vec<Decision>>` — every parsed block in file order, no collapsing.
- Produces: `listDecisionBlocks(chapterPath: string): Promise<Decision[]>`.

- [ ] **Step 1: Write the failing test** in `src-tauri/src/decision_log.rs`'s `#[cfg(test)] mod tests`:

```rust
#[test]
fn list_blocks_keeps_every_block_in_file_order() {
    let dir = tempdir();
    write_decisions(
        &dir,
        "## Decision 2026-11-28T09:12:00Z [PROPOSED]\n- id: abc12345\n- action: first\n\n\
         ## Decision 2026-11-29T09:12:00Z [SIGNED]\n- id: abc12345\n- action: first\n\n\
         ## Decision 2026-11-30T09:12:00Z [EXECUTED]\n- id: abc12345\n- action: first\n",
    );
    let blocks = list_blocks(&dir).unwrap();
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0].status, "PROPOSED");
    assert_eq!(blocks[2].status, "EXECUTED");
    assert_eq!(list_decisions(&dir).unwrap().len(), 1);
}
```

Reuse the module's existing temp-dir helper if one exists; otherwise `std::env::temp_dir().join(format!("nt-blocks-{}", std::process::id()))` with a `create_dir_all` and a `write_stage_file`-equivalent.

- [ ] **Step 2: Run the test and watch it fail**

Run: `PATH=$HOME/.cargo/bin:$PATH cargo test --lib --offline list_blocks`
Expected: FAIL — `cannot find function list_blocks`.

- [ ] **Step 3: Implement `list_blocks`** in `src-tauri/src/decision_log.rs`, directly after `list_decisions`:

```rust
/// Every block of the log, in file order, with no collapsing.
///
/// The graph needs the transitions; `list_decisions` keeps only the latest
/// block per id.
pub fn list_blocks(chapter: &Path) -> AppResult<Vec<Decision>> {
    let file = fs_guard::read_stage_file(chapter, "decisions")?;
    Ok(parse_decisions(&file.text))
}
```

- [ ] **Step 4: Add the command** in `src-tauri/src/commands.rs` after `list_decisions`:

```rust
/// Every block of the decisions log, for the graph. Read-only.
#[tauri::command]
pub fn list_decision_blocks(chapter_path: String) -> AppResult<Vec<Decision>> {
    decision_log::list_blocks(Path::new(&chapter_path))
}
```

Register `commands::list_decision_blocks,` next to `commands::list_decisions,` in `src-tauri/src/lib.rs`.

- [ ] **Step 5: Add the client wrapper** in `src/lib/api.ts` next to `listDecisions`:

```ts
/** Every block of the log in file order; the graph needs the transitions. */
export async function listDecisionBlocks(chapterPath: string): Promise<Decision[]> {
  return invoke<Decision[]>('list_decision_blocks', { chapterPath })
}
```

- [ ] **Step 6: Run the test and the type check**

Run: `PATH=$HOME/.cargo/bin:$PATH cargo test --lib --offline list_blocks` → PASS
Run: `npm run check` → 0 errors.

- [ ] **Step 7: Commit**

```bash
git add src-tauri/src/decision_log.rs src-tauri/src/commands.rs src-tauri/src/lib.rs src/lib/api.ts
git commit -m "feat: expose every decision block for the graph"
```

---

### Task 2: The demo keeps its blocks

**Files:**
- Modify: `src/demo.ts`

**Interfaces:**
- Produces: `decisionBlocksState: Decision[]`, the demo's mirror of the real block list.
- Produces: `case 'list_decision_blocks'` returning it.

- [ ] **Step 1: Add the state** beside `decisionsState`:

```ts
const decisionBlocksState = structuredClone(decisionsFixture) as Decision[]
```

- [ ] **Step 2: Add the command case** beside `case 'list_decisions'`:

```ts
case 'list_decision_blocks':
  return structuredClone(decisionBlocksState)
```

- [ ] **Step 3: Keep it in step with the log**

- In `decide`, after mutating `decision`, push a clone carrying the new status, timestamp, signature and `historyCount`: `decisionBlocksState.push({ ...decision })`.
- In `propose_entry` and `add_entry`, after `decisionsState.push(decision)`, push the same object to `decisionBlocksState`.
- In `edit_decision`, replace the id's blocks: `decisionBlocksState = decisionBlocksState.filter((b) => b.id !== decision.id)` then push `edited`. Use `splice(0, length, ...)` on the const array or change it to `let`.
- In `delete_entry`, remove the id's blocks.

- [ ] **Step 4: Add a seeding hook** so the QA can reach the review cases. In the `__NUMTAC_DEMO__` object, add:

```ts
seedBlocks(id: string, count: number, stamp: string | null = null) {
  for (let i = 0; i < count; i += 1) {
    decisionBlocksState.push({
      ...decisionBlocksState.find((b) => b.id === id)!,
      id,
      status: i % 2 === 0 ? 'SIGNED' : 'EXECUTED',
      timestamp: stamp,
      line: 10_000 + i,
      what: `Seeded block ${i + 1}`,
    })
  }
},
```

- [ ] **Step 5: Verify** `npm run check` → 0 errors.

- [ ] **Step 6: Commit**

```bash
git add src/demo.ts
git commit -m "feat: keep the demo's decision blocks for the graph"
```

---

### Task 3: The QA script (write it before the UI)

**Files:**
- Create: `tools/qa-decision-graph.mjs`

**Interfaces:**
- Consumes: the DOM contract below, produced by Task 4.
- DOM contract: `.graph-toggle button[data-mode="table"]` / `[data-mode="graph"]`; `svg.graph`; `[data-graph-node][data-decision][data-status]`; `[data-graph-edge][data-label]`; clicking a node opens `.log-dialog.viewer`.

- [ ] **Step 1: Write the script**, modelled on `tools/qa-decisions-edit.mjs` (same CDP `send`/`evaluate`/`waitFor`/`sleep` helpers, `QA_BASE` default `http://localhost:1420`, `?chapter=chapter-01&stage=decisions`):

```js
// 1. Sign the PROPOSED decision so its lane gains a second block.
await evaluate(`document.querySelector('tr[data-decision="7d1f0c4a"] button.sign')?.click()`)
await waitFor(`document.querySelector('tr[data-decision="7d1f0c4a"]')?.innerText.includes('SIGNED')`, 5_000, 'the signature')

// 2. Switch to the graph.
await evaluate(`document.querySelector('.graph-toggle button[data-mode="graph"]')?.click()`)
await waitFor(`Boolean(document.querySelector('svg.graph'))`, 3_000, 'the graph')

const state = await evaluate(`JSON.stringify({
  nodes: document.querySelectorAll('[data-graph-node]').length,
  edges: document.querySelectorAll('[data-graph-edge]').length,
  lane: [...document.querySelectorAll('[data-graph-node][data-decision="7d1f0c4a"]')].map((n) => n.dataset.status),
  labels: [...document.querySelectorAll('[data-graph-edge]')].map((e) => e.dataset.label),
  tableHidden: !document.querySelector('table'),
})`)
assert.ok(JSON.parse(state).nodes >= 5, 'the graph lost nodes')
assert.equal(JSON.parse(state).lane.length, 2, 'the signed lane does not show both blocks')
assert.deepEqual(JSON.parse(state).lane, ['PROPOSED', 'SIGNED'])
assert.ok(JSON.parse(state).labels.includes('signed'), 'no signed edge label')
assert.ok(JSON.parse(state).tableHidden, 'the table is still mounted')

// 3. A node opens the viewer.
await evaluate(`document.querySelector('[data-graph-node][data-decision="7d1f0c4a"]')?.dispatchEvent(new MouseEvent('click', { bubbles: true }))`)
await waitFor(`Boolean(document.querySelector('.log-dialog.viewer'))`, 3_000, 'the viewer')
await evaluate(`document.querySelector('.log-dialog.viewer header .ghost')?.click()`)

// 4. Back to the table.
await evaluate(`document.querySelector('.graph-toggle button[data-mode="table"]')?.click()`)
await waitFor(`Boolean(document.querySelector('table'))`, 3_000, 'the table')

// 5. The review cases: a tall lane, a block with no timestamp, a surprise.
await evaluate(`document.querySelector('.graph-toggle button[data-mode="graph"]')?.click()`)
await evaluate(`window.__NUMTAC_DEMO__.seedBlocks('7d1f0c4a', 30)`)
await sleep(400)
const tall = await evaluate(`JSON.stringify({
  lane: document.querySelectorAll('[data-graph-node][data-decision="7d1f0c4a"]').length,
  height: document.querySelector('svg.graph')?.getBoundingClientRect().height ?? 0,
  viewBox: document.querySelector('svg.graph')?.getAttribute('viewBox') ?? '',
  surprise: document.querySelectorAll('[data-graph-node][data-decision="9c4e2a11"]').length,
})`)
assert.ok(JSON.parse(tall).lane >= 31, 'the tall lane lost blocks')
assert.ok(JSON.parse(tall).height > 0, 'the svg has no height')
assert.ok(!/NaN|Infinity/.test(JSON.parse(tall).viewBox), 'the viewBox is not finite')
assert.ok(JSON.parse(tall).surprise >= 1, 'the surprise is missing from the graph')

await evaluate(`window.__NUMTAC_DEMO__.seedBlocks('c2b8e510', 3, null)`)
await sleep(400)
const unstamped = await evaluate(`JSON.stringify({
  nodes: document.querySelectorAll('[data-graph-node][data-decision="c2b8e510"]').length,
  ys: [...document.querySelectorAll('[data-graph-node][data-decision="c2b8e510"]')].map((n) => Number(n.dataset.y ?? NaN)),
})`)
assert.ok(JSON.parse(unstamped).nodes >= 4, 'the unstamped lane lost blocks')
assert.ok(JSON.parse(unstamped).ys.every((y) => Number.isFinite(y)), 'an unstamped node has no y')
```

End with the same `console.log('graph: …')` lines and screenshot line as the other QAs.

- [ ] **Step 2: Run it and watch it fail for the right reason**

Run: `node tools/qa-decision-graph.mjs /tmp/qa-graph.png`
Expected: timeout on "the graph" — `.graph-toggle` does not exist yet.

- [ ] **Step 3: Commit**

```bash
git add tools/qa-decision-graph.mjs
git commit -m "test: QA for the decision graph"
```

---

### Task 4: The graph and its toggle

**Files:**
- Create: `src/lib/components/DecisionGraph.svelte`
- Modify: `src/lib/components/DecisionsStage.svelte` (state, toggle, mount)

**Interfaces:**
- Consumes: `listDecisionBlocks` (Task 1).
- Produces: `DecisionGraph` with props `{ items: Decision[]; onopen: (id: string) => void }`.

- [ ] **Step 1: Implement `DecisionGraph.svelte`**

Props: `{ items, onopen }`. Local derived state:

```ts
const NODE_W = 190, NODE_H = 56, LANE_GAP = 230, ROW_GAP = 34

// Lanes in first-appearance order.
const lanes = $derived.by(() => {
  const order: string[] = []
  const byId = new Map<string, Decision[]>()
  for (const item of items) {
    const id = item.id ?? `line-${item.line}`
    if (!byId.has(id)) { byId.set(id, []); order.push(id) }
    byId.get(id)!.push(item)
  }
  return order.map((id) => ({ id, blocks: byId.get(id)! }))
})

// One y per block, ranked by timestamp (missing timestamps keep file order).
const rows = $derived.by(() => {
  const all = lanes.flatMap((lane) => lane.blocks.map((block) => ({ lane: lane.id, block })))
  const stamps = all.map((row) => row.block.timestamp ?? '')
  const distinct = [...new Set(stamps.filter(Boolean))].sort()
  return all.map((row) => ({
    ...row,
    y: stamps.length === 0 ? 0 : distinct.indexOf(row.block.timestamp ?? ''),
  }))
})
```

Render one `<svg class="graph">` with `viewBox="0 0 {lanes.length * LANE_GAP + NODE_W} {maxRow * ROW_GAP + NODE_H}"`, `width="100%"`, and a `<g>` per lane. Each node is a `<g data-graph-node data-decision={id} data-status={block.status} data-y={y} role="button" tabindex="0" onclick={() => onopen(id)}>` containing a `<rect>` (class by status) and `<text>` lines: short id (`id.slice(0, 8)`), status, and `(what ?? action ?? heading)` truncated to ~28 characters. Each consecutive pair in a lane is a `<path data-graph-edge data-label={labelFor(prev, next)} class="edge">` from the bottom-centre of the first to the top-centre of the second, plus a `<text>` label beside it.

`labelFor(prev, next)`: `next.status === 'PROPOSED' ? 'revised' : next.status.toLowerCase()`.

Keep all blocks visible (current = last in the lane gets `class="current"`, earlier ones `class="history"`). Container: `overflow-y: auto; max-height: 100%`.

- [ ] **Step 2: Wire it in `DecisionsStage.svelte`**

- State: `let viewMode = $state<'table' | 'graph'>('table')`, `let blocks = $state<Decision[]>([])`, `let blocksError = $state<string | null>(null)`.
- In `reloadLog()` (or wherever `listDecisions` is called), also call `listDecisionBlocks(chapter.path)` and assign; on error set `blocksError`.
- In the header, before the Console button, add:

```svelte
<span class="graph-toggle">
  <button type="button" data-mode="table" class:active={viewMode === 'table'} onclick={() => (viewMode = 'table')}>Table</button>
  <button type="button" data-mode="graph" class:active={viewMode === 'graph'} onclick={() => (viewMode = 'graph')}>Graph</button>
</span>
```

- Replace the `<div class="tables">` block with `{#if viewMode === 'graph'} <DecisionGraph items={blocks} onopen={(id) => (viewingId = id)} /> {:else} <div class="tables">…existing…</div> {/if}`.

- [ ] **Step 3: Run the QA**

Run: `node tools/qa-decision-graph.mjs /tmp/qa-graph.png`
Expected: the four `graph:` lines print, screenshot written.

- [ ] **Step 4: Run the type check**

Run: `npm run check` → 0 errors.

- [ ] **Step 5: Commit**

```bash
git add src/lib/components/DecisionGraph.svelte src/lib/components/DecisionsStage.svelte
git commit -m "feat: a top-down decision graph in the Decisions panel"
```

---

### Task 5: Document it

**Files:**
- Modify: `docs/panels.md` (Decisions section)

- [ ] **Step 1: Add a paragraph** after the What/Why paragraph: the `Table | Graph` toggle, time down the page, one lane per decision id, transitions labelled, the last block is the current state, clicking opens the viewer, and that it is read-only and shows only what the log records (no cross-decision relations).

- [ ] **Step 2: Commit**

```bash
git add docs/panels.md
git commit -m "docs: the decision graph"
```
