<script lang="ts">
  import { onMount } from 'svelte'
  import { agentPin } from '../agentPin.svelte'

  let { pinKey = null }: { pinKey?: string | null } = $props()
  let host = $state<HTMLDivElement>()
  let paneTop = $state(0)
  let paneHeight = $state(0)

  let activeView = $derived(
    pinKey && agentPin.view?.key === pinKey ? agentPin.view : null,
  )

  function measure(): void {
    if (!host) return
    const rect = host.getBoundingClientRect()
    paneTop = rect.top
    paneHeight = rect.height
  }

  onMount(() => {
    measure()
    const observer = new ResizeObserver(measure)
    if (host) observer.observe(host)
    window.addEventListener('resize', measure)
    return () => {
      observer.disconnect()
      window.removeEventListener('resize', measure)
    }
  })

  $effect(() => {
    void activeView
    measure()
  })

  const MIN_HEIGHT = 70
  const WIDTH = 14
  const SPINE = 4
  const TOP_INSET = 3
  const ARM = 10
  const RADIUS = 8

  let brace = $derived.by(() => {
    const view = activeView
    if (!view || paneHeight < MIN_HEIGHT) return null
    const rawY =
      view.state === 'visible'
        ? (view.top + view.bottom) / 2 - paneTop
        : view.state === 'above'
          ? 0
          : paneHeight
    const kink = Math.min(paneHeight - 28, Math.max(28, rawY))
    const topEnd = TOP_INSET + RADIUS
    const bottomInset = paneHeight - TOP_INSET
    const path = [
      `M ${WIDTH} ${TOP_INSET}`,
      `C ${SPINE + 4} ${TOP_INSET}, ${SPINE} ${TOP_INSET + 3}, ${SPINE} ${topEnd}`,
      `L ${SPINE} ${kink - ARM}`,
      `C ${SPINE} ${kink - 3}, 1 ${kink - 2}, 0 ${kink}`,
      `C 1 ${kink + 2}, ${SPINE} ${kink + 3}, ${SPINE} ${kink + ARM}`,
      `L ${SPINE} ${bottomInset - RADIUS}`,
      `C ${SPINE} ${bottomInset - 3}, ${SPINE + 4} ${bottomInset}, ${WIDTH} ${bottomInset}`,
    ].join(' ')
    const arrow =
      view.state === 'above' ? '▲' : view.state === 'below' ? '▼' : ''
    return { path, kink, arrow }
  })
</script>

<div
  class="brace-layer"
  bind:this={host}
  data-pin-state={activeView?.state ?? 'none'}
  aria-hidden="true"
>
  {#if brace}
    <svg
      class="brace"
      width={WIDTH}
      height={paneHeight}
      viewBox="0 0 {WIDTH} {paneHeight}"
      preserveAspectRatio="none"
    >
      <path d={brace.path} />
    </svg>
    {#if brace.arrow}
      <span class="direction" style="top: {brace.kink}px">{brace.arrow}</span>
    {/if}
  {/if}
</div>

<style>
  .brace-layer {
    position: absolute;
    inset: 0;
    z-index: 6;
    overflow: hidden;
    pointer-events: none;
  }

  .brace {
    position: absolute;
    top: 0;
    left: 0;
    display: block;
    overflow: visible;
  }

  .brace path {
    fill: none;
    stroke: var(--accent);
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
    opacity: 0.88;
    filter: drop-shadow(
      0 0 4px color-mix(in srgb, var(--accent) 45%, transparent)
    );
  }

  .direction {
    position: absolute;
    left: 0;
    transform: translateY(-50%);
    font-size: 0.45rem;
    line-height: 1;
    color: var(--accent);
  }
</style>
