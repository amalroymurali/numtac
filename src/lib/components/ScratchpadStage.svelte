<script lang="ts">
  import type { ChapterEntry } from '../api'
  import ProseStage from './ProseStage.svelte'

  let { chapter }: { chapter: ChapterEntry } = $props()
</script>

<ProseStage {chapter} stage="scratchpad" />
