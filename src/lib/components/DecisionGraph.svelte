<script lang="ts">
  import { tick } from 'svelte'
  import { listDecisionBlocks, type Decision } from '../api'
  import { describeError } from '../errors'

  // Read-only top-down view of the append-only log: one lane per decision id,
  // one row per timestamp, one edge per consecutive pair of blocks.
  //
  // The log is large — a chapter can hold a hundred blocks across forty lanes —
  // so the drawing is never scaled to fit the panel. It is laid out at its real
  // size inside a two-axis scroll area, and a zoom control gives the overview
  // when it is wanted. Shrinking 11 px text into a 1500 px panel is what made
  // the old view unreadable.
  let {
    chapterPath,
    onopen,
  }: { chapterPath: string; onopen: (id: string) => void } = $props()

  const NODE_W = 208
  const NODE_H = 56
  const LANE_GAP = 236
  const ROW_GAP = 74
  const HEADER_H = 40
  const MAX_TEXT = 30
  const ZOOM_MIN = 0.1
  const ZOOM_MAX = 1.6

  let blocks = $state<Decision[]>([])
  let error = $state<string | null>(null)
  let loading = $state(true)
  let zoom = $state(1)
  let viewport = $state<HTMLDivElement>()
  let scrolled = false

  // The graph loads its own blocks, so unmounting it and showing it again
  // refetches: a block appended while the table was up still reaches the graph.
  $effect(() => {
    const target = chapterPath
    let cancelled = false
    loading = true
    error = null
    void (async () => {
      try {
        const next = await listDecisionBlocks(target)
        if (cancelled) return
        blocks = next
      } catch (cause) {
        if (cancelled) return
        blocks = []
        error = describeError(cause)
      } finally {
        if (!cancelled) loading = false
      }
    })()
    return () => {
      cancelled = true
    }
  })

  // Open on the newest blocks: the bottom of the time axis is where the work
  // in progress is, and scrolling there from the top is a chore.
  $effect(() => {
    if (loading || !viewport || scrolled) return
    scrolled = true
    void tick().then(() => {
      if (viewport) viewport.scrollTop = viewport.scrollHeight
    })
  })

  interface Node {
    /** The lane's id: `block.id`, or a line-derived one for an unidentifiable block. */
    id: string
    /** Position in `blocks`, so each key is unique even when ids repeat. */
    at: number
    block: Decision
    x: number
    y: number
    /** The newest block of its lane: drawn at full opacity. */
    last: boolean
  }

  interface Lane {
    id: string
    /** The newest block's What, shown above the lane. */
    title: string
    nodes: Node[]
  }

  const layout = $derived.by(() => {
    // Lanes in first-appearance order.
    const order: string[] = []
    const byId = new Map<string, number[]>()
    // Rows in the order `listDecisionBlocks` returns the blocks: blocks that
    // share a timestamp share a row, and an unstamped block gets its own.
    const rowAt: number[] = []
    const rowOfStamp = new Map<string, number>()
    let nextRow = 0

    blocks.forEach((block, at) => {
      const id = block.id ?? `line-${block.line}`
      const seen = byId.get(id)
      if (seen) seen.push(at)
      else {
        byId.set(id, [at])
        order.push(id)
      }

      const stamp = typeof block.timestamp === 'string' ? block.timestamp : ''
      if (stamp !== '' && rowOfStamp.has(stamp)) {
        rowAt[at] = rowOfStamp.get(stamp)!
      } else {
        rowAt[at] = nextRow
        if (stamp !== '') rowOfStamp.set(stamp, nextRow)
        nextRow += 1
      }
    })

    const lanes: Lane[] = order.map((id, index) => {
      const ats = byId.get(id)!
      const nodes = ats.map((at, position) => ({
        id,
        at,
        block: blocks[at],
        x: index * LANE_GAP,
        y: HEADER_H + rowAt[at] * ROW_GAP,
        last: position === ats.length - 1,
      }))
      const newest = nodes[nodes.length - 1]?.block
      return {
        id,
        title: truncate(
          (newest?.what ?? newest?.action ?? newest?.heading ?? id).replace(/\s+/g, ' ').trim(),
          MAX_TEXT,
        ),
        nodes,
      }
    })

    return {
      lanes,
      width: Math.max(1, lanes.length) * LANE_GAP + NODE_W,
      height: HEADER_H + Math.max(1, nextRow) * ROW_GAP + NODE_H,
    }
  })

  const viewBox = $derived(`0 0 ${layout.width} ${layout.height}`)

  /** The panel's status palette, as a class name on the node. */
  function tone(status: string): string {
    switch (status) {
      case 'SIGNED':
      case 'EXECUTED':
        return 'ok'
      case 'PROPOSED':
        return 'warn'
      case 'REJECTED':
        return 'danger'
      default:
        return 'muted'
    }
  }

  /** The label depends on the newer block only; the older one is kept for the pair. */
  function labelFor(_prev: Decision, next: Decision): string {
    return next.status === 'PROPOSED' ? 'revised' : next.status.toLowerCase()
  }

  function truncate(line: string, max: number): string {
    return line.length > max ? `${line.slice(0, max - 1)}…` : line
  }

  /** `2026-12-04T09:54:21Z` reads as `04 Dec 09:54`, not as a machine string. */
  function when(stamp: string | null): string {
    if (!stamp) return 'no decision time'
    const date = new Date(stamp)
    if (Number.isNaN(date.getTime())) return stamp
    const day = date.toLocaleDateString([], { day: '2-digit', month: 'short' })
    const time = date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
    return `${day} ${time}`
  }

  function summary(block: Decision): string {
    const line = (block.what ?? block.action ?? block.heading ?? '')
      .replace(/\s+/g, ' ')
      .trim()
    return truncate(line, MAX_TEXT)
  }

  /** Bottom-centre of one node to the top-centre of the next. */
  function edgePath(from: Node, to: Node): string {
    const x = from.x + NODE_W / 2
    const y0 = from.y + NODE_H
    const y1 = to.y
    const mid = (y0 + y1) / 2
    return `M ${x} ${y0} C ${x} ${mid}, ${x} ${mid}, ${x} ${y1}`
  }

  function clampZoom(value: number): number {
    return Math.round(Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, value)) * 100) / 100
  }

  function stepZoom(delta: number): void {
    zoom = clampZoom(zoom + delta)
  }

  function resetZoom(): void {
    zoom = 1
  }

  /** Shrinks the drawing until it fits the viewport, for an overview. */
  function fit(): void {
    if (!viewport) return
    const scale = Math.min(
      viewport.clientWidth / layout.width,
      viewport.clientHeight / layout.height,
    )
    zoom = clampZoom(scale)
  }
</script>

{#if error}
  <p class="note error" role="alert">{error}</p>
{:else if loading}
  <p class="note">Loading…</p>
{:else if layout.lanes.length === 0}
  <p class="note">No blocks in the log yet.</p>
{:else}
  <div class="graph-bar">
    <span class="graph-meta">
      {layout.lanes.length} decision{layout.lanes.length === 1 ? '' : 's'} ·
      {blocks.length} block{blocks.length === 1 ? '' : 's'}
    </span>
    <span class="spacer"></span>
    <button type="button" class="zoom" title="Zoom out" onclick={() => stepZoom(-0.1)}>−</button>
    <button type="button" class="zoom pct" title="Back to 100 %" onclick={resetZoom}>
      {Math.round(zoom * 100)} %
    </button>
    <button type="button" class="zoom" title="Zoom in" onclick={() => stepZoom(0.1)}>+</button>
    <button type="button" class="zoom fit" title="Shrink to show the whole graph" onclick={fit}>
      Fit
    </button>
  </div>

  <div class="graph-scroll" bind:this={viewport}>
    <svg
      class="graph"
      {viewBox}
      width={layout.width * zoom}
      height={layout.height * zoom}
      role="group"
      aria-label="Decision history: one lane per decision, blocks in time order"
    >
      {#each layout.lanes as lane (lane.id)}
        <g class="lane">
          <text class="lane-title" x={lane.nodes[0].x} y={HEADER_H - 14}>{lane.title}</text>
          <line
            class="lane-rule"
            x1={lane.nodes[0].x}
            x2={lane.nodes[0].x + NODE_W}
            y1={HEADER_H - 6}
            y2={HEADER_H - 6}
          />

          {#each lane.nodes as node, at (node.at)}
            {#if at < lane.nodes.length - 1}
              {@const next = lane.nodes[at + 1]}
              <path
                class="edge"
                data-graph-edge
                data-label={labelFor(node.block, next.block)}
                d={edgePath(node, next)}
              />
              <text
                class="edge-label"
                x={node.x + NODE_W / 2 + 7}
                y={(node.y + NODE_H + next.y) / 2 + 3}
              >{labelFor(node.block, next.block)}</text>
            {/if}
          {/each}

          {#each lane.nodes as node (node.at)}
            <g
              class="node {tone(node.block.status)}"
              class:history={!node.last}
              class:current={node.last}
              data-graph-node
              data-decision={node.id}
              data-status={node.block.status}
              data-y={node.y}
              role="button"
              tabindex="0"
              transform={`translate(${node.x} ${node.y})`}
              onclick={() => onopen(node.id)}
              onkeydown={(event) => {
                if (event.key === 'Enter' || event.key === ' ') {
                  event.preventDefault()
                  onopen(node.id)
                }
              }}
            >
              <title>{node.block.what ?? node.block.action ?? node.block.heading}</title>
              <rect width={NODE_W} height={NODE_H} rx="6" />
              <text class="status" x="10" y="17">{node.block.status}</text>
              <text class="what" x="10" y="34">{summary(node.block)}</text>
              <text class="when" x="10" y="48">{when(node.block.timestamp)}</text>
            </g>
          {/each}
        </g>
      {/each}
    </svg>
  </div>
{/if}

<style>
  .graph-bar {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.3rem 0.7rem;
    border-bottom: 1px solid var(--border);
    flex: none;
  }

  .graph-meta {
    font-size: 0.7rem;
    color: var(--muted);
  }

  .spacer {
    flex: 1;
  }

  .zoom {
    font: inherit;
    font-size: 0.7rem;
    color: var(--text);
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.1rem 0.45rem;
    cursor: pointer;
  }

  .zoom:hover {
    background: var(--hover);
  }

  .zoom.pct {
    font-variant-numeric: tabular-nums;
    min-width: 3.4rem;
  }

  .graph-scroll {
    flex: 1;
    min-height: 0;
    width: 100%;
    overflow: auto;
    background: var(--panel);
  }

  .graph {
    display: block;
  }

  .lane-title {
    font-size: 11px;
    font-weight: 600;
    fill: var(--text);
  }

  .lane-rule {
    stroke: var(--border);
    stroke-width: 1;
  }

  .node {
    cursor: pointer;
  }

  .node rect {
    fill: var(--panel-alt);
    stroke: var(--border-strong);
    stroke-width: 1;
  }

  .node.ok rect {
    fill: color-mix(in srgb, var(--ok) 10%, var(--panel-alt));
    stroke: color-mix(in srgb, var(--ok) 55%, var(--border-strong));
  }

  .node.warn rect {
    fill: color-mix(in srgb, var(--warn) 13%, var(--panel-alt));
    stroke: color-mix(in srgb, var(--warn) 55%, var(--border-strong));
  }

  .node.danger rect {
    fill: color-mix(in srgb, var(--danger) 10%, var(--panel-alt));
    stroke: color-mix(in srgb, var(--danger) 55%, var(--border-strong));
  }

  .node.history {
    opacity: 0.6;
  }

  .node.current {
    opacity: 1;
  }

  .node:hover rect,
  .node:focus-visible rect {
    stroke-width: 2;
  }

  .node:focus-visible {
    outline: none;
  }

  .node .status {
    font-size: 9.5px;
    font-weight: 600;
    letter-spacing: 0.06em;
    fill: var(--muted);
  }

  .node .what {
    font-size: 12px;
    fill: var(--text);
  }

  .node .when {
    font-family: var(--mono);
    font-size: 9.5px;
    fill: var(--muted);
  }

  .edge {
    fill: none;
    stroke: var(--border-strong);
    stroke-width: 1.4;
  }

  .edge-label {
    font-family: var(--mono);
    font-size: 9px;
    fill: var(--muted);
  }

  .note {
    margin: 0;
    padding: 0.7rem;
    font-size: 0.78rem;
    color: var(--muted);
  }

  .note.error {
    color: var(--danger);
  }
</style>
