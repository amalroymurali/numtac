<script lang="ts">
  import {
    parameterIndex,
    type ParameterEntry,
    type ParameterIndex,
    type ParameterValue,
  } from '../api'
  import { describeError } from '../errors'

  // The parameter ledger: every quantity a chapter has decided, the value in
  // force, the opinions still pending, and the history behind each value.
  // Current value first, then the links the log proves, then history on demand.
  let {
    chapterPath,
    onopen,
  }: { chapterPath: string; onopen: (id: string) => void } = $props()

  let index = $state<ParameterIndex | null>(null)
  let error = $state<string | null>(null)
  let loading = $state(true)
  let filter = $state('')
  /** `null` means "now"; a number is a position in the log. */
  let asOf = $state<number | null>(null)
  let expanded = $state<string | null>(null)
  let focus = $state<string | null>(null)

  $effect(() => {
    const target = chapterPath
    let cancelled = false
    loading = true
    error = null
    void (async () => {
      try {
        const next = await parameterIndex(target)
        if (cancelled) return
        index = next
      } catch (cause) {
        if (cancelled) return
        index = null
        error = describeError(cause)
      } finally {
        if (!cancelled) loading = false
      }
    })()
    return () => {
      cancelled = true
    }
  })

  let order = $derived(index?.order ?? [])
  let atNow = $derived(asOf === null || asOf >= order.length - 1)

  /** The value in force at the chosen point of the log. */
  function valueAt(entry: ParameterEntry, position: number | null): ParameterValue | null {
    if (position === null) return entry.current
    return (
      entry.values
        .filter((value) => value.settled && value.order <= position)
        .sort((left, right) => right.order - left.order)[0] ?? null
    )
  }

  /** The other parameters that changed with the focused one, in either direction. */
  let linked = $derived.by(() => {
    const names = new Set<string>()
    if (!focus || !index) return names
    const entry = index.parameters.find((item) => item.name === focus)
    if (!entry) return names
    const shown = valueAt(entry, asOf)
    for (const name of shown?.changedWith ?? []) names.add(name)
    for (const item of index.parameters) {
      if (item.name === focus) continue
      const value = valueAt(item, asOf)
      if (value?.changedWith.includes(focus)) names.add(item.name)
    }
    return names
  })

  let groups = $derived.by(() => {
    const needle = filter.trim().toLowerCase()
    const byCategory = new Map<string, ParameterEntry[]>()
    for (const entry of index?.parameters ?? []) {
      if (needle && !entry.name.toLowerCase().includes(needle)) continue
      const list = byCategory.get(entry.category) ?? []
      list.push(entry)
      byCategory.set(entry.category, list)
    }
    return [...byCategory.entries()].map(([category, rows]) => ({ category, rows }))
  })

  let total = $derived(index?.parameters.length ?? 0)
  let shownCount = $derived(groups.reduce((sum, group) => sum + group.rows.length, 0))

  function when(stamp: string | null | undefined): string {
    if (!stamp) return 'no decision time'
    const date = new Date(stamp)
    if (Number.isNaN(date.getTime())) return stamp
    const day = date.toLocaleDateString([], { day: '2-digit', month: 'short' })
    const time = date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
    return `${day} ${time}`
  }

  function toggle(name: string): void {
    expanded = expanded === name ? null : name
  }

  function statusTone(status: string | undefined): string {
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

  function asOfLabel(position: number): string {
    const point = order[position]
    return point ? when(point.timestamp) : `block ${position + 1}`
  }

  function setAsOf(value: number | null): void {
    asOf = value === null || value >= order.length - 1 ? null : Math.max(0, value)
  }
</script>

{#if error}
  <p class="note error" role="alert">{error}</p>
{:else if loading}
  <p class="note">Indexing the decisions…</p>
{:else if total === 0}
  <p class="note">
    No parameter has been decided yet. Add a <code>### Values</code> section to a
    decision (<code>- mesh.dx = 1.6 mm</code>) and it appears here.
  </p>
{:else}
  <div class="ledger-bar">
    <input
      type="search"
      class="search"
      placeholder="Find a parameter…"
      spellcheck="false"
      bind:value={filter}
    />
    <span class="meta">{shownCount} / {total}</span>
    <span class="spacer"></span>
    <span class="asof-label">{atNow ? 'as of now' : `as of ${asOfLabel(asOf ?? 0)}`}</span>
    <input
      type="range"
      class="asof"
      min="0"
      max={Math.max(0, order.length - 1)}
      step="1"
      value={asOf ?? Math.max(0, order.length - 1)}
      oninput={(event) => setAsOf(Number(event.currentTarget.value))}
      title="Rewind the whole ledger to the state at a point in the log"
    />
    {#if !atNow}
      <button type="button" class="ghost small" onclick={() => setAsOf(null)}>Now</button>
    {/if}
  </div>

  <div class="ledger">
    {#each groups as group (group.category)}
      <section class="group">
        <header class="group-head">
          <span class="category">{group.category}</span>
          <span class="count">{group.rows.length}</span>
        </header>

        {#each group.rows as entry (entry.name)}
          {@const shown = valueAt(entry, asOf)}
          {@const pending = atNow ? entry.pending : []}
          <div
            class="param"
            class:focus={focus === entry.name}
            class:linked={linked.has(entry.name)}
            class:dimmed={focus !== null && focus !== entry.name && !linked.has(entry.name)}
            data-parameter={entry.name}
          >
            <button
              type="button"
              class="row"
              aria-expanded={expanded === entry.name}
              onclick={() => toggle(entry.name)}
              onmouseenter={() => (focus = entry.name)}
              onmouseleave={() => (focus = null)}
              onfocus={() => (focus = entry.name)}
              onblur={() => (focus = null)}
            >
              <span class="name">{entry.name}</span>
              <span class="value">{shown?.value ?? '—'}</span>
              {#if pending.length > 0}
                <span class="pending" title="an unsigned opinion, not the value in force">
                  proposed: {pending.map((item) => item.value).join(' / ')}
                </span>
              {/if}
              <span class="status {statusTone(shown?.status)}">{shown?.status ?? 'UNDECIDED'}</span>
              <span class="when">{when(shown?.timestamp)}</span>
              <span class="count-history">{entry.values.length} value{entry.values.length === 1 ? '' : 's'}</span>
              <span class="chev">{expanded === entry.name ? '▾' : '▸'}</span>
            </button>

            {#if expanded === entry.name}
              <div class="history">
                {#each entry.values as value (value.order + ':' + value.decisionId)}
                  <button
                    type="button"
                    class="hist"
                    class:current={shown?.order === value.order && shown?.decisionId === value.decisionId}
                    title="Open this decision"
                    onclick={() => onopen(value.decisionId)}
                  >
                    <span class="hvalue">{value.value}</span>
                    <span class="hstatus {statusTone(value.status)}">{value.status}</span>
                    <span class="hwhen">{when(value.timestamp)}</span>
                    <span class="hwhat">{value.what ?? '—'}</span>
                    {#if value.changedWith.length > 0}
                      <span class="hlink">changed with {value.changedWith.join(', ')}</span>
                    {/if}
                  </button>
                {/each}
                {#if entry.pending.length > 0 && !atNow}
                  <p class="hint">Pending opinions are hidden while rewound.</p>
                {/if}
              </div>
            {/if}
          </div>
        {/each}
      </section>
    {/each}

    {#if groups.length === 0}
      <p class="note">No parameter matches “{filter}”.</p>
    {/if}
  </div>
{/if}

<style>
  .ledger-bar {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.35rem 0.7rem;
    border-bottom: 1px solid var(--border);
    flex: none;
  }

  .search {
    font: inherit;
    font-size: 0.75rem;
    color: var(--text);
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.2rem 0.45rem;
    width: 15rem;
  }

  .search:focus {
    outline: none;
    border-color: var(--accent);
  }

  .meta,
  .asof-label {
    font-size: 0.7rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .spacer {
    flex: 1;
  }

  .asof {
    width: 12rem;
  }

  .ghost.small {
    font: inherit;
    font-size: 0.7rem;
    color: var(--text);
    background: none;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.1rem 0.45rem;
    cursor: pointer;
  }

  .ledger {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0.5rem 0.7rem 1rem;
  }

  .group {
    margin-bottom: 0.7rem;
  }

  .group-head {
    display: flex;
    align-items: baseline;
    gap: 0.5rem;
    padding: 0.25rem 0.2rem;
  }

  .category {
    font-size: 0.66rem;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .count {
    font-size: 0.66rem;
    color: var(--muted);
  }

  .param {
    border: 1px solid var(--border);
    border-radius: 6px;
    margin-bottom: 0.3rem;
    background: var(--panel);
    transition: opacity 120ms ease;
  }

  .param.linked {
    border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
    box-shadow: inset 2px 0 0 var(--accent);
  }

  .param.dimmed {
    opacity: 0.45;
  }

  .row {
    display: grid;
    grid-template-columns: minmax(11rem, 17rem) minmax(6rem, 1fr) auto auto auto auto auto;
    align-items: baseline;
    gap: 0.6rem;
    width: 100%;
    font: inherit;
    font-size: 0.78rem;
    color: var(--text);
    background: none;
    border: none;
    padding: 0.3rem 0.55rem;
    cursor: pointer;
    text-align: left;
  }

  .row:hover {
    background: var(--hover);
  }

  .name {
    font-family: var(--mono);
    font-size: 0.74rem;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .value {
    justify-self: start;
    font-size: 0.86rem;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pending {
    font-size: 0.7rem;
    color: var(--warn);
    white-space: nowrap;
  }

  .status {
    font-size: 0.62rem;
    letter-spacing: 0.04em;
    padding: 0 0.35rem;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    color: var(--muted);
    white-space: nowrap;
  }

  .status.ok,
  .hstatus.ok {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 45%, var(--border-strong));
  }

  .status.warn,
  .hstatus.warn {
    color: var(--warn);
    border-color: color-mix(in srgb, var(--warn) 45%, var(--border-strong));
  }

  .status.danger,
  .hstatus.danger {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 45%, var(--border-strong));
  }

  .when,
  .count-history {
    font-size: 0.7rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .chev {
    color: var(--muted);
  }

  .history {
    border-top: 1px solid var(--border);
    padding: 0.25rem 0.35rem 0.35rem;
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
  }

  .hist {
    display: grid;
    grid-template-columns: minmax(7rem, auto) auto auto minmax(0, 1fr) auto;
    align-items: baseline;
    gap: 0.5rem;
    width: 100%;
    font: inherit;
    font-size: 0.74rem;
    color: var(--text);
    background: none;
    border: 1px solid transparent;
    border-radius: 5px;
    padding: 0.18rem 0.35rem;
    cursor: pointer;
    text-align: left;
  }

  .hist:hover {
    background: var(--hover);
  }

  .hist.current {
    border-color: color-mix(in srgb, var(--accent) 35%, var(--border));
  }

  .hvalue {
    font-weight: 600;
    white-space: nowrap;
  }

  .hstatus {
    font-size: 0.6rem;
    letter-spacing: 0.04em;
    color: var(--muted);
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    padding: 0 0.3rem;
    white-space: nowrap;
  }

  .hwhen {
    font-size: 0.7rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .hwhat {
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .hlink {
    font-size: 0.66rem;
    color: var(--accent);
    white-space: nowrap;
  }

  .hint {
    margin: 0.2rem 0.35rem 0;
    font-size: 0.68rem;
    color: var(--muted);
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
