<script lang="ts">
  import { renderQmd } from '../markdown/render'
  import { study } from '../study.svelte'

  let { text, chapterId }: { text: string; chapterId: string } = $props()

  let html = $state('')
  let failure = $state<string | null>(null)

  // Debounced: the preview is a pure function of the buffer.
  $effect(() => {
    const source = text
    const base = study.previewBaseUrl
    const chapter = chapterId

    const timer = setTimeout(() => {
      try {
        html = renderQmd(source, {
          resolvePlot: (relative) => {
            if (base === null || !relative.startsWith('plots/')) return null
            const rest = relative.slice('plots/'.length)
            const encoded = rest.split('/').map(encodeURIComponent).join('/')
            return `${base}/plots/${encodeURIComponent(chapter)}/${encoded}`
          },
        })
        failure = null
      } catch (cause) {
        failure = cause instanceof Error ? cause.message : String(cause)
      }
    }, 120)
    return () => clearTimeout(timer)
  })
</script>

<div class="preview-scroll">
  {#if failure}
    <p class="failure">Preview failed: {failure}</p>
  {/if}
  <article class="qmd-body">{@html html}</article>
</div>

<style>
  .preview-scroll {
    height: 100%;
    min-height: 0;
    overflow-y: auto;
    padding: 1.1rem 1.6rem 4rem;
    background: var(--bg);
  }

  .qmd-body {
    max-width: var(--preview-width);
    margin: 0 auto;
    font-size: var(--doc-font);
    line-height: 1.65;
  }

  .qmd-body :global(h1),
  .qmd-body :global(h2),
  .qmd-body :global(h3),
  .qmd-body :global(h4) {
    line-height: 1.25;
    margin: 1.6em 0 0.5em;
    font-weight: 600;
  }

  .qmd-body :global(h1) {
    font-size: 1.7em;
    margin-top: 0.2em;
  }

  .qmd-body :global(h2) {
    font-size: 1.35em;
    padding-bottom: 0.25em;
    border-bottom: 1px solid var(--border);
  }

  .qmd-body :global(h3) {
    font-size: 1.12em;
  }

  .qmd-body :global(h4) {
    font-size: 1.04em;
    color: var(--muted);
  }

  .qmd-body :global(p) {
    margin: 0.7em 0;
  }

  .qmd-body :global(ul),
  .qmd-body :global(ol) {
    margin: 0.6em 0;
    padding-left: 1.4em;
  }

  .qmd-body :global(li) {
    margin: 0.25em 0;
  }

  .qmd-body :global(li > p) {
    margin: 0.2em 0;
  }

  .qmd-body :global(a) {
    color: var(--accent);
    text-decoration: none;
  }

  .qmd-body :global(a:hover) {
    text-decoration: underline;
  }

  .qmd-body :global(strong) {
    font-weight: 600;
  }

  .qmd-body :global(hr) {
    border: none;
    border-top: 1px solid var(--border);
    margin: 1.6em 0;
  }

  .qmd-body :global(blockquote) {
    margin: 0.9em 0;
    padding: 0.1em 0 0.1em 1em;
    border-left: 3px solid var(--border-strong);
    color: var(--muted);
  }

  .qmd-body :global(code) {
    font-family: var(--mono);
    font-size: 0.84em;
    padding: 0.1em 0.32em;
    border-radius: 3px;
    background: var(--code-bg);
  }

  .qmd-body :global(pre) {
    margin: 0.9em 0;
    padding: 0.75rem 0.9rem;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--panel-alt);
    overflow-x: auto;
  }

  .qmd-body :global(pre code) {
    padding: 0;
    background: none;
    font-size: 0.82em;
  }

  .qmd-body :global(table) {
    border-collapse: collapse;
    margin: 0.9em 0;
    font-size: 0.85em;
    width: 100%;
  }

  .qmd-body :global(th),
  .qmd-body :global(td) {
    border: 1px solid var(--border);
    padding: 0.35rem 0.6rem;
    text-align: left;
  }

  .qmd-body :global(th) {
    background: var(--panel-alt);
    font-weight: 600;
  }

  .qmd-body :global(.plot-embed) {
    display: block;
    width: 100%;
    height: 380px;
    margin: 1em 0;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: #fff;
  }

  .qmd-body :global(img) {
    max-width: 100%;
    height: auto;
    border-radius: 6px;
  }

  /* ── maths ───────────────────────────────────────────────── */

  .qmd-body :global(.math-block) {
    margin: 1em 0;
    overflow-x: auto;
    overflow-y: hidden;
    padding: 0.2rem 0;
  }

  .qmd-body :global(.katex) {
    font-size: 1.02em;
  }

  .qmd-body :global(.katex-display) {
    margin: 0;
  }

  /* ── Quarto callouts ─────────────────────────────────────── */

  .qmd-body :global(.callout) {
    --callout: var(--accent);
    margin: 1em 0;
    border: 1px solid color-mix(in srgb, var(--callout) 35%, var(--border));
    border-left: 3px solid var(--callout);
    border-radius: 7px;
    background: color-mix(in srgb, var(--callout) 6%, var(--panel));
    overflow: hidden;
  }

  .qmd-body :global(.callout-warning),
  .qmd-body :global(.callout-caution) {
    --callout: var(--warn);
  }

  .qmd-body :global(.callout-important) {
    --callout: var(--danger);
  }

  .qmd-body :global(.callout-tip) {
    --callout: var(--ok);
  }

  .qmd-body :global(.callout-head) {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    padding: 0.5rem 0.85rem 0.15rem;
    font-size: 0.92em;
    font-weight: 600;
    color: var(--callout);
  }

  .qmd-body :global(.callout-mark) {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--callout);
  }

  .qmd-body :global(.callout-body) {
    padding: 0.1rem 0.85rem 0.55rem;
  }

  .qmd-body :global(.callout-body > :first-child) {
    margin-top: 0.2em;
  }

  .failure {
    max-width: 46rem;
    margin: 0 auto 1rem;
    padding: 0.5rem 0.75rem;
    border-radius: 6px;
    font-size: 0.82rem;
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 12%, var(--panel));
  }
</style>
