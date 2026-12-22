<script lang="ts">
  import type { BillboardCard, BillboardSection } from '../api'

  let {
    card,
    sectionTitle,
    index,
    count,
    sections,
    duplicate = false,
    confirmRemove = false,
    signing = false,
    scanbusy = false,
    onedit,
    onrevise,
    onretire,
    onsign,
    onrestore,
    onremove,
    onmovecard,
    onopendecision,
  }: {
    card: BillboardCard
    sectionTitle: string
    index: number
    count: number
    sections: BillboardSection[]
    duplicate?: boolean
    confirmRemove?: boolean
    signing?: boolean
    scanbusy?: boolean
    onedit: (card: BillboardCard) => void
    onrevise: (card: BillboardCard) => void
    onretire: (card: BillboardCard) => void
    onsign: (card: BillboardCard) => void
    onrestore: (card: BillboardCard) => void
    onremove: (card: BillboardCard) => void
    onmovecard: (card: BillboardCard, section: string, index: number) => void
    onopendecision: (id: string) => void
  } = $props()

  let active = $derived(
    card.state === 'signed' ||
      card.state === 'revising' ||
      card.state === 'stale' ||
      card.state === 'retiring',
  )
  let malformed = $derived(card.state === 'malformed' || Boolean(card.parseError))
  let moveTargets = $derived(
    sections.filter((section) => !section.synthetic && section.title !== sectionTitle),
  )
  let canSign = $derived(
    !malformed &&
      card.rows.length > 0 &&
      !duplicate &&
      (card.valueErrors?.length ?? 0) === 0 &&
      !signing &&
      !scanbusy &&
      (card.state === 'draft' || card.state === 'retired'),
  )
  let statusLabel = $derived(
    card.state === 'signed'
      ? 'SIGNED · IN FORCE'
      : card.state === 'revising'
        ? 'REVISING · SIGNED VALUES STILL IN FORCE'
        : card.state === 'stale'
          ? 'STALE · SIGNED VALUES STILL IN FORCE'
          : card.state === 'retiring'
            ? 'RETIRING · IN FORCE UNTIL SIGNED'
            : card.state === 'awaitingSignature'
              ? 'AWAITING SIGNATURE · NOT IN FORCE'
              : card.state === 'retired'
                ? 'RETIRED · NOT IN FORCE'
                : card.state === 'missing'
                  ? 'MISSING FROM BOARD · SIGNED MANDATE IN FORCE'
                  : card.state === 'malformed'
                    ? 'MALFORMED CARD'
                    : 'UNSIGNED · NOT IN FORCE',
  )

  function normalizeVar(name: string): string {
    let text = name.trim()
    for (let i = 0; i < 4; i += 1) {
      if (
        text.length >= 2 &&
        ((text.startsWith('$') && text.endsWith('$')) ||
          (text.startsWith('`') && text.endsWith('`')) ||
          (text.startsWith('*') && text.endsWith('*')))
      ) {
        text = text.slice(1, -1).trim()
      } else break
    }
    return text.replace(/[{}]/g, '').replace(/\s*_\s*/g, '_').toLowerCase()
  }

  function equivalentValue(a: string, b: string): boolean {
    const norm = (value: string) =>
      value
        .replace(/\u2212/g, '-')
        .replace(/π/g, 'pi')
        .trim()
        .replace(/\s+/g, ' ')
    const parse = (value: string) => {
      const match = /^([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)\s*(.*)$/.exec(value)
      if (!match) return null
      const num = Number(match[1])
      return Number.isFinite(num) ? { num, unit: match[2].trim() } : null
    }
    const left = norm(a)
    const right = norm(b)
    const p = parse(left)
    const q = parse(right)
    if (p && q) {
      if (p.unit !== q.unit) return false
      const scale = Math.max(Math.abs(p.num), Math.abs(q.num), 1)
      return Math.abs(p.num - q.num) <= 1e-12 * scale
    }
    if (p || q) return false
    return left.toLowerCase() === right.toLowerCase()
  }

  let diffNotes = $derived.by(() => {
    if (card.state !== 'stale' || !card.mandate) return []
    const notes: string[] = []
    const mandate = card.mandate.rows
    const file = card.rows
    for (const row of file) {
      const signed = mandate.find(
        (item) => normalizeVar(item.variable) === normalizeVar(row.variable),
      )
      if (!signed) notes.push(`${row.variable}: added on board (not in signed card)`)
      else if (!equivalentValue(signed.value, row.value)) {
        notes.push(`${row.variable}: signed ${signed.value}, board ${row.value}`)
      }
    }
    for (const signed of mandate) {
      if (!file.some((row) => normalizeVar(row.variable) === normalizeVar(signed.variable))) {
        notes.push(`${signed.variable}: missing from board (signed ${signed.value})`)
      }
    }
    return notes
  })

  function openProposal(): void {
    const id = card.proposal?.decisionId
    if (id) onopendecision(id)
  }

  function openMandate(): void {
    const id = card.mandate?.decisionId
    if (id) onopendecision(id)
  }
</script>

<article
  class="card state-{card.state}"
  class:missing={card.missing}
  data-state={card.state}
  data-card-title={card.title}
  data-section={sectionTitle}
>
  <header class="card-head">
    <div class="title-block">
      <h3>{card.title}</h3>
      <span class="kind">{card.missing ? 'signed mandate placeholder' : 'variable / value card'}</span>
    </div>
    {#if card.state === 'signed'}
      <span class="seal" title="Signed Decision in force">
        <span class="seal-mark" aria-hidden="true">✓</span>
        <span>SIGNED</span>
      </span>
    {:else if active}
      <span class="seal outline" title="Signed mandate still in force">{card.state.toUpperCase()}</span>
    {/if}
  </header>

  <div class="status-strip">
    <span class="dot" aria-hidden="true"></span>
    <span>{statusLabel}</span>
    {#if duplicate}
      <span class="dup">duplicate title</span>
    {/if}
  </div>

  {#if card.parseError}
    <p class="parse-error" role="alert">{card.parseError}</p>
  {/if}

  {#if (card.valueErrors?.length ?? 0) > 0}
    <div class="value-error" role="alert">
      <strong>Values only</strong> — fix {card.valueErrors.length === 1 ? 'this row' : 'these rows'} before signing:
      <ul>
        {#each card.valueErrors as message (message)}
          <li>{message}</li>
        {/each}
      </ul>
    </div>
  {/if}

  {#if card.state === 'stale' && card.mandate}
    <div class="in-force">
      <div class="subhead">In force — signed Decision rows (enforced)</div>
      <table>
        <thead><tr><th>Variable</th><th>Value</th></tr></thead>
        <tbody>
          {#each card.mandate.rows as row (row.variable + row.value)}
            <tr>
              <td class="var">{row.variable}</td>
              <td class="val">{row.value}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    <div class="on-board">
      <div class="subhead">On board — unsigned file rows</div>
      <table>
        <thead><tr><th>Variable</th><th>Value</th></tr></thead>
        <tbody>
          {#each card.rows as row (row.variable + row.value)}
            <tr>
              <td class="var">{row.variable}</td>
              <td class="val">{row.value}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    {#if diffNotes.length > 0}
      <ul class="diff-notes">
        {#each diffNotes as note (note)}
          <li>{note}</li>
        {/each}
      </ul>
    {/if}
  {:else if card.state === 'revising' && card.mandate}
    <div class="in-force">
      <div class="subhead">In force — signed Decision rows (enforced)</div>
      <table>
        <thead><tr><th>Variable</th><th>Value</th></tr></thead>
        <tbody>
          {#each card.mandate.rows as row (row.variable + row.value)}
            <tr>
              <td class="var">{row.variable}</td>
              <td class="val">{row.value}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    <div class="proposed">
      <div class="subhead">Proposed — awaiting signature</div>
      <table>
        <thead><tr><th>Variable</th><th>Value</th></tr></thead>
        <tbody>
          {#each card.rows as row (row.variable + row.value)}
            <tr>
              <td class="var">{row.variable}</td>
              <td class="val">{row.value}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {:else}
    <table>
      <thead><tr><th>Variable</th><th>Value</th></tr></thead>
      <tbody>
        {#each card.rows as row (row.variable + row.value)}
          <tr>
            <td class="var">{row.variable}</td>
            <td class="val">{row.value}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}

  {#if card.source}
    <div class="source" title="Display-only source note">Source: {card.source}</div>
  {/if}

  {#if card.state === 'signed' && card.mandate}
    <div class="signature">
      <span>Signed by <strong>{card.mandate.signedBy ?? 'the scientist'}</strong>
        {#if card.mandate.signedAt}· <span class="mono">{card.mandate.signedAt}</span>{/if}
      </span>
      {#if card.mandate.decisionId}
        <button type="button" class="link" onclick={openMandate}>Signing Decision →</button>
      {/if}
    </div>
  {:else if card.proposal && (card.state === 'awaitingSignature' || card.state === 'revising' || card.state === 'retiring')}
    <div class="proposal-line">
      <span>
        {card.proposal.action === 'retire_card' ? 'Retire proposal' : 'Sign proposal'} pending
        {#if card.proposal.matchesCurrent === false} · out of date{/if}
      </span>
      {#if card.proposal.decisionId}
        <button type="button" class="link" onclick={openProposal}>Open proposal →</button>
      {/if}
    </div>
  {:else if card.state === 'stale' && card.proposal && !card.proposal.matchesCurrent && card.proposal.decisionId}
    <div class="proposal-line stale-proposal">
      <span>The pending proposal no longer matches these rows.</span>
      <button type="button" class="link" onclick={openProposal}>Open proposal →</button>
    </div>
  {:else if card.state === 'retiring' && card.proposal && card.proposal.decisionId}
    <div class="proposal-line">
      <span>Retire proposal pending</span>
      <button type="button" class="link" onclick={openProposal}>Open proposal →</button>
    </div>
  {/if}

  <footer class="card-actions">
    {#if active}
      {#if card.state === 'signed' || card.state === 'stale' || card.state === 'revising'}
        <button type="button" class="act" onclick={() => onrevise(card)}>Revise &amp; sign</button>
      {/if}
      {#if card.state === 'stale'}
        <button type="button" class="act primary-ghost" onclick={() => onrestore(card)}>Restore signed values</button>
      {/if}
      {#if card.state === 'revising'}
        <button type="button" class="act" onclick={() => onrestore(card)}>Restore signed values</button>
      {/if}
      {#if card.state !== 'retiring'}
        <button type="button" class="act danger-ghost" onclick={() => onretire(card)}>Retire</button>
      {/if}
    {:else if card.state === 'missing'}
      <button type="button" class="act primary-ghost" onclick={() => onrestore(card)}>Restore card</button>
      <button type="button" class="act" onclick={() => onrevise(card)}>Revise &amp; sign</button>
      <button type="button" class="act danger-ghost" onclick={() => onretire(card)}>Retire</button>
    {:else}
      {#if card.state === 'awaitingSignature'}
        {#if card.proposal?.decisionId}
          <button type="button" class="act primary-ghost" onclick={openProposal}>Open proposal</button>
        {/if}
        <button type="button" class="act" onclick={() => onedit(card)}>Edit</button>
        <button type="button" class="act danger-ghost delete-card" onclick={() => onremove(card)}>
          {confirmRemove ? 'Confirm delete' : 'Delete'}
        </button>
      {:else if card.state === 'retired' || card.state === 'draft'}
        <button type="button" class="act primary-ghost sign-card" disabled={!canSign} onclick={() => onsign(card)}>
          {signing ? 'Scanning conflicts…' : 'Sign card…'}
        </button>
        {#if !malformed}
          <button type="button" class="act" onclick={() => onedit(card)}>Edit</button>
        {/if}
        <button type="button" class="act danger-ghost delete-card" onclick={() => onremove(card)}>
          {confirmRemove ? 'Confirm delete' : 'Delete'}
        </button>
      {:else if card.state === 'malformed'}
        <button type="button" class="act danger-ghost delete-card" onclick={() => onremove(card)}>
          {confirmRemove ? 'Confirm delete' : 'Delete'}
        </button>
      {/if}
    {/if}

    {#if !card.missing && !malformed}
      <span class="spacer"></span>
      <span class="move-group" aria-label="Move card">
        <button
          type="button"
          class="move"
          title="Move earlier in this section"
          aria-label="Move {card.title} earlier"
          disabled={index === 0}
          onclick={() => onmovecard(card, sectionTitle, index - 1)}
        >↑</button>
        <button
          type="button"
          class="move"
          title="Move later in this section"
          aria-label="Move {card.title} later"
          disabled={index >= count - 1}
          onclick={() => onmovecard(card, sectionTitle, index + 1)}
        >↓</button>
        {#if moveTargets.length > 0}
          <select
            class="move-select"
            title="Move card to another section"
            aria-label="Move {card.title} to section"
            value=""
            onchange={(event) => {
              const target = (event.currentTarget as HTMLSelectElement).value
              if (!target) return
              const targetSection = sections.find((section) => section.title === target)
              onmovecard(card, target, targetSection?.cards.length ?? 0)
            }}
          >
            <option value="">Move to…</option>
            {#each moveTargets as target (target.title)}
              <option value={target.title}>{target.title}</option>
            {/each}
          </select>
        {/if}
      </span>
    {/if}
  </footer>
</article>

<style>
  .card {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 0.55rem;
    min-width: 0;
    padding: 0.85rem 0.9rem 0.7rem;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 9px;
    box-shadow: 0 1px 0 color-mix(in srgb, var(--text) 5%, transparent);
  }

  .card.state-draft,
  .card.state-retired,
  .card.state-awaitingSignature {
    border-style: dashed;
  }

  .card.state-signed {
    border-color: color-mix(in srgb, var(--accent) 55%, var(--border));
    box-shadow: inset 3px 0 0 var(--accent), 0 1px 0 color-mix(in srgb, var(--text) 5%, transparent);
  }

  .card.state-revising {
    border-color: color-mix(in srgb, var(--warn) 60%, var(--border));
    box-shadow: inset 3px 0 0 var(--warn), 0 1px 0 color-mix(in srgb, var(--text) 5%, transparent);
  }

  .card.state-stale,
  .card.state-malformed {
    border-color: color-mix(in srgb, var(--danger) 55%, var(--border));
    box-shadow: inset 3px 0 0 var(--danger), 0 1px 0 color-mix(in srgb, var(--text) 5%, transparent);
  }

  .card.state-retiring {
    border-color: color-mix(in srgb, var(--warn) 55%, var(--border));
    box-shadow: inset 3px 0 0 var(--warn), 0 1px 0 color-mix(in srgb, var(--text) 5%, transparent);
  }

  .card.state-missing {
    border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
    border-style: dashed;
    background: color-mix(in srgb, var(--accent) 5%, var(--panel));
  }

  .card-head {
    display: flex;
    align-items: flex-start;
    gap: 0.6rem;
  }

  .title-block {
    min-width: 0;
    flex: 1 1 auto;
  }

  h3 {
    margin: 0;
    font-size: 0.94rem;
    font-weight: 650;
    letter-spacing: -0.01em;
    line-height: 1.25;
    overflow-wrap: anywhere;
  }

  .kind {
    display: block;
    margin-top: 0.15rem;
    font-family: var(--mono);
    font-size: 0.6rem;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .seal {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    padding: 0.16rem 0.42rem;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--accent) 60%, transparent);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    color: var(--accent);
    font-size: 0.62rem;
    font-weight: 750;
    letter-spacing: 0.08em;
  }

  .seal.outline {
    color: var(--warn);
    border-color: color-mix(in srgb, var(--warn) 55%, transparent);
    background: color-mix(in srgb, var(--warn) 10%, transparent);
  }

  .seal-mark {
    font-size: 0.72rem;
  }

  .status-strip {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    font-size: 0.63rem;
    font-weight: 650;
    letter-spacing: 0.06em;
    color: var(--muted);
    padding-bottom: 0.45rem;
    border-bottom: 1px solid var(--border);
  }

  .dot {
    width: 0.4rem;
    height: 0.4rem;
    border-radius: 50%;
    background: currentColor;
    flex: none;
  }

  .state-signed .status-strip {
    color: var(--accent);
  }

  .state-revising .status-strip,
  .state-retiring .status-strip {
    color: var(--warn);
  }

  .state-stale .status-strip,
  .state-malformed .status-strip {
    color: var(--danger);
  }

  .state-missing .status-strip {
    color: var(--accent);
  }

  .dup {
    margin-left: auto;
    padding: 0.05rem 0.35rem;
    border: 1px solid var(--danger);
    border-radius: 999px;
    color: var(--danger);
    font-size: 0.58rem;
    text-transform: none;
    letter-spacing: 0;
  }

  .parse-error {
    margin: 0;
    padding: 0.4rem 0.5rem;
    border-radius: 5px;
    background: color-mix(in srgb, var(--danger) 10%, transparent);
    color: var(--danger);
    font-size: 0.74rem;
  }

  .value-error {
    padding: 0.42rem 0.5rem;
    border-radius: 5px;
    background: color-mix(in srgb, var(--warn) 12%, transparent);
    border: 1px solid color-mix(in srgb, var(--warn) 40%, transparent);
    color: var(--text);
    font-size: 0.72rem;
    line-height: 1.4;
  }

  .value-error strong {
    color: var(--warn);
  }

  .value-error ul {
    margin: 0.2rem 0 0;
    padding-left: 1rem;
    font-family: var(--mono);
    font-size: 0.66rem;
  }

  table {
    width: 100%;
    border-collapse: collapse;
    table-layout: fixed;
    font-size: 0.78rem;
  }

  th {
    text-align: left;
    padding: 0.16rem 0.3rem;
    font-size: 0.6rem;
    font-weight: 650;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
    border-bottom: 1px solid var(--border);
  }

  th:last-child,
  td.val {
    text-align: right;
  }

  td {
    padding: 0.22rem 0.3rem;
    border-bottom: 1px solid color-mix(in srgb, var(--border) 65%, transparent);
    vertical-align: top;
  }

  tr:last-child td {
    border-bottom: none;
  }

  td.var {
    font-family: var(--mono);
    font-size: 0.72rem;
    color: color-mix(in srgb, var(--text) 88%, var(--muted));
    overflow-wrap: anywhere;
  }

  td.val {
    font-variant-numeric: tabular-nums;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .subhead {
    margin-bottom: 0.2rem;
    font-size: 0.6rem;
    font-weight: 700;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .in-force {
    padding: 0.4rem 0.45rem 0.25rem;
    border-radius: 6px;
    background: color-mix(in srgb, var(--accent) 7%, transparent);
    border: 1px solid color-mix(in srgb, var(--accent) 25%, transparent);
  }

  .in-force .subhead {
    color: var(--accent);
  }

  .proposed,
  .on-board {
    padding: 0.4rem 0.45rem 0.25rem;
    border-radius: 6px;
    border: 1px dashed var(--border-strong);
  }

  .proposed .subhead {
    color: var(--warn);
  }

  .diff-notes {
    margin: 0;
    padding-left: 1.05rem;
    font-family: var(--mono);
    font-size: 0.68rem;
    line-height: 1.45;
    color: var(--danger);
  }

  .source {
    font-family: var(--mono);
    font-size: 0.66rem;
    color: var(--muted);
    overflow-wrap: anywhere;
  }

  .signature,
  .proposal-line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    flex-wrap: wrap;
    padding-top: 0.35rem;
    border-top: 1px solid var(--border);
    font-size: 0.69rem;
    color: var(--muted);
  }

  .signature strong {
    color: var(--text);
    font-weight: 600;
  }

  .mono {
    font-family: var(--mono);
    font-size: 0.65rem;
  }

  .link {
    appearance: none;
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
    font: inherit;
    font-size: 0.69rem;
    font-weight: 600;
    cursor: pointer;
  }

  .link:hover {
    text-decoration: underline;
  }

  .stale-proposal {
    color: var(--danger);
  }

  .card-actions {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    flex-wrap: wrap;
    padding-top: 0.5rem;
    border-top: 1px solid var(--border);
  }

  .spacer {
    flex: 1 1 auto;
  }

  .act {
    appearance: none;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 0.7rem;
    padding: 0.22rem 0.48rem;
    cursor: pointer;
  }

  .act:hover:not(:disabled) {
    background: var(--hover);
  }

  .act:disabled {
    opacity: 0.42;
    cursor: default;
  }

  .act.primary-ghost {
    border-color: color-mix(in srgb, var(--accent) 55%, var(--border));
    color: var(--accent);
    font-weight: 600;
  }

  .act.primary-ghost:hover:not(:disabled) {
    background: color-mix(in srgb, var(--accent) 10%, transparent);
  }

  .act.danger-ghost:hover:not(:disabled) {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 55%, var(--border));
  }

  .move-group {
    display: inline-flex;
    align-items: center;
    gap: 0.2rem;
  }

  .move {
    appearance: none;
    width: 1.35rem;
    height: 1.35rem;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: transparent;
    color: var(--muted);
    font: inherit;
    font-size: 0.68rem;
    line-height: 1;
    cursor: pointer;
  }

  .move:hover:not(:disabled) {
    color: var(--text);
    background: var(--hover);
  }

  .move:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .move-select {
    font: inherit;
    font-size: 0.66rem;
    color: var(--muted);
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 0.12rem 0.2rem;
    max-width: 7.2rem;
  }
</style>
