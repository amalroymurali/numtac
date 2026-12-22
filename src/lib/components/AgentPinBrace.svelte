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
  const WIDTH = 22
  const SPINE = 7
  const TOP_INSET = 5
  const ARM = 16
  const RADIUS = 11

  let brace = $derived.by(() => {
    const view = activeView
    if (!view || paneHeight < MIN_HEIGHT) return null
    const rawY =
      view.state === 'visible'
        ? (view.top + view.bottom) / 2 - paneTop
        : view.state === 'above'
          ? 0
          : paneHeight
    const kink = Math.min(paneHeight - 34, Math.max(34, rawY))
    const topEnd = TOP_INSET + RADIUS
    const bottomInset = paneHeight - TOP_INSET
    const path = [
      `M ${WIDTH} ${TOP_INSET}`,
      `C ${SPINE + 5} ${TOP_INSET}, ${SPINE} ${TOP_INSET + 4}, ${SPINE} ${topEnd}`,
      `L ${SPINE} ${kink - ARM}`,
      `C ${SPINE} ${kink - 4}, 2 ${kink - 2}, 0 ${kink}`,
      `C 2 ${kink + 2}, ${SPINE} ${kink + 4}, ${SPINE} ${kink + ARM}`,
      `L ${SPINE} ${bottomInset - RADIUS}`,
      `C ${SPINE} ${bottomInset - 4}, ${SPINE + 5} ${bottomInset}, ${WIDTH} ${bottomInset}`,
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
      <path class="halo" d={brace.path} />
      <path class="stroke" d={brace.path} />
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
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .brace .halo {
    stroke-width: 7.5;
    opacity: 0.24;
  }

  .brace .stroke {
    stroke-width: 2.6;
    opacity: 1;
    filter: drop-shadow(
      0 0 5px color-mix(in srgb, var(--accent) 70%, transparent)
    );
  }

  .direction {
    position: absolute;
    left: 0;
    width: 17px;
    height: 17px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    transform: translateY(-50%);
    border-radius: 999px;
    background: var(--accent);
    color: #fff;
    font-size: 0.56rem;
    font-weight: 700;
    line-height: 1;
    box-shadow:
      0 0 0 1.5px var(--panel),
      0 2px 6px rgb(0 0 0 / 35%);
  }
</style>
