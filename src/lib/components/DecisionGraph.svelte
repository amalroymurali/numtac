<script lang="ts">
  import { listDecisionBlocks, type Decision } from '../api'
  import { describeError } from '../errors'

  // Read-only top-down view of the append-only log: one lane per decision id,
  // one row per timestamp, one edge per consecutive pair of blocks.
  let {
    chapterPath,
    onopen,
  }: { chapterPath: string; onopen: (id: string) => void } = $props()

  const NODE_W = 190
  const NODE_H = 56
  const LANE_GAP = 230
  const ROW_GAP = 96
  const MAX_TEXT = 28

  let blocks = $state<Decision[]>([])
  let error = $state<string | null>(null)
  let loading = $state(true)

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
      return {
        id,
        nodes: ats.map((at, position) => ({
          id,
          at,
          block: blocks[at],
          x: index * LANE_GAP,
          y: rowAt[at] * ROW_GAP,
          last: position === ats.length - 1,
        })),
      }
    })

    return {
      lanes,
      width: Math.max(1, lanes.length) * LANE_GAP + NODE_W,
      height: Math.max(1, nextRow) * ROW_GAP + NODE_H,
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

  function summary(block: Decision): string {
    const line = (block.what ?? block.action ?? block.heading ?? '')
      .replace(/\s+/g, ' ')
      .trim()
    return line.length > MAX_TEXT ? `${line.slice(0, MAX_TEXT - 1)}…` : line
  }

  /** Bottom-centre of one node to the top-centre of the next. */
  function edgePath(from: Node, to: Node): string {
    const x = from.x + NODE_W / 2
    const y0 = from.y + NODE_H
    const y1 = to.y
    const mid = (y0 + y1) / 2
    return `M ${x} ${y0} C ${x} ${mid}, ${x} ${mid}, ${x} ${y1}`
  }
</script>

{#if error}
  <p class="note error" role="alert">{error}</p>
{:else if loading}
  <p class="note">Loading…</p>
{:else if layout.lanes.length === 0}
  <p class="note">No blocks in the log yet.</p>
{:else}
  <div class="graph-scroll">
    <svg
      class="graph"
      {viewBox}
      width="100%"
      role="group"
      aria-label="Decision history: one lane per decision, blocks in time order"
    >
      {#each layout.lanes as lane (lane.id)}
        <g class="lane">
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
              <text class="id" x="10" y="18">{node.id.slice(0, 8)}</text>
              <text class="status" x="10" y="33">{node.block.status}</text>
              <text class="what" x="10" y="47">{summary(node.block)}</text>
            </g>
          {/each}
        </g>
      {/each}
    </svg>
  </div>
{/if}

<style>
  .graph-scroll {
    flex: 1;
    min-height: 0;
    max-height: 100%;
    width: 100%;
    overflow-y: auto;
    overflow-x: hidden;
  }

  .graph {
    display: block;
    width: 100%;
    height: auto;
  }

  .node {
    cursor: pointer;
  }

  .node rect {
    fill: var(--panel);
    stroke: var(--border-strong);
    stroke-width: 1;
  }

  .node.ok rect {
    fill: color-mix(in srgb, var(--ok) 9%, var(--panel));
    stroke: color-mix(in srgb, var(--ok) 55%, var(--border-strong));
  }

  .node.warn rect {
    fill: color-mix(in srgb, var(--warn) 12%, var(--panel));
    stroke: color-mix(in srgb, var(--warn) 55%, var(--border-strong));
  }

  .node.danger rect {
    fill: color-mix(in srgb, var(--danger) 9%, var(--panel));
    stroke: color-mix(in srgb, var(--danger) 55%, var(--border-strong));
  }

  .node.history {
    opacity: 0.55;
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

  .node .id {
    font-family: var(--mono);
    font-size: 11px;
    fill: var(--text);
  }

  .node .status {
    font-size: 9px;
    letter-spacing: 0.06em;
    fill: var(--muted);
  }

  .node .what {
    font-size: 10.5px;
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
