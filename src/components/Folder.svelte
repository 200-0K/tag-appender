<!-- A folder. Where there is no room for all of it, its own name stays, and those above it are shortened. -->
<script lang="ts">
  import { folderParts } from '../lib/format'

  const { path }: { path: string } = $props()
  const [above, own] = $derived(folderParts(path))
</script>

<!-- Each name by itself, so that the order stays the same whatever way it is written. -->
{#snippet names(parts: string[])}
  {#each parts as part, i (i)}{#if i % 2}{part}{:else}<bdi>{part}</bdi>{/if}{/each}
{/snippet}

<span class="folder" dir="ltr">
  <span class="ellipsis above">{@render names(above)}</span>
  <span class="ellipsis own">{@render names(own)}</span>
</span>

<style>
  .folder {
    display: flex;
    min-width: 0;
  }
  .above {
    flex: 0 1 auto;
    min-width: 0;
  }
  .own {
    flex: none;
    max-width: 100%;
  }
</style>
