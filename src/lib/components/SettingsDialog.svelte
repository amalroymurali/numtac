<script lang="ts">
  import {
    FONT_MAX,
    FONT_MIN,
    SIDEBAR_MAX,
    SIDEBAR_MIN,
    SPLIT_MAX,
    SPLIT_MIN,
    WIDTH_MAX,
    WIDTH_MIN,
    ui,
  } from '../ui.svelte'

  let { open = $bindable(false) }: { open: boolean } = $props()

  function close(): void {
    open = false
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape' && open) {
      event.preventDefault()
      close()
    }
  }

  function number(event: Event): number {
    return Number((event.currentTarget as HTMLInputElement).value)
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
    <div class="panel" role="dialog" aria-modal="true" aria-label="Settings">
      <header class="head">
        <h2>Settings</h2>
        <button type="button" class="icon" title="Close (Esc)" onclick={close}>✕</button>
      </header>

      <div class="body">
        <section>
          <h3>Text</h3>

          <label class="row">
            <span class="label">Size</span>
            <input
              type="range"
              min={FONT_MIN}
              max={FONT_MAX}
              step="1"
              value={ui.fontSize}
              oninput={(event) => ui.setFontSize(number(event))}
            />
            <span class="value">{ui.fontSize} px</span>
          </label>

          <label class="row">
            <span class="label">Editor width</span>
            <input
              type="range"
              min={WIDTH_MIN}
              max={WIDTH_MAX}
              step="1"
              value={ui.editorWidth}
              disabled={ui.editorFull}
              oninput={(event) => ui.setEditorWidth(number(event))}
            />
            <span class="value">{ui.editorFull ? 'Full' : `${ui.editorWidth} rem`}</span>
          </label>
          <label class="check">
            <input
              type="checkbox"
              checked={ui.editorFull}
              onchange={(event) => ui.setEditorFull(event.currentTarget.checked)}
            />
            Full width
          </label>

          <label class="row">
            <span class="label">Preview width</span>
            <input
              type="range"
              min={WIDTH_MIN}
              max={WIDTH_MAX}
              step="1"
              value={ui.previewWidth}
              disabled={ui.previewFull}
              oninput={(event) => ui.setPreviewWidth(number(event))}
            />
            <span class="value">{ui.previewFull ? 'Full' : `${ui.previewWidth} rem`}</span>
          </label>
          <label class="check">
            <input
              type="checkbox"
              checked={ui.previewFull}
              onchange={(event) => ui.setPreviewFull(event.currentTarget.checked)}
            />
            Full width
          </label>

          <div class="actions">
            <button type="button" class="ghost" onclick={() => ui.resetText()}>Reset text</button>
          </div>
        </section>

        <section>
          <h3>Layout</h3>

          <label class="row">
            <span class="label">Chapter list</span>
            <input
              type="range"
              min={SIDEBAR_MIN}
              max={SIDEBAR_MAX}
              step="2"
              value={ui.sidebarWidth}
              oninput={(event) => ui.setSidebarWidth(number(event))}
            />
            <span class="value">{ui.sidebarWidth} px</span>
          </label>

          <label class="row">
            <span class="label">Editor / preview</span>
            <input
              type="range"
              min={Math.round(SPLIT_MIN * 100)}
              max={Math.round(SPLIT_MAX * 100)}
              step="1"
              value={Math.round(ui.splitRatio * 100)}
              oninput={(event) => ui.setSplitRatio(number(event) / 100)}
            />
            <span class="value">{Math.round(ui.splitRatio * 100)} / {100 - Math.round(ui.splitRatio * 100)}</span>
          </label>

          <div class="actions">
            <button type="button" class="ghost" onclick={() => ui.resetLayout()}>Reset layout</button>
          </div>
        </section>
      </div>

      <footer class="foot">
        Preferences are stored on this machine and survive a restart.
        <button type="button" class="primary" onclick={close}>Done</button>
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
    padding: 0.4rem 0.9rem 0.6rem;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
  }

  section {
    padding: 0.5rem 0 0.6rem;
    border-bottom: 1px solid var(--border);
  }

  section:last-child {
    border-bottom: none;
  }

  h3 {
    margin: 0 0 0.5rem;
    font-size: 0.68rem;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .row {
    display: grid;
    grid-template-columns: 7.2rem 1fr 4.4rem;
    align-items: center;
    gap: 0.6rem;
    padding: 0.22rem 0;
    font-size: 0.78rem;
  }

  .label {
    color: var(--text);
  }

  .value {
    font-size: 0.72rem;
    color: var(--muted);
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  input[type='range'] {
    width: 100%;
    accent-color: var(--accent);
  }

  input[type='range']:disabled {
    opacity: 0.4;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    margin: 0.1rem 0 0.35rem 7.8rem;
    font-size: 0.74rem;
    color: var(--muted);
  }

  .check input {
    accent-color: var(--accent);
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    padding-top: 0.35rem;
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

  .ghost:hover {
    background: var(--hover);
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
