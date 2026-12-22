<script lang="ts">
  import {
    buildOutlineWithFigures,
    parentKeys,
    parseFigures,
    parseHeadings,
    type OutlineNode,
  } from '../outline'

  let {
    text,
    activeOffset = 0,
    onpick,
    onclose,
  }: {
    text: string
    /** Cursor offset, used to highlight the section being edited. */
    activeOffset?: number
    onpick: (offset: number) => void
    onclose?: () => void
  } = $props()

  let nodes = $derived(buildOutlineWithFigures(parseHeadings(text), parseFigures(text)))
  let collapsed = $state<Set<string>>(new Set())

  function flatten(list: OutlineNode[]): OutlineNode[] {
    const out: OutlineNode[] = []
    for (const node of list) {
      out.push(node)
      out.push(...flatten(node.children))
    }
    return out
  }

  let total = $derived(flatten(nodes).length)
  let allParents = $derived(parentKeys(nodes))
  let allCollapsed = $derived(
    allParents.length > 0 && allParents.every((key) => collapsed.has(key)),
  )
  let activeKey = $derived.by(() => {
    let active: string | null = null
    for (const node of flatten(nodes)) {
      if (node.offset <= activeOffset) active = node.key
    }
    return active
  })

  function toggle(key: string): void {
    const next = new Set(collapsed)
    if (next.has(key)) next.delete(key)
    else next.add(key)
    collapsed = next
  }

  function toggleAll(): void {
    collapsed = allCollapsed ? new Set() : new Set(allParents)
  }
</script>

{#snippet row(node: OutlineNode, depth: number)}
  <li>
    <div class="row" style="padding-left: {depth * 0.7}rem">
      {#if node.children.length > 0}
        <button
          type="button"
          class="twisty"
          aria-expanded={!collapsed.has(node.key)}
          aria-label={collapsed.has(node.key) ? 'Expand section' : 'Collapse section'}
          title={collapsed.has(node.key) ? 'Expand' : 'Collapse'}
          onclick={() => toggle(node.key)}
        >{collapsed.has(node.key) ? '▸' : '▾'}</button>
      {:else}
        <span class="twisty placeholder" aria-hidden="true"></span>
      {/if}
      <button
        type="button"
        class="label"
        class:active={activeKey === node.key}
        class:figure={node.kind !== 'heading'}
        aria-current={activeKey === node.key ? 'location' : undefined}
        title={node.kind === 'heading'
          ? node.text
          : `${node.kind === 'plot' ? 'Plot' : 'Image'} — ${node.text} (${node.source ?? ''})`}
        onclick={() => onpick(node.offset)}
      >
        {#if node.kind === 'heading'}
          <span class="level">H{node.level}</span>
        {:else}
          <span class="figure-glyph" aria-hidden="true">{node.kind === 'plot' ? '▣' : '▧'}</span>
        {/if}
        <span class="text">{node.text}</span>
      </button>
    </div>
    {#if node.children.length > 0 && !collapsed.has(node.key)}
      <ul class="outline-list">
        {#each node.children as child (child.key)}
          {@render row(child, depth + 1)}
        {/each}
      </ul>
    {/if}
  </li>
{/snippet}

<div class="outline">
  <header class="outline-head">
    <span class="title">Outline</span>
    <span class="count">{total}</span>
    <span class="spacer"></span>
    {#if allParents.length > 0}
      <button
        type="button"
        class="collapse-all"
        title={allCollapsed ? 'Expand every section' : 'Collapse every section'}
        onclick={toggleAll}
      >{allCollapsed ? 'Expand all' : 'Collapse all'}</button>
    {/if}
    {#if onclose}
      <button
        type="button"
        class="close"
        aria-label="Close the outline"
        title="Close the outline"
        onclick={onclose}
      >×</button>
    {/if}
  </header>

  {#if total === 0}
    <p class="empty">
      No headings or figures yet.<br />
      Start a line with <code>#</code> or insert a plot.
    </p>
  {:else}
    <nav class="outline-scroll" aria-label="Document outline">
      <ul class="outline-list">
        {#each nodes as node (node.key)}
          {@render row(node, 0)}
        {/each}
      </ul>
    </nav>
  {/if}
</div>

<style>
  .outline {
    height: 100%;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background-color: var(--outline-bg, var(--panel));
    background-image: var(--outline-bg-image, none);
    background-repeat: repeat;
    color: var(--outline-text, var(--text));
    -webkit-backdrop-filter: var(--outline-backdrop, none);
    backdrop-filter: var(--outline-backdrop, none);
    box-shadow: var(--outline-shadow, none);
  }

  .outline-head {
    display: flex;
    align-items: center;
    gap: 0.3rem;
    padding: 0.3rem 0.45rem;
    border-bottom: 1px solid var(--outline-border, var(--border));
    background: var(--outline-head-bg, var(--panel-alt));
    flex: none;
  }

  .title {
    font-size: 0.68rem;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--outline-muted, var(--muted));
  }

  .count {
    font-size: 0.6rem;
    color: var(--outline-muted, var(--muted));
    border: 1px solid var(--outline-border-strong, var(--border-strong));
    border-radius: 999px;
    padding: 0 0.35rem;
    font-variant-numeric: tabular-nums;
  }

  .spacer {
    flex: 1;
  }

  .collapse-all,
  .close {
    font: inherit;
    font-size: 0.62rem;
    color: var(--outline-text, var(--text));
    background: none;
    border: 1px solid var(--outline-border-strong, var(--border-strong));
    border-radius: 4px;
    padding: 0.08rem 0.35rem;
    cursor: pointer;
  }

  .collapse-all:hover,
  .close:hover {
    background: var(--outline-hover, var(--hover));
  }

  .close {
    font-size: 0.82rem;
    line-height: 1;
    padding: 0.02rem 0.3rem;
  }

  .outline-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0.25rem 0.2rem 0.5rem;
  }

  .outline-scroll::-webkit-scrollbar {
    width: 12px;
    height: 12px;
  }

  .outline-scroll::-webkit-scrollbar-track {
    background: transparent;
  }

  .outline-scroll::-webkit-scrollbar-thumb {
    background-color: color-mix(
      in srgb,
      var(--outline-muted, var(--muted)) 55%,
      transparent
    );
    border: 3px solid transparent;
    border-radius: 999px;
    background-clip: padding-box;
  }

  .outline-scroll::-webkit-scrollbar-thumb:hover {
    background-color: var(--outline-accent, var(--accent));
    background-clip: padding-box;
  }

  .outline-scroll::-webkit-scrollbar-corner {
    background: transparent;
  }

  .outline-list {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 0.1rem;
    min-width: 0;
  }

  .twisty {
    flex: none;
    width: 1.05rem;
    height: 1.35rem;
    display: grid;
    place-items: center;
    padding: 0;
    font: inherit;
    font-size: 0.68rem;
    color: var(--outline-muted, var(--muted));
    background: none;
    border: none;
    border-radius: 3px;
    cursor: pointer;
  }

  .twisty:hover {
    background: var(--outline-hover, var(--hover));
    color: var(--outline-text, var(--text));
  }

  .twisty.placeholder {
    cursor: default;
  }

  .label {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 0.3rem;
    overflow: hidden;
    padding: 0.12rem 0.25rem;
    font: inherit;
    font-size: 0.7rem;
    color: var(--outline-text, var(--text));
    text-align: left;
    background: none;
    border: 1px solid transparent;
    border-radius: 4px;
    cursor: pointer;
  }

  .label:hover {
    background: var(--outline-hover, var(--hover));
  }

  .label.active {
    background: var(--outline-selected, var(--selected));
    border-color: var(--outline-border-strong, var(--border-strong));
  }

  .level {
    flex: none;
    font-family: var(--mono);
    font-size: 0.58rem;
    color: var(--outline-muted, var(--muted));
  }

  .label.figure {
    color: var(--outline-muted, var(--muted));
    font-style: italic;
  }

  .label.figure.active {
    color: var(--outline-text, var(--text));
    font-style: normal;
  }

  .figure-glyph {
    flex: none;
    font-size: 0.7rem;
    line-height: 1;
    color: var(--outline-accent, var(--accent));
    background: var(--outline-hover, var(--hover));
    border-radius: 4px;
    padding: 0.1rem 0.22rem;
  }

  .text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .empty {
    margin: 0;
    padding: 0.8rem 0.6rem;
    font-size: 0.7rem;
    line-height: 1.5;
    color: var(--outline-muted, var(--muted));
  }

  .empty code {
    font-family: var(--mono);
    font-size: 0.9em;
  }
</style>
