<script lang="ts">
  import { tick, untrack } from 'svelte'
  import katex from 'katex'
  import type { MathTarget } from '../editor/livePreview'

  let {
    target,
    anchor,
    onapply,
    onclose,
  }: {
    target: MathTarget
    anchor: { left: number; top: number }
    onapply: (tex: string, display: boolean) => void
    onclose: () => void
  } = $props()

  interface Symbol {
    label: string
    tex: string
  }

  const PALETTE: Symbol[] = [
    { label: 'a/b', tex: '\\frac{}{}' },
    { label: '√', tex: '\\sqrt{}' },
    { label: 'x²', tex: '^{}' },
    { label: 'xₙ', tex: '_{}' },
    { label: '∑', tex: '\\sum_{}^{}' },
    { label: '∫', tex: '\\int_{}^{}' },
    { label: '∂', tex: '\\partial' },
    { label: '∇', tex: '\\nabla' },
    { label: 'α', tex: '\\alpha' },
    { label: 'β', tex: '\\beta' },
    { label: 'γ', tex: '\\gamma' },
    { label: 'δ', tex: '\\delta' },
    { label: 'ε', tex: '\\epsilon' },
    { label: 'θ', tex: '\\theta' },
    { label: 'λ', tex: '\\lambda' },
    { label: 'μ', tex: '\\mu' },
    { label: 'ν', tex: '\\nu' },
    { label: 'ρ', tex: '\\rho' },
    { label: 'σ', tex: '\\sigma' },
    { label: 'τ', tex: '\\tau' },
    { label: 'φ', tex: '\\phi' },
    { label: 'ω', tex: '\\omega' },
    { label: 'Δ', tex: '\\Delta' },
    { label: 'Ω', tex: '\\Omega' },
    { label: '≤', tex: '\\le' },
    { label: '≥', tex: '\\ge' },
    { label: '≠', tex: '\\ne' },
    { label: '≈', tex: '\\approx' },
    { label: '±', tex: '\\pm' },
    { label: '×', tex: '\\times' },
    { label: '·', tex: '\\cdot' },
    { label: '→', tex: '\\to' },
    { label: '∞', tex: '\\infty' },
  ]

  let tex = $state('')
  let display = $state(false)
  let input = $state<HTMLTextAreaElement>()

  let preview = $derived(render(tex))
  let removable = $derived(target.to > target.from)

  $effect(() => {
    const current = target
    untrack(() => {
      tex = current.tex
      display = current.display
      void tick().then(() => {
        input?.focus()
        input?.setSelectionRange(tex.length, tex.length)
      })
    })
  })

  function render(value: string): string {
    return katex.renderToString(value, {
      displayMode: display,
      throwOnError: false,
      strict: false,
      trust: false,
      output: 'htmlAndMathml',
      errorColor: '#cf3b3b',
    })
  }

  function insert(snippet: string): void {
    const element = input
    if (!element) return

    const start = element.selectionStart
    const end = element.selectionEnd
    tex = tex.slice(0, start) + snippet + tex.slice(end)

    // Put the caret inside the first `{}` of a template, or after the symbol.
    const placeholder = snippet.indexOf('{}')
    const caret = placeholder >= 0 ? start + placeholder + 1 : start + snippet.length
    void tick().then(() => {
      element.focus()
      element.setSelectionRange(caret, caret)
    })
  }

  function apply(): void {
    onapply(tex, display)
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault()
      onclose()
      return
    }
    if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
      event.preventDefault()
      apply()
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

<div
  class="math-pop"
  role="dialog"
  aria-label="Edit equation"
  style="left: {anchor.left}px; top: {anchor.top}px"
>
  <div class="head">
    <span class="sigma" aria-hidden="true">∑</span>
    <span class="title">{removable ? 'Edit equation' : 'New equation'}</span>
    <button
      type="button"
      class="badge"
      title="Toggle inline / display"
      onclick={() => (display = !display)}
    >{display ? 'display' : 'inline'}</button>
    <button type="button" class="icon" title="Close (Esc)" onclick={onclose}>✕</button>
  </div>

  <textarea
    bind:this={input}
    bind:value={tex}
    spellcheck="false"
    placeholder="Re_\tau = u_\tau \delta / \nu"
    aria-label="LaTeX"
  ></textarea>

  <div class="palette">
    {#each PALETTE as symbol (symbol.label)}
      <button
        type="button"
        title={symbol.tex}
        onclick={() => insert(symbol.tex)}
      >{symbol.label}</button>
    {/each}
  </div>

  <div class="preview" class:display={target.display}>
    {#if tex.trim()}
      <div class="rendered">{@html preview}</div>
    {:else}
      <span class="empty">The rendered equation appears here.</span>
    {/if}
  </div>

  <div class="actions">
    <span class="hint">⌘⏎ apply · Esc cancel</span>
    {#if removable}
      <button type="button" class="remove" onclick={() => onapply('', display)}>Remove</button>
    {/if}
    <button type="button" class="ghost" onclick={onclose}>Cancel</button>
    <button type="button" class="primary" onclick={apply}>Apply</button>
  </div>
</div>

<style>
  .math-pop {
    position: fixed;
    z-index: 55;
    width: 27rem;
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
    padding: 0.6rem;
    background: var(--panel);
    border: 1px solid var(--border-strong);
    border-radius: 9px;
    box-shadow: 0 18px 50px rgb(0 0 0 / 32%);
  }

  .head {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    font-size: 0.74rem;
  }

  .sigma {
    color: var(--accent);
    font-size: 0.95rem;
    line-height: 1;
  }

  .title {
    font-weight: 600;
  }

  .badge {
    font: inherit;
    font-size: 0.62rem;
    cursor: pointer;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--muted);
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    padding: 0.05rem 0.35rem;
    background: var(--panel-alt);
  }

  .badge:hover {
    border-color: var(--accent);
    color: var(--text);
  }

  .icon {
    margin-left: auto;
    font: inherit;
    font-size: 0.75rem;
    color: var(--muted);
    background: none;
    border: 1px solid transparent;
    border-radius: 5px;
    padding: 0.05rem 0.35rem;
    cursor: pointer;
  }

  .icon:hover {
    background: var(--hover);
    color: var(--text);
  }

  textarea {
    font-family: var(--mono);
    font-size: 0.78rem;
    line-height: 1.5;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    padding: 0.4rem 0.5rem;
    resize: vertical;
    min-height: 3.2rem;
    max-height: 9rem;
  }

  textarea:focus {
    outline: 2px solid var(--accent);
    outline-offset: 0;
  }

  .palette {
    display: flex;
    flex-wrap: wrap;
    gap: 0.22rem;
  }

  .palette button {
    font: inherit;
    font-size: 0.72rem;
    line-height: 1;
    min-width: 1.6rem;
    height: 1.55rem;
    padding: 0 0.28rem;
    color: var(--text);
    background: var(--panel-alt);
    border: 1px solid var(--border);
    border-radius: 4px;
    cursor: pointer;
  }

  .palette button:hover {
    background: var(--hover);
    border-color: var(--border-strong);
  }

  .preview {
    min-height: 2.9rem;
    max-height: 9rem;
    overflow: auto;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0.45rem 0.5rem;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 6px;
  }

  .rendered {
    font-size: 0.95rem;
  }

  .preview.display .rendered {
    width: 100%;
  }

  .empty {
    font-size: 0.72rem;
    color: var(--muted);
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 0.35rem;
  }

  .hint {
    flex: 1;
    font-size: 0.66rem;
    color: var(--muted);
  }

  .ghost,
  .primary,
  .remove {
    font: inherit;
    font-size: 0.74rem;
    border-radius: 5px;
    padding: 0.2rem 0.6rem;
    cursor: pointer;
  }

  .ghost {
    color: var(--text);
    background: none;
    border: 1px solid var(--border-strong);
  }

  .primary {
    color: #fff;
    background: var(--accent);
    border: 1px solid var(--accent);
    font-weight: 500;
  }

  .remove {
    color: var(--danger);
    background: none;
    border: 1px solid color-mix(in srgb, var(--danger) 40%, var(--border));
  }

  .ghost:hover,
  .remove:hover,
  .primary:hover {
    filter: brightness(1.06);
  }
</style>
