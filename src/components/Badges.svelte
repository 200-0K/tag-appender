<script lang="ts">
  import type { Row } from '../lib/api'
  import Icon from './Icon.svelte'

  const { file }: { file: Row } = $props()
</script>

{#if file.bookmarked}<span title="Bookmarked"><Icon name="bookmarked" size={13} /></span>{/if}
{#if file.moved}<span title="Moved"><Icon name="moved" size={13} /></span>{/if}
{#if file.tagged}<span class="tagged" title="Tagged"><Icon name="check" size={14} weight={2.2} /></span>{/if}

<style>
  span {
    display: grid;
    color: var(--mute);
  }
  .tagged {
    color: var(--green);
  }
</style>
