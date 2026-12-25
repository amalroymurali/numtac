<script lang="ts">
  import {
    IS_MAC,
    KEYBINDING_ACTIONS,
    KEYBINDING_GROUPS,
    bindingFromEvent,
    formatKeybinding,
    formatKeybindingText,
    keybindings,
  } from '../keybindings.svelte'

  let { open = $bindable(false) }: { open: boolean } = $props()

  const groups = KEYBINDING_GROUPS.map((group) => ({
    title: group,
    actions: KEYBINDING_ACTIONS.filter((action) => action.group === group),
  }))

  let capturing = $state<string | null>(null)
  let conflict = $state<{ actionId: string; otherId: string; binding: string } | null>(null)
  let feedback = $state<{ tone: 'error' | 'info'; text: string } | null>(null)

  let hasOverrides = $derived(Object.keys(keybindings.overrides).length > 0)

  function beginCapture(id: string): void {
    if (capturing === id) {
      stopCapture()
      return
    }
    if (!capturing) keybindings.setCaptureMode(true)
    capturing = id
    conflict = null
    feedback = null
  }

  function stopCapture(): void {
    const was = capturing !== null
    capturing = null
    conflict = null
    if (was) keybindings.setCaptureMode(false)
  }

  function raiseConflict(actionId: string, otherId: string, binding: string): void {
    if (!capturing) keybindings.setCaptureMode(true)
    capturing = actionId
    conflict = { actionId, otherId, binding }
    feedback = null
  }

  function apply(id: string, binding: string): void {
    const other = keybindings.conflictFor(id, binding)
    if (other) {
      raiseConflict(id, other, binding)
      return
    }
    capturing = null
    keybindings.assign(id, binding)
    feedback = {
      tone: 'info',
      text: `${keybindings.label(id)} set to ${formatKeybindingText(binding)}.`,
    }
  }

  function replaceConflict(): void {
    if (!conflict) return
    const { actionId, otherId, binding } = conflict
    capturing = null
    conflict = null
    keybindings.replace(actionId, otherId, binding)
    feedback = {
      tone: 'info',
      text: `${keybindings.label(actionId)} set to ${formatKeybindingText(binding)}; ${keybindings.label(otherId)} cleared.`,
    }
  }

  function cancelConflict(): void {
    conflict = null
    feedback = { tone: 'info', text: 'Press another shortcut, or Esc to cancel.' }
  }

  function resetRow(id: string): void {
    if (capturing === id) stopCapture()
    const wanted = keybindings.defaultBinding(id)
    const other = wanted ? keybindings.conflictFor(id, wanted) : null
    if (other && wanted) {
      raiseConflict(id, other, wanted)
      return
    }
    conflict = null
    keybindings.reset(id)
    const binding = keybindings.binding(id)
    feedback = {
      tone: 'info',
      text: `${keybindings.label(id)} reset to ${formatKeybindingText(binding) || 'unassigned'}.`,
    }
  }

  function resetAll(): void {
    stopCapture()
    keybindings.resetAll()
    feedback = { tone: 'info', text: 'All shortcuts restored to defaults.' }
  }

  function close(): void {
    stopCapture()
    feedback = null
    open = false
  }

  function onKeydown(event: KeyboardEvent): void {
    if (!open) return
    if (!capturing) {
      if (event.key === 'Escape') {
        event.preventDefault()
        close()
      }
      return
    }
    event.preventDefault()
    event.stopPropagation()
    const id = capturing
    if (event.key === 'Escape') {
      stopCapture()
      feedback = { tone: 'info', text: 'Shortcut capture cancelled.' }
      return
    }
    if (conflict) conflict = null
    if (
      (event.key === 'Backspace' || event.key === 'Delete') &&
      !event.metaKey &&
      !event.ctrlKey &&
      !event.altKey
    ) {
      capturing = null
      keybindings.unbind(id)
      feedback = { tone: 'info', text: `${keybindings.label(id)} cleared.` }
      return
    }
    const result = bindingFromEvent(event)
    if (!result.ok) {
      if (result.pending) return
      feedback = { tone: 'error', text: result.reason }
      return
    }
    apply(id, result.binding)
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#if open}
  <div
    class="backdrop"
    role="presentation"
    onclick={(event) => {
      if (event.target === event.currentTarget) close()
    }}
  >
    <div class="panel" role="dialog" aria-modal="true" aria-label="Keyboard shortcuts">
      <header class="head">
        <h2>Keyboard shortcuts</h2>
        <button type="button" class="icon" title="Close (Esc)" onclick={close}>✕</button>
      </header>

      <div class="body">
        {#if conflict}
          <div class="conflict" role="alert">
            <span>
              <kbd>{formatKeybindingText(conflict.binding)}</kbd> is already used by
              <strong>{keybindings.label(conflict.otherId)}</strong>.
            </span>
            <span class="conflict-actions">
              <button type="button" class="replace" onclick={replaceConflict}>Replace</button>
              <button type="button" class="ghost" onclick={cancelConflict}>Choose another</button>
            </span>
          </div>
        {/if}
        {#if feedback}
          <div class="feedback {feedback.tone}" role="status">{feedback.text}</div>
        {/if}

        {#each groups as group (group.title)}
          <section>
            <h3>{group.title}</h3>
            {#each group.actions as action (action.id)}
              <div class="row" data-action={action.id}>
                <button
                  type="button"
                  class="binding"
                  class:capturing={capturing === action.id}
                  aria-label={`Change ${action.label}`}
                  title="Click, then press a shortcut (Esc cancels, Backspace clears)"
                  onclick={() => beginCapture(action.id)}
                >
                  {#if capturing === action.id}
                    <span class="prompt">Press a shortcut…</span>
                  {:else if keybindings.binding(action.id)}
                    {#each formatKeybinding(keybindings.binding(action.id) ?? '') as key (key)}
                      <kbd>{key}</kbd>
                    {/each}
                  {:else}
                    <span class="unassigned">Unassigned</span>
                  {/if}
                </button>
                <span class="what">{action.label}</span>
                <button
                  type="button"
                  class="reset"
                  title="Reset {action.label} to its default"
                  aria-label={`Reset ${action.label}`}
                  disabled={keybindings.isDefault(action.id)}
                  onclick={() => resetRow(action.id)}
                >↺</button>
              </div>
            {/each}
          </section>
        {/each}

        <p class="hint">
          {IS_MAC
            ? 'Shortcuts need ⌘, ⌃, ⌥ or a function key.'
            : 'Shortcuts need Ctrl, Alt or a function key.'}
          Esc cancels capture, Backspace clears.
          Esc closes a dialog; Alt+←/→ moves the focused tab in the strip.
        </p>
      </div>

      <footer class="foot">
        <span class="status">{capturing ? 'Capturing a shortcut…' : 'Click any shortcut to edit it.'}</span>
        <span class="foot-actions">
          <button type="button" class="ghost" disabled={!hasOverrides} onclick={resetAll}>
            Reset all
          </button>
          <button type="button" class="primary" onclick={close}>Done</button>
        </span>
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
    padding: 2rem;
    background: rgb(8 10 12 / 45%);
    backdrop-filter: blur(3px);
  }

  .panel {
    width: min(40rem, 100%);
    max-height: 90vh;
    display: flex;
    flex-direction: column;
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    box-shadow: 0 24px 80px rgb(0 0 0 / 40%);
    overflow: hidden;
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0.6rem 0.9rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel-alt);
    flex: none;
  }

  h2 {
    margin: 0;
    font-size: 0.95rem;
    font-weight: 600;
  }

  .icon {
    font: inherit;
    font-size: 0.8rem;
    color: var(--muted);
    background: none;
    border: 1px solid transparent;
    border-radius: 5px;
    padding: 0.1rem 0.4rem;
    cursor: pointer;
  }

  .icon:hover {
    background: var(--hover);
    color: var(--text);
  }

  .body {
    padding: 0.4rem 0.9rem 0.6rem;
    overflow: auto;
  }

  .conflict,
  .feedback {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    margin: 0.3rem 0;
    padding: 0.4rem 0.55rem;
    border-radius: 6px;
    font-size: 0.78rem;
    line-height: 1.35;
  }

  .conflict {
    flex-wrap: wrap;
    justify-content: space-between;
    background: color-mix(in srgb, var(--warn, #d99a00) 16%, var(--panel));
    border: 1px solid color-mix(in srgb, var(--warn, #d99a00) 55%, transparent);
    color: var(--text);
  }

  .conflict-actions {
    display: inline-flex;
    gap: 0.35rem;
  }

  .feedback.info {
    background: color-mix(in srgb, var(--accent) 12%, var(--panel));
    border: 1px solid color-mix(in srgb, var(--accent) 35%, transparent);
    color: var(--text);
  }

  .feedback.error {
    background: color-mix(in srgb, var(--bad, #c0392b) 12%, var(--panel));
    border: 1px solid color-mix(in srgb, var(--bad, #c0392b) 45%, transparent);
    color: var(--text);
  }

  section {
    padding: 0.5rem 0 0.5rem;
    border-bottom: 1px solid var(--border);
  }

  section:last-of-type {
    border-bottom: none;
  }

  h3 {
    margin: 0 0 0.4rem;
    font-size: 0.7rem;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .row {
    display: flex;
    align-items: center;
    gap: 0.7rem;
    padding: 0.14rem 0;
  }

  .binding {
    flex: none;
    width: 9.5rem;
    min-height: 1.5rem;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.2rem;
    padding: 0.12rem 0.25rem;
    font: inherit;
    color: var(--text);
    background: none;
    border: 1px solid transparent;
    border-radius: 5px;
    cursor: pointer;
    text-align: left;
  }

  .binding:hover {
    background: var(--hover);
    border-color: var(--border);
  }

  .binding.capturing {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 10%, transparent);
  }

  .prompt {
    font-size: 0.72rem;
    color: var(--accent);
  }

  .unassigned {
    font-size: 0.72rem;
    color: var(--muted);
    font-style: italic;
  }

  kbd {
    font-family: inherit;
    font-size: 0.72rem;
    line-height: 1;
    padding: 0.2rem 0.35rem;
    border: 1px solid var(--border-strong);
    border-bottom-width: 2px;
    border-radius: 4px;
    background: var(--panel-alt);
    color: var(--text);
  }

  .what {
    flex: 1 1 auto;
    font-size: 0.82rem;
    color: var(--text);
  }

  .reset {
    flex: none;
    width: 1.5rem;
    height: 1.5rem;
    font: inherit;
    font-size: 0.8rem;
    color: var(--muted);
    background: none;
    border: 1px solid transparent;
    border-radius: 5px;
    cursor: pointer;
  }

  .reset:hover:not(:disabled) {
    background: var(--hover);
    color: var(--text);
  }

  .reset:disabled {
    opacity: 0.24;
    cursor: default;
  }

  .hint {
    margin: 0.55rem 0 0;
    font-size: 0.7rem;
    line-height: 1.4;
    color: var(--muted);
  }

  .foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.8rem;
    padding: 0.55rem 0.9rem;
    border-top: 1px solid var(--border);
    background: var(--panel-alt);
    font-size: 0.7rem;
    color: var(--muted);
    flex: none;
  }

  .status {
    min-width: 0;
  }

  .foot-actions {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    flex: none;
  }

  .ghost {
    font: inherit;
    font-size: 0.74rem;
    color: var(--text);
    background: none;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.2rem 0.6rem;
    cursor: pointer;
  }

  .ghost:hover:not(:disabled) {
    background: var(--hover);
  }

  .ghost:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .replace {
    font: inherit;
    font-size: 0.74rem;
    font-weight: 500;
    color: #fff;
    background: var(--accent);
    border: 1px solid var(--accent);
    border-radius: 5px;
    padding: 0.2rem 0.6rem;
    cursor: pointer;
  }

  .primary {
    font: inherit;
    font-size: 0.76rem;
    font-weight: 500;
    color: #fff;
    background: var(--accent);
    border: 1px solid var(--accent);
    border-radius: 5px;
    padding: 0.22rem 0.75rem;
    cursor: pointer;
  }
</style>
