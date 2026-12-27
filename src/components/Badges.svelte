<script lang="ts">
  import type { Row } from '../lib/api'
  import { folderName } from '../lib/format'
  import Icon from './Icon.svelte'

  /** `to` also says where a moved file is, for places that do not show its folder. */
  const { file, to = false }: { file: Row; to?: boolean } = $props()
</script>

{#if file.new}<span class="new" title="New"></span>{/if}
{#if file.bookmarked}<span title="Bookmarked"><Icon name="bookmarked" size={13} /></span>{/if}
{#if file.moved}
  <span title="Moved"><Icon name="moved" size={13} /></span>
  {#if to}<small class="ellipsis" dir="auto">{folderName(file.folder)}</small>{/if}
{/if}
{#if file.tagged}<span class="tagged" title="Tagged"><Icon name="check" size={14} weight={2.2} /></span>{/if}

<style>
  span {
    display: grid;
    color: var(--mute);
  }
  small {
    flex: none;
    max-width: 45%;
    font-size: 11px;
  }
  .new {
    align-self: center;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--blue);
  }
  .tagged {
    color: var(--green);
  }
</style>
