<script lang="ts">
  import { untrack } from 'svelte'
  import type { ValuePair } from '../api'
  import QmdEditor from './QmdEditor.svelte'

  type Kind = 'decision' | 'surprise'

  let {
    open = $bindable(false),
    initialKind = 'decision',
    initialWhat = '',
    initialWhy = '',
    initialDetails = '',
    initialValues = [],
    initialAction = '',
    initialParameters = '{}',
    busy = false,
    error = null,
    heading = 'Propose an entry',
    submitLabel = 'Add proposal',
    onadd,
  }: {
    open: boolean
    initialKind: Kind
    initialWhat: string
    initialWhy: string
    initialDetails: string
    initialValues: ValuePair[]
    initialAction: string
    initialParameters: string
    busy: boolean
    error: string | null
    heading?: string
    submitLabel?: string
    onadd: (
      kind: Kind,
      what: string,
      why: string,
      details: string,
      values: ValuePair[],
      action: string,
      parameters: string,
    ) => void
  } = $props()

  let kind = $state<Kind>('decision')
  let what = $state('')
  let why = $state('')
  let details = $state('')
  let values = $state<ValuePair[]>([])
  let action = $state('')
  let parameters = $state('{}')
  let showAdvanced = $state(false)
  let revision = $state(0)

  // A fresh draft each time the dialog opens, whether from the button or from
  // a reply promoted out of the ScratchPad chat.
  let seeded = $state(false)
  $effect(() => {
    if (!open) {
      seeded = false
      return
    }
    if (seeded) return
    // Seed once per opening. Reading the props here would make this effect
    // re-run on every keystroke and reset what the scientist typed.
    untrack(() => {
      kind = initialKind
      what = initialWhat
      why = initialWhy
      details = initialDetails
      values = initialValues.length > 0 ? initialValues.map((pair) => ({ ...pair })) : []
      action = initialAction || initialWhat
      parameters = initialParameters || '{}'
      showAdvanced = initialAction.trim().length > 0
      revision += 1
      seeded = true
    })
  })

  let canAdd = $derived(what.trim().length > 0 && !busy)

  function addValue(): void {
    values = [...values, { name: '', value: '' }]
  }

  function removeValue(index: number): void {
    values = values.filter((_, at) => at !== index)
  }

  function setValue(index: number, key: 'name' | 'value', text: string): void {
    values = values.map((row, at) => (at === index ? { ...row, [key]: text } : row))
  }

  function close(): void {
    if (busy) return
    open = false
  }

  function submit(): void {
    if (!canAdd) return
    const trimmed = what.trim()
    onadd(
      kind,
      trimmed,
      why.trim(),
      details.trim(),
      values
        .map((pair) => ({ name: pair.name.trim(), value: pair.value.trim() }))
        .filter((pair) => pair.name && pair.value),
      (action.trim() || trimmed).trim(),
      (parameters.trim() || '{}').trim(),
    )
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
    <div class="dialog" role="dialog" aria-modal="true" aria-label="New decision">
      <header>
        <h2>{heading}</h2>
        <div class="kind" role="group" aria-label="Entry kind">
          <button
            type="button"
            class:active={kind === 'surprise'}
            onclick={() => (kind = 'surprise')}
          >Surprise</button>
          <button
            type="button"
            class:active={kind === 'decision'}
            onclick={() => (kind = 'decision')}
          >Decision</button>
        </div>
        <span class="spacer"></span>
        <button type="button" class="ghost" title="Close without adding" onclick={close}>✕</button>
      </header>

      <p class="hint">
        Your words, not the model's. <strong>What</strong> is the one line the
        panel lists; <strong>Why</strong> is the reasoning, shown when the row is
        opened. Nothing is signed until you add it and press Sign.
      </p>

      <div class="fields">
        <label>
          <span>What</span>
          <input
            type="text"
            bind:value={what}
            placeholder="One line: the choice, e.g. Rerun Re_tau = 395 on M2"
            spellcheck="false"
          />
        </label>

        <label class="why">
          <span>Why</span>
          <div class="editor">
            <QmdEditor
              text={why}
              docKey={`decision-composer-${revision}`}
              {revision}
              onChange={(next) => (why = next)}
            />
          </div>
        </label>

        <label class="why details">
          <span>Details <em>optional — numbers, paths, exact settings</em></span>
          <div class="editor">
            <QmdEditor
              text={details}
              docKey={`decision-composer-details-${revision}`}
              {revision}
              onChange={(next) => (details = next)}
            />
          </div>
        </label>

        <div class="values">
          <div class="values-head">
            <span>Values <em>optional — the parameters this decision sets</em></span>
            <button type="button" class="ghost small" onclick={addValue}>+ Add parameter</button>
          </div>
          {#each values as row, index (index)}
            <div class="value-row">
              <input
                type="text"
                placeholder="mesh.dx"
                spellcheck="false"
                value={row.name}
                oninput={(event) => setValue(index, 'name', event.currentTarget.value)}
              />
              <span class="eq">=</span>
              <input
                type="text"
                placeholder="1.6 mm"
                spellcheck="false"
                value={row.value}
                oninput={(event) => setValue(index, 'value', event.currentTarget.value)}
              />
              <button
                type="button"
                class="ghost small"
                title="Remove this parameter"
                onclick={() => removeValue(index)}
              >×</button>
            </div>
          {/each}
          {#if values.length === 0}
            <p class="hint">
              One row per quantity: the name is dotted (<code>mesh.dx</code>) and the
              part before the dot is its category.
            </p>
          {/if}
        </div>

        <button
          type="button"
          class="ghost advanced"
          onclick={() => (showAdvanced = !showAdvanced)}
        >{showAdvanced ? 'Hide' : 'Show'} action and parameters</button>

        {#if showAdvanced}
          <label>
            <span>Action (what the agent runs)</span>
            <input type="text" bind:value={action} placeholder="Defaults to What" spellcheck="false" />
          </label>
          <label>
            <span>Parameters</span>
            <input type="text" bind:value={parameters} placeholder={'{}'} spellcheck="false" />
          </label>
        {/if}
      </div>

      <footer>
        {#if error}
          <span class="error-text">{error}</span>
        {:else}
          <span class="count">{what.trim().length} characters in What</span>
        {/if}
        <span class="spacer"></span>
        <button type="button" class="ghost" disabled={busy} onclick={close}>Cancel</button>
        <button type="button" class="primary" disabled={!canAdd} onclick={submit}>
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
    z-index: 40;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 3vh 4vw;
    background: color-mix(in srgb, var(--bg, #000) 55%, transparent);
  }

  .dialog {
    display: flex;
    flex-direction: column;
    width: min(760px, 100%);
    max-height: 82vh;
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

  .kind {
    display: inline-flex;
    border: 1px solid var(--border);
    border-radius: 6px;
    overflow: hidden;
  }

  .kind button {
    font: inherit;
    font-size: 0.76rem;
    padding: 0.15rem 0.55rem;
    background: none;
    border: none;
    color: var(--muted);
    cursor: pointer;
  }

  .kind button.active {
    background: var(--selected);
    color: var(--text);
  }

  .hint {
    margin: 0;
    padding: 0.5rem 0.75rem 0;
    font-size: 0.76rem;
    line-height: 1.5;
    color: var(--muted);
  }

  .fields {
    display: grid;
    gap: 0.55rem;
    padding: 0.5rem 0.75rem;
    overflow: auto;
  }

  .fields label {
    display: grid;
    gap: 0.25rem;
    font-size: 0.76rem;
    color: var(--muted);
  }

  .fields input {
    font: inherit;
    font-size: 0.82rem;
    color: var(--text);
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.35rem 0.5rem;
  }

  .fields .why .editor {
    margin: 0;
    min-height: 160px;
  }

  .advanced {
    justify-self: start;
  }

  .editor {
    flex: 1;
    min-height: 220px;
    margin: 0.5rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: 6px;
    overflow: auto;
  }

  footer {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.55rem 0.75rem;
    border-top: 1px solid var(--border);
    background: var(--panel-alt);
  }

  .spacer {
    flex: 1 1 auto;
  }

  .count,
  .error-text {
    font-size: 0.74rem;
    color: var(--muted);
  }

  .error-text {
    color: var(--danger);
  }

  .primary {
    background: var(--selected);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    color: var(--text);
    font: inherit;
    font-size: 0.78rem;
    padding: 0.28rem 0.7rem;
    cursor: pointer;
  }

  .primary:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .ghost {
    font: inherit;
    font-size: 0.78rem;
    padding: 0.28rem 0.6rem;
    background: none;
    border: 1px solid var(--border);
    border-radius: 5px;
    color: var(--muted);
    cursor: pointer;
  }
</style>
