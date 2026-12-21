<script lang="ts">
  let { open = $bindable(false) }: { open: boolean } = $props()

  const groups: { title: string; rows: { keys: string[]; what: string }[] }[] = [
    {
      title: 'File',
      rows: [
        { keys: ['⌘', 'N'], what: 'New chapter in the open study' },
        { keys: ['⌘', 'O'], what: 'Open a study folder' },
        { keys: ['⌘', 'S'], what: 'Save the current document' },
        { keys: ['⌘', 'R'], what: 'Rescan the study' },
      ],
    },
    {
      title: 'View',
      rows: [
        { keys: ['⌘', '\\'], what: 'Show or hide the chapter list' },
        { keys: ['⌘', '='], what: 'Larger document text' },
        { keys: ['⌘', '−'], what: 'Smaller document text' },
        { keys: ['⌘', '0'], what: 'Reset the document text size' },
        { keys: ['⌘', '/'], what: 'This list' },
        { keys: ['⌘', ','], what: 'Preferences' },
      ],
    },
    {
      title: 'Panels',
      rows: [
        { keys: ['⌘', '1–8'], what: 'Jump to a panel, in tab-strip order' },
        { keys: ['Alt', '←'], what: 'Move the current tab left' },
        { keys: ['Alt', '→'], what: 'Move the current tab right' },
      ],
    },
    {
      title: 'Editor',
      rows: [
        { keys: ['⌘', '⏎'], what: 'Agent at cursor (draft into the buffer)' },
        { keys: ['⌥', '⇧', 'F'], what: 'Align Markdown tables' },
        { keys: ['Esc'], what: 'Close a dialog or popover' },
      ],
    },
  ]

  function close(): void {
    open = false
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape' && open) {
      event.preventDefault()
      close()
    }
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
        {#each groups as group (group.title)}
          <section>
            <h3>{group.title}</h3>
            {#each group.rows as row (row.what)}
              <div class="row">
                <span class="keys">
                  {#each row.keys as key (key)}<kbd>{key}</kbd>{/each}
                </span>
                <span class="what">{row.what}</span>
              </div>
            {/each}
          </section>
        {/each}
      </div>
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
    width: min(34rem, 100%);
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
    padding: 0.4rem 0.9rem 0.8rem;
    overflow: auto;
  }

  section {
    padding: 0.5rem 0 0.6rem;
    border-bottom: 1px solid var(--border);
  }

  section:last-child {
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
    align-items: baseline;
    gap: 0.8rem;
    padding: 0.14rem 0;
  }

  .keys {
    flex: none;
    width: 6rem;
    display: flex;
    gap: 0.2rem;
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
    font-size: 0.82rem;
    color: var(--text);
  }
</style>
