<script lang="ts">
  import { renderQmd } from '../markdown/render'
  import { study } from '../study.svelte'

  let { text, chapterId }: { text: string; chapterId: string } = $props()

  let rendered = $derived.by(() => {
    const base = study.previewBaseUrl
    const chapter = chapterId
    try {
      const html = renderQmd(text, {
        resolvePlot: (relative) => {
          if (base === null || !relative.startsWith('plots/')) return null
          const rest = relative.slice('plots/'.length)
          const encoded = rest.split('/').map(encodeURIComponent).join('/')
          return `${base}/plots/${encodeURIComponent(chapter)}/${encoded}`
        },
      })
      return { html, error: null as string | null }
    } catch (cause) {
      return {
        html: '',
        error: cause instanceof Error ? cause.message : String(cause),
      }
    }
  })
</script>

<div class="frame">
  {#if rendered.error}
    <p class="failure">Slide preview failed: {rendered.error}</p>
  {:else}
    <article class="slide">{@html rendered.html}</article>
  {/if}
</div>

<style>
  .frame {
    flex: 1;
    min-height: 0;
    display: grid;
    place-items: center;
    padding: 1rem;
    overflow: auto;
    background: var(--bg);
  }

  .slide {
    width: 100%;
    max-width: 980px;
    aspect-ratio: 16 / 9;
    padding: 2.2rem 2.8rem;
    overflow: auto;
    border-radius: 8px;
    background: #fff;
    color: #1f2328;
    box-shadow: 0 18px 50px rgb(0 0 0 / 30%);
    font-size: 16px;
    line-height: 1.5;
  }

  .slide :global(h1),
  .slide :global(h2),
  .slide :global(h3),
  .slide :global(h4) {
    margin: 0.9em 0 0.35em;
    line-height: 1.2;
    font-weight: 600;
    color: #111827;
  }

  .slide :global(h1) {
    margin-top: 0;
    font-size: 2em;
  }

  .slide :global(h2) {
    margin-top: 0;
    font-size: 1.65em;
  }

  .slide :global(h3) {
    font-size: 1.2em;
  }

  .slide :global(h4) {
    font-size: 1.05em;
    color: #4b5563;
  }

  .slide :global(p) {
    margin: 0.55em 0;
  }

  .slide :global(ul),
  .slide :global(ol) {
    margin: 0.55em 0;
    padding-left: 1.4em;
  }

  .slide :global(li) {
    margin: 0.2em 0;
  }

  .slide :global(a) {
    color: #2563eb;
    text-decoration: none;
  }

  .slide :global(a:hover) {
    text-decoration: underline;
  }

  .slide :global(strong) {
    font-weight: 600;
  }

  .slide :global(hr) {
    border: none;
    border-top: 1px solid #d1d5db;
    margin: 1.2em 0;
  }

  .slide :global(blockquote) {
    margin: 0.8em 0;
    padding: 0.1em 0 0.1em 1em;
    border-left: 3px solid #9ca3af;
    color: #4b5563;
  }

  .slide :global(code) {
    font-family: var(--mono);
    font-size: 0.85em;
    padding: 0.08em 0.3em;
    border-radius: 3px;
    background: #f3f4f6;
  }

  .slide :global(pre) {
    margin: 0.8em 0;
    padding: 0.7rem 0.9rem;
    border-radius: 7px;
    border: 1px solid #e5e7eb;
    background: #f9fafb;
    overflow-x: auto;
  }

  .slide :global(pre code) {
    padding: 0;
    background: none;
    font-size: 0.82em;
  }

  .slide :global(table) {
    border-collapse: collapse;
    margin: 0.8em 0;
    font-size: 0.85em;
    width: 100%;
  }

  .slide :global(th),
  .slide :global(td) {
    border: 1px solid #d1d5db;
    padding: 0.3rem 0.55rem;
    text-align: left;
  }

  .slide :global(th) {
    background: #f3f4f6;
    font-weight: 600;
  }

  .slide :global(img) {
    max-width: 100%;
    height: auto;
    border-radius: 6px;
  }

  .slide :global(.plot-embed) {
    display: block;
    width: 100%;
    height: 320px;
    margin: 0.8em 0;
    border: 1px solid #e5e7eb;
    border-radius: 8px;
    background: #fff;
  }

  .slide :global(.math-block) {
    margin: 0.8em 0;
    overflow-x: auto;
    overflow-y: hidden;
  }

  .slide :global(.katex) {
    font-size: 1em;
  }

  .slide :global(.callout) {
    --callout: #2563eb;
    margin: 0.8em 0;
    border: 1px solid color-mix(in srgb, var(--callout) 35%, #e5e7eb);
    border-left: 3px solid var(--callout);
    border-radius: 7px;
    background: color-mix(in srgb, var(--callout) 6%, #fff);
    overflow: hidden;
  }

  .slide :global(.callout-warning),
  .slide :global(.callout-caution) {
    --callout: #d97706;
  }

  .slide :global(.callout-important) {
    --callout: #dc2626;
  }

  .slide :global(.callout-tip) {
    --callout: #16a34a;
  }

  .slide :global(.callout-head) {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    padding: 0.45rem 0.8rem 0.1rem;
    font-size: 0.92em;
    font-weight: 600;
    color: var(--callout);
  }

  .slide :global(.callout-mark) {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--callout);
  }

  .slide :global(.callout-body) {
    padding: 0.1rem 0.8rem 0.5rem;
  }

  .slide :global(.callout-body > :first-child) {
    margin-top: 0.2em;
  }

  .slide :global(.columns) {
    display: flex;
    align-items: flex-start;
    gap: 1rem;
    margin: 0.6em 0;
  }

  .slide :global(.column) {
    flex: 1 1 0;
    min-width: 0;
  }

  .slide :global(.cap) {
    margin: 0.45em 0;
    padding: 0.3rem 0.55rem;
    border-left: 3px solid #d1d5db;
    color: #4b5563;
    font-size: 0.86em;
    line-height: 1.4;
  }

  .slide :global(.notes) {
    display: none;
  }

  .failure {
    max-width: 46rem;
    margin: auto;
    padding: 0.6rem 0.8rem;
    border-radius: 6px;
    font-size: 0.82rem;
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 12%, var(--panel));
  }
</style>
