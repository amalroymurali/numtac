<script lang="ts">
  import { tick } from 'svelte'
  import { createChapter } from '../api'
  import { describeError } from '../errors'
  import { study } from '../study.svelte'

  let { open = $bindable(false) }: { open: boolean } = $props()

  let title = $state('')
  let folder = $state('')
  let folderTouched = $state(false)
  let busy = $state(false)
  let error = $state<string | null>(null)
  let titleInput = $state<HTMLInputElement>()

  function nextFolder(): string {
    let max = 0
    for (const chapter of study.index?.chapters ?? []) {
      const match = /(\d+)$/.exec(chapter.id)
      if (match) max = Math.max(max, Number(match[1]))
    }
    return `chapter-${String(max + 1).padStart(2, '0')}`
  }

  $effect(() => {
    if (!open) return
    title = ''
    folder = nextFolder()
    folderTouched = false
    busy = false
    error = null
    void tick().then(() => titleInput?.focus())
  })

  function close(): void {
    if (busy) return
    open = false
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape' && open) {
      event.preventDefault()
      close()
    }
  }

  async function submit(): Promise<void> {
    if (busy) return
    const root = study.index?.root
    if (!root) {
      error = 'Open a study folder first.'
      return
    }
    const wantedFolder = folder.trim()
    if (!wantedFolder) {
      error = 'Enter a folder name for the new chapter.'
      return
    }
    busy = true
    error = null
    try {
      const entry = await createChapter(
        root,
        wantedFolder,
        title.trim() || null,
      )
      await study.reload()
      study.select(entry.id)
      open = false
    } catch (cause) {
      error = describeError(cause)
    } finally {
      busy = false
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
    <div class="panel" role="dialog" aria-modal="true" aria-label="New chapter">
      <header class="head">
        <h2>New chapter</h2>
        <button type="button" class="icon" title="Close (Esc)" onclick={close}>✕</button>
      </header>

      <form
        class="body"
        onsubmit={(event) => {
          event.preventDefault()
          void submit()
        }}
      >
        <label class="field">
          <span class="label">Title</span>
          <input
            bind:this={titleInput}
            type="text"
            bind:value={title}
            placeholder={folder || 'Chapter title'}
            disabled={busy}
          />
        </label>

        <label class="field">
          <span class="label">Folder</span>
          <input
            type="text"
            value={folder}
            placeholder={nextFolder()}
            disabled={busy}
            oninput={(event) => {
              folder = (event.currentTarget as HTMLInputElement).value
              folderTouched = true
            }}
          />
        </label>
        {#if !folderTouched}
          <p class="hint">Suggested from the highest chapter number in this study.</p>
        {/if}

        <p class="hint">
          Creates the folder under the study root with the closed-schema scaffold:
          the eight required stage files, an empty optional <code>billboard.qmd</code>,
          and <code>code/</code>, <code>data/</code>, <code>plots/</code>.
        </p>

        {#if error}
          <p class="error" role="alert">{error}</p>
        {/if}

        <footer class="actions">
          <button type="button" class="ghost" disabled={busy} onclick={close}>
            Cancel
          </button>
          <button type="submit" class="primary" disabled={busy || !study.index}>
            {busy ? 'Creating…' : 'Create chapter'}
          </button>
        </footer>
      </form>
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
    width: min(28rem, 100%);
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
    display: flex;
    flex-direction: column;
    gap: 0.65rem;
    padding: 0.85rem 0.9rem;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
  }

  .label {
    font-size: 0.72rem;
    font-weight: 600;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  input {
    font: inherit;
    font-size: 0.86rem;
    padding: 0.38rem 0.5rem;
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    background: var(--bg);
    color: var(--text);
  }

  input:focus {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }

  .hint {
    margin: 0;
    font-size: 0.74rem;
    line-height: 1.4;
    color: var(--muted);
  }

  code {
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 0.72rem;
  }

  .error {
    margin: 0;
    padding: 0.38rem 0.5rem;
    font-size: 0.78rem;
    color: #b3261e;
    background: rgba(179, 38, 30, 0.08);
    border-radius: 6px;
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 0.45rem;
    padding-top: 0.25rem;
  }

  button.ghost,
  button.primary {
    font: inherit;
    font-size: 0.8rem;
    padding: 0.32rem 0.7rem;
    border-radius: 6px;
    cursor: pointer;
  }

  button.ghost {
    background: none;
    border: 1px solid var(--border);
    color: var(--text);
  }

  button.primary {
    background: var(--accent);
    border: 1px solid var(--accent);
    color: #fff;
  }

  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
