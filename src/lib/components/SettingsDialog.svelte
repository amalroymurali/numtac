<script lang="ts">
  import {
    CODE_HIGHLIGHT_OPTIONS,
    CURSOR_STYLES,
    EDITOR_BACKGROUNDS,
    EDITOR_FONTS,
    EDITOR_PALETTES,
    FONT_MAX,
    FONT_MIN,
    LINE_HEIGHT_MAX,
    LINE_HEIGHT_MIN,
    OUTLINE_WIDTH_MAX,
    OUTLINE_WIDTH_MIN,
    SIDEBAR_MAX,
    SIDEBAR_MIN,
    UI_SCALE_MAX,
    UI_SCALE_MIN,
    UI_SCALE_STEP,
    SPLIT_MAX,
    SPLIT_MIN,
    WIDTH_MAX,
    WIDTH_MIN,
    resolveCodeHighlight,
    ui,
    type CodeHighlightId,
    type CursorStyle,
    type EditorBackgroundId,
    type EditorPaletteId,
  } from '../ui.svelte'
  import { IS_MAC } from '../keybindings.svelte'

  let {
    open = $bindable(false),
    onopenshortcuts,
  }: { open: boolean; onopenshortcuts?: () => void } = $props()
  let highlight = $derived(
    resolveCodeHighlight(ui.codeHighlight, ui.codeHighlightTop, ui.codeHighlightBottom),
  )

  function close(): void {
    open = false
  }

  function openShortcuts(): void {
    open = false
    onopenshortcuts?.()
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

  function text(event: Event): string {
    return (event.currentTarget as HTMLInputElement | HTMLSelectElement).value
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
    <div class="panel" role="dialog" aria-modal="true" aria-label="Preferences">
      <header class="head">
        <h2>Preferences</h2>
        <button type="button" class="icon" title="Close (Esc)" onclick={close}>✕</button>
      </header>

      <div class="body">
        <section>
          <h3>Interface</h3>

          <label class="row">
            <span class="label">Size</span>
            <input
              type="range"
              min={UI_SCALE_MIN}
              max={UI_SCALE_MAX}
              step={UI_SCALE_STEP}
              value={ui.uiScale}
              oninput={(event) => ui.setUiScale(number(event))}
            />
            <span class="value">{Math.round(ui.uiScale * 100)} %</span>
          </label>
          <button type="button" class="ghost small" onclick={() => ui.resetUiScale()}>
            Reset to 100 %
          </button>
          <p class="hint">
            Scales the panels, tables, buttons and labels. The document text has
            its own size below.
          </p>
        </section>

        <section>
          <h3>Shortcuts</h3>
          <div class="row">
            <span class="label">Keyboard</span>
            <span class="hint">Every panel jump and editor command is editable.</span>
            <button type="button" class="ghost" onclick={openShortcuts}>Edit…</button>
          </div>
          <p class="hint shortcut-hint">
            Opens the same editable sheet as {IS_MAC ? '⌘/' : 'Ctrl+/'}. Per-row reset and Reset all restore defaults.
          </p>
        </section>

        <section>
          <h3>Document</h3>

          <label class="row">
            <span class="label">Text size</span>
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
            <button type="button" class="ghost" onclick={() => ui.resetText()}>Reset document</button>
          </div>
        </section>

        <section>
          <h3>Editor</h3>

          <label class="row">
            <span class="label">Source font</span>
            <select
              aria-label="Source font"
              value={ui.editorFont}
              onchange={(event) => ui.setEditorFont(text(event))}
            >
              {#each EDITOR_FONTS as font}
                <option value={font.id}>{font.label}</option>
              {/each}
            </select>
            <span class="value"></span>
          </label>

          <label class="row">
            <span class="label">Line height</span>
            <input
              type="range"
              aria-label="Line height"
              min={LINE_HEIGHT_MIN}
              max={LINE_HEIGHT_MAX}
              step="0.05"
              value={ui.editorLineHeight}
              oninput={(event) => ui.setEditorLineHeight(number(event))}
            />
            <span class="value">{ui.editorLineHeight.toFixed(2)}</span>
          </label>

          <label class="row">
            <span class="label">Palette</span>
            <select
              aria-label="Editor palette"
              value={ui.editorPalette}
              onchange={(event) => ui.setEditorPalette(text(event) as EditorPaletteId)}
            >
              {#each EDITOR_PALETTES as palette}
                <option value={palette.id}>{palette.label}</option>
              {/each}
            </select>
            <span class="swatch" style="background: {ui.editorPalette === 'studio'
              ? 'var(--bg)'
              : EDITOR_PALETTES.find((p) => p.id === ui.editorPalette)?.bg}"></span>
          </label>

          <div class="row">
            <span class="label">Text colour</span>
            <div class="colour">
              <input
                type="color"
                aria-label="Text colour"
                value={ui.editorTextColor || (ui.editorBackground === 'paper' ? '#3b3226' : '#1d1d1f')}
                oninput={(event) => ui.setEditorTextColor(text(event))}
              />
              {#if ui.editorTextColor}
                <button type="button" class="link" onclick={() => ui.setEditorTextColor('')}>
                  Follow palette
                </button>
              {:else}
                <span class="hint">from the palette or paper ink</span>
              {/if}
            </div>
            <span class="value"></span>
          </div>

          <label class="row">
            <span class="label">Background</span>
            <select
              aria-label="Editor background"
              value={ui.editorBackground}
              onchange={(event) => ui.setEditorBackground(text(event) as EditorBackgroundId)}
            >
              {#each EDITOR_BACKGROUNDS as background}
                <option value={background.id}>{background.label}</option>
              {/each}
            </select>
            <span
              class="swatch"
              style={ui.editorBackground === 'paper'
                ? "background-color: #f9f4e2; background-image: url('/paper-grain.png'); background-repeat: repeat"
                : `background: ${ui.editorPalette === 'studio'
                    ? 'var(--bg)'
                    : EDITOR_PALETTES.find((p) => p.id === ui.editorPalette)?.bg}`}
            ></span>
          </label>

          <label class="row">
            <span class="label">Code highlight</span>
            <select
              aria-label="Code highlight"
              value={ui.codeHighlight}
              onchange={(event) => ui.setCodeHighlight(text(event) as CodeHighlightId)}
            >
              {#each CODE_HIGHLIGHT_OPTIONS as option (option.id)}
                <option value={option.id}>{option.label}</option>
              {/each}
            </select>
            <span class="swatch" style="background: {highlight.block}"></span>
          </label>

          {#if ui.codeHighlight === 'custom'}
            <div class="row">
              <span class="label">Highlight top</span>
              <div class="colour">
                <input
                  type="color"
                  aria-label="Highlight top colour"
                  value={ui.codeHighlightTop}
                  oninput={(event) => ui.setCodeHighlightTop(text(event))}
                />
                <span class="hint">{ui.codeHighlightTop}</span>
              </div>
              <span class="value"></span>
            </div>
            <div class="row">
              <span class="label">Highlight bottom</span>
              <div class="colour">
                <input
                  type="color"
                  aria-label="Highlight bottom colour"
                  value={ui.codeHighlightBottom}
                  oninput={(event) => ui.setCodeHighlightBottom(text(event))}
                />
                <span class="hint">{ui.codeHighlightBottom}</span>
              </div>
              <span class="value"></span>
            </div>
          {/if}
          <p class="hint highlight-hint">
            Applied to inline code and fenced code blocks on the Paper background.
            <button type="button" class="link" onclick={() => ui.resetCodeHighlight()}>
              Reset highlight
            </button>
          </p>

          <div class="row">
            <span class="label">Cursor</span>
            <div class="seg" role="group" aria-label="Cursor style">
              {#each CURSOR_STYLES as style}
                <button
                  type="button"
                  class:active={ui.cursorStyle === style.id}
                  aria-pressed={ui.cursorStyle === style.id}
                  onclick={() => ui.setCursorStyle(style.id as CursorStyle)}
                >{style.label}</button>
              {/each}
            </div>
            <span class="value"></span>
          </div>

          <div class="row">
            <span class="label">Cursor colour</span>
            <div class="colour">
              <input
                type="color"
                aria-label="Cursor colour"
                value={ui.cursorColor || '#2f6fed'}
                oninput={(event) => ui.setCursorColor(text(event))}
              />
              {#if ui.cursorColor}
                <button type="button" class="link" onclick={() => ui.setCursorColor('')}>
                  Follow palette
                </button>
              {:else}
                <span class="hint">from the palette</span>
              {/if}
            </div>
            <span class="value"></span>
          </div>

          <label class="check">
            <input
              type="checkbox"
              checked={ui.cursorBlink}
              onchange={(event) => ui.setCursorBlink(event.currentTarget.checked)}
            />
            Blink the cursor
          </label>

          <div class="row">
            <span class="label">Selection</span>
            <div class="colour">
              <input
                type="color"
                aria-label="Selection colour"
                value={ui.selectionColor || '#2f6fed'}
                oninput={(event) => ui.setSelectionColor(text(event))}
              />
              {#if ui.selectionColor}
                <button type="button" class="link" onclick={() => ui.setSelectionColor('')}>
                  Follow palette
                </button>
              {:else}
                <span class="hint">from the palette</span>
              {/if}
            </div>
            <span class="value"></span>
          </div>

          <label class="check">
            <input
              type="checkbox"
              checked={ui.lineNumbers}
              onchange={(event) => ui.setLineNumbers(event.currentTarget.checked)}
            />
            Line numbers
          </label>
          <label class="check">
            <input
              type="checkbox"
              checked={ui.activeLine}
              onchange={(event) => ui.setActiveLine(event.currentTarget.checked)}
            />
            Highlight the active line
          </label>
          <label class="check">
            <input
              type="checkbox"
              checked={ui.wordWrap}
              onchange={(event) => ui.setWordWrap(event.currentTarget.checked)}
            />
            Wrap long lines
          </label>

          <div class="actions">
            <button type="button" class="ghost" onclick={() => ui.resetEditor()}>Reset editor</button>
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
          <label class="check">
            <input
              type="checkbox"
              checked={ui.sidebarOpen}
              onchange={(event) => ui.setSidebarOpen(event.currentTarget.checked)}
            />
            Show the chapter list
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

          <label class="row">
            <span class="label">Outline width</span>
            <input
              type="range"
              min={OUTLINE_WIDTH_MIN}
              max={OUTLINE_WIDTH_MAX}
              step="2"
              value={ui.outlineWidth}
              oninput={(event) => ui.setOutlineWidth(number(event))}
            />
            <span class="value">{ui.outlineWidth} px</span>
          </label>
          <label class="check">
            <input
              type="checkbox"
              checked={ui.outlineOpen}
              onchange={(event) => ui.setOutlineOpen(event.currentTarget.checked)}
            />
            Show the heading outline
          </label>

          <div class="actions">
            <button type="button" class="ghost" onclick={() => ui.resetLayout()}>Reset layout</button>
          </div>
        </section>
      </div>

      <footer class="foot">
        <span>Preferences are stored on this machine and survive a restart.</span>
        <span class="foot-actions">
          <button type="button" class="ghost" onclick={() => ui.resetPreferences()}>
            Restore defaults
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

  .hint {
    font-size: 0.7rem;
    color: var(--muted);
  }

  select {
    width: 100%;
    font: inherit;
    font-size: 0.76rem;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    padding: 0.16rem 0.35rem;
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

  .seg {
    display: flex;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    overflow: hidden;
  }

  .seg button {
    flex: 1;
    font: inherit;
    font-size: 0.72rem;
    color: var(--muted);
    background: none;
    border: none;
    padding: 0.18rem 0.4rem;
    cursor: pointer;
  }

  .seg button + button {
    border-left: 1px solid var(--border);
  }

  .seg button:hover {
    background: var(--hover);
    color: var(--text);
  }

  .seg button.active {
    color: #fff;
    background: var(--accent);
  }

  .colour {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  input[type='color'] {
    width: 2rem;
    height: 1.35rem;
    padding: 0;
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    background: none;
    cursor: pointer;
  }

  .shortcut-hint {
    margin: 0.05rem 0 0.15rem 0;
  }

  .row .ghost {
    font-size: 0.72rem;
    padding: 0.18rem 0.4rem;
    justify-self: stretch;
    text-align: center;
  }

  .swatch {
    width: 1.1rem;
    height: 1.1rem;
    justify-self: end;
    border: 1px solid var(--border-strong);
    border-radius: 4px;
  }

  .highlight-hint {
    margin: 0.1rem 0 0.35rem 7.8rem;
  }

  .link {
    font: inherit;
    font-size: 0.7rem;
    color: var(--accent);
    background: none;
    border: none;
    padding: 0;
    cursor: pointer;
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

  .foot-actions {
    display: flex;
    align-items: center;
    gap: 0.45rem;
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
