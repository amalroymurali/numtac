<script lang="ts">
  import { untrack } from 'svelte'
  import type { CardRow } from '../api'
  import { valueFormulaError } from '../cardValues'

  let {
    open = false,
    heading = 'New BillBoard card',
    initialTitle = '',
    initialRows = [],
    initialSource = null,
    initialSection = 'General',
    sections = [],
    showSection = true,
    titleEditable = true,
    busy = false,
    error = null,
    submitLabel = 'Add to BillBoard',
    onclose,
    onconfirm,
  }: {
    open: boolean
    heading?: string
    initialTitle?: string
    initialRows?: CardRow[]
    initialSource?: string | null
    initialSection?: string
    sections?: string[]
    showSection?: boolean
    titleEditable?: boolean
    busy?: boolean
    error?: string | null
    submitLabel?: string
    onclose?: () => void
    onconfirm: (payload: {
      section: string
      title: string
      rows: CardRow[]
      source: string | null
    }) => void
  } = $props()

  let title = $state('')
  let section = $state('General')
  let source = $state('')
  let rows = $state<CardRow[]>([])
  let seeded = $state(false)

  $effect(() => {
    if (!open) {
      seeded = false
      return
    }
    if (seeded) return
    untrack(() => {
      title = initialTitle
      section = initialSection || 'General'
      source = initialSource ?? ''
      rows =
        initialRows.length > 0
          ? initialRows.map((row) => ({ variable: row.variable, value: row.value }))
          : [{ variable: '', value: '' }]
      seeded = true
    })
  })

  let sectionChoices = $derived(
    [...new Set(sections.filter((item) => item.trim().length > 0))],
  )
  let rowErrors = $derived(rows.map((row) => valueFormulaError(row.value)))
  let canConfirm = $derived(
    !busy &&
      title.trim().length > 0 &&
      rows.length > 0 &&
      rows.every(
        (row, index) =>
          row.variable.trim().length > 0 &&
          row.value.trim().length > 0 &&
          rowErrors[index] === null,
      ),
  )

  function addRow(): void {
    if (busy) return
    rows = [...rows, { variable: '', value: '' }]
  }

  function removeRow(index: number): void {
    if (busy || rows.length <= 1) return
    rows = rows.filter((_, position) => position !== index)
  }

  function close(): void {
    if (busy) return
    onclose?.()
  }

  function confirm(): void {
    if (!canConfirm) return
    onconfirm({
      section: (section.trim() || 'General').trim(),
      title: title.trim(),
      rows: rows
        .map((row) => ({ variable: row.variable.trim(), value: row.value.trim() }))
        .filter((row) => row.variable && row.value),
      source: source.trim() ? source.trim() : null,
    })
  }
</script>

<svelte:window
  onkeydown={(event) => {
    if (open && event.key === 'Escape') close()
  }}
/>

{#if open}
  <div
    class="backdrop"
    role="presentation"
    onclick={(event) => {
      if (event.target === event.currentTarget) close()
    }}
  >
    <div class="dialog card-composer" role="dialog" aria-modal="true" aria-label={heading}>
      <header>
        <h2>{heading}</h2>
        <span class="badge">unsigned draft</span>
        <span class="spacer"></span>
        <button type="button" class="ghost" title="Close without saving" onclick={close}>✕</button>
      </header>

      <p class="hint">
        A card is a named group of variable/value rows. Values only: concrete
        numbers, units, names or ranges — no formulas or equations (a short
        parenthetical note is allowed). Only its title and rows are locked when
        signed; signing happens later through a Decision.
      </p>

      <div class="fields">
        {#if showSection}
          <label class="section-field">
            <span>Section <em>display only</em></span>
            <input
              type="text"
              bind:value={section}
              list="billboard-section-choices"
              placeholder="General"
              spellcheck="false"
              data-field="section"
              disabled={busy}
            />
            <datalist id="billboard-section-choices">
              {#each sectionChoices as choice (choice)}
                <option value={choice}></option>
              {/each}
            </datalist>
          </label>
        {/if}

        <label>
          <span>Title <em>the card's identity</em></span>
          <input
            type="text"
            bind:value={title}
            placeholder="e.g. Domain baseline"
            spellcheck="false"
            data-field="title"
            disabled={busy || !titleEditable}
          />
          {#if !titleEditable}
            <small class="locked">The title is locked while the card has a signed mandate.</small>
          {/if}
        </label>

        <div class="rows-block">
          <div class="rows-head">
            <span>Variable</span>
            <span>Value</span>
            <span></span>
          </div>
          {#each rows as row, index (index)}
            <div class="row-pair">
              <div class="card-row">
                <input
                  type="text"
                  bind:value={row.variable}
                  placeholder="e.g. Re_tau"
                  spellcheck="false"
                  data-field="variable"
                  data-row={index}
                  disabled={busy}
                />
                <input
                  type="text"
                  bind:value={row.value}
                  placeholder="e.g. 180"
                  spellcheck="false"
                  data-field="value"
                  data-row={index}
                  disabled={busy}
                />
                <button
                  type="button"
                  class="remove-row"
                  title="Remove this row"
                  aria-label="Remove row {index + 1}"
                  disabled={busy || rows.length <= 1}
                  onclick={() => removeRow(index)}
                >×</button>
              </div>
              {#if rowErrors[index]}
                <p class="row-error" role="alert">Values only: {rowErrors[index]}.</p>
              {/if}
            </div>
          {/each}
          <button type="button" class="ghost add-row" disabled={busy} onclick={addRow}>
            + Add row
          </button>
        </div>

        <label>
          <span>Source note <em>optional, display only</em></span>
          <input
            type="text"
            bind:value={source}
            placeholder="e.g. instruct.qmd:14"
            spellcheck="false"
            data-field="source"
            disabled={busy}
          />
        </label>
      </div>

      <footer>
        {#if error}
          <span class="error-text" role="alert">{error}</span>
        {:else}
          <span class="count">{rows.length} row{rows.length === 1 ? '' : 's'} · not in force</span>
        {/if}
        <span class="spacer"></span>
        <button type="button" class="ghost cancel-card" disabled={busy} onclick={close}>Cancel</button>
        <button type="button" class="primary submit-card" disabled={!canConfirm} onclick={confirm}>
          {busy ? 'Saving…' : submitLabel}
        </button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 3vh 4vw;
    background: color-mix(in srgb, var(--bg, #000) 55%, transparent);
  }

  .dialog {
    display: flex;
    flex-direction: column;
    width: min(640px, 100%);
    max-height: 86vh;
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 10px;
    box-shadow: 0 18px 48px color-mix(in srgb, #000 45%, transparent);
    overflow: hidden;
  }

  header {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    padding: 0.6rem 0.75rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel-alt);
  }

  header h2 {
    margin: 0;
    font-size: 0.9rem;
    font-weight: 600;
  }

  .badge {
    font-size: 0.64rem;
    font-weight: 700;
    letter-spacing: 0.07em;
    text-transform: uppercase;
    color: var(--muted);
    border: 1px dashed var(--border-strong);
    border-radius: 999px;
    padding: 0.12rem 0.45rem;
  }

  .spacer {
    flex: 1 1 auto;
  }

  button.ghost {
    appearance: none;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 0.78rem;
    padding: 0.28rem 0.6rem;
    cursor: pointer;
  }

  button.ghost:hover:not(:disabled) {
    background: var(--hover);
  }

  button.primary {
    appearance: none;
    border: 1px solid var(--accent);
    border-radius: 6px;
    background: var(--accent);
    color: #fff;
    font: inherit;
    font-size: 0.78rem;
    font-weight: 600;
    padding: 0.32rem 0.75rem;
    cursor: pointer;
  }

  button.primary:hover:not(:disabled) {
    filter: brightness(1.06);
  }

  button:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .hint {
    margin: 0;
    padding: 0.55rem 0.85rem;
    font-size: 0.76rem;
    line-height: 1.5;
    color: var(--muted);
    border-bottom: 1px solid var(--border);
  }

  .fields {
    display: flex;
    flex-direction: column;
    gap: 0.65rem;
    padding: 0.75rem 0.85rem;
    overflow-y: auto;
  }

  label {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    font-size: 0.72rem;
    color: var(--muted);
  }

  label > span {
    display: flex;
    align-items: baseline;
    gap: 0.4rem;
  }

  label em {
    font-style: normal;
    font-size: 0.66rem;
    opacity: 0.8;
  }

  input[type='text'] {
    width: 100%;
    font: inherit;
    font-size: 0.82rem;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    padding: 0.38rem 0.5rem;
  }

  input[type='text']:focus {
    outline: 2px solid color-mix(in srgb, var(--accent) 50%, transparent);
    outline-offset: 1px;
  }

  input[data-field='variable'],
  input[data-field='value'] {
    font-family: var(--mono);
    font-size: 0.78rem;
  }

  .locked {
    font-size: 0.68rem;
    color: var(--muted);
  }

  .rows-block {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
  }

  .rows-head {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) 1.8rem;
    gap: 0.4rem;
    font-size: 0.68rem;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .card-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) 1.8rem;
    gap: 0.4rem;
    align-items: center;
  }

  .row-pair {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
  }

  .row-error {
    margin: 0 0 0 0.1rem;
    color: var(--warn);
    font-size: 0.68rem;
    line-height: 1.35;
  }

  .remove-row {
    appearance: none;
    width: 1.8rem;
    height: 1.8rem;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: transparent;
    color: var(--muted);
    font: inherit;
    font-size: 0.9rem;
    line-height: 1;
    cursor: pointer;
  }

  .remove-row:hover:not(:disabled) {
    color: var(--danger);
    border-color: var(--danger);
  }

  .add-row {
    align-self: flex-start;
    margin-top: 0.15rem;
  }

  footer {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    padding: 0.6rem 0.85rem;
    border-top: 1px solid var(--border);
    background: var(--panel-alt);
  }

  .count {
    font-size: 0.72rem;
    color: var(--muted);
  }

  .error-text {
    font-size: 0.75rem;
    color: var(--danger);
  }
</style>
