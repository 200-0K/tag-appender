<script lang="ts">
  import type { Row } from '../lib/api'
  import { folderName } from '../lib/format'
  import Icon from './Icon.svelte'

  /** `elsewhere` also names the folder of a file that is not in the opened one, where nothing else does. */
  const { file, elsewhere = false }: { file: Row; elsewhere?: boolean } = $props()
  const folder = $derived(elsewhere && file.folder ? folderName(file.folder) : '')
</script>

{#if file.new}<span class="new" title="New"></span>{/if}
{#if file.bookmarked}<span title="Bookmarked"><Icon name="bookmarked" size={13} /></span>{/if}
{#if file.moved}
  <span title="Moved"><Icon name="moved" size={13} /></span>
{:else if folder}
  <span><Icon name="folder" size={13} /></span>
{/if}
{#if folder}<small class="ellipsis" dir="auto">{folder}</small>{/if}
{#if file.tagged}<span class="tagged" title="Tagged"><Icon name="check" size={14} weight={2.2} /></span>{/if}

<style>
  span {
    display: grid;
    flex: none;
    color: var(--mute);
  }
  small {
    min-width: 0;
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
