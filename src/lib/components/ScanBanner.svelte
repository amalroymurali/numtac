<script lang="ts">
  import { billboard } from '../billboard.svelte'

  let clock = $state(Date.now())
  $effect(() => {
    if (!billboard.checking) return
    clock = Date.now()
    const timer = setInterval(() => {
      clock = Date.now()
    }, 250)
    return () => clearInterval(timer)
  })

  let elapsed = $derived(
    billboard.checking
      ? Math.max(0, Math.floor((clock - billboard.scanStartedAt) / 1000))
      : 0,
  )
</script>

{#if billboard.checking}
  <div class="banner scan" role="status" aria-live="polite" data-scan-banner>
    <span class="scan-dot" aria-hidden="true"></span>
    <span>
      Scanning <code>code/</code> for conflicts with “{billboard.checking}” — {elapsed}s.
      This is a read-only OpenCode review; the proposal is created when it finishes.
    </span>
  </div>
{/if}

<style>
  .banner.scan {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    flex: none;
    padding: 0.42rem 0.85rem;
    font-size: 0.76rem;
    border-bottom: 1px solid color-mix(in srgb, var(--accent) 32%, var(--border));
    background: color-mix(in srgb, var(--accent) 11%, var(--panel));
    color: var(--text);
  }

  .banner.scan code {
    font-family: var(--mono);
    font-size: 0.72rem;
    background: color-mix(in srgb, var(--accent) 13%, transparent);
    padding: 0.05rem 0.25rem;
    border-radius: 4px;
  }

  .scan-dot {
    width: 8px;
    height: 8px;
    flex: none;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 22%, transparent);
    animation: scan-pulse 1s ease-in-out infinite;
  }

  @keyframes scan-pulse {
    0%,
    100% {
      opacity: 0.35;
      transform: scale(0.85);
    }
    50% {
      opacity: 1;
      transform: scale(1.15);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .scan-dot {
      animation: none;
    }
  }
</style>
