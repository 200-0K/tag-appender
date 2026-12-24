<script lang="ts">
  import type { Tag } from '../lib/api'
  import { app } from '../lib/app.svelte'
  import { renameInFiles, renameTag } from '../lib/ask'
  import type { Place } from '../lib/menu'
  import Item from './Item.svelte'
  import Menu from './Menu.svelte'

  interface Props {
    at: Place
    name: string
    /** Missing for tags outside the list. */
    tag: Tag | null
    close: () => void
  }
  const { at, name, tag, close }: Props = $props()
</script>

<Menu {at} {close}>
  <div class="caption ellipsis">{name}</div>
  {#if tag}
    <Item icon={tag.locked ? 'unlock' : 'lock'} onclick={() => app.lock([tag], !tag.locked)}>
      {tag.locked ? 'Unlock' : 'Lock'}
    </Item>
    <Item icon="edit" onclick={() => renameTag(tag)}>Rename in the list</Item>
    <Item icon="trash" onclick={() => app.deleteTags([tag])}>Delete from the list</Item>
  {:else}
    <Item icon="plus" onclick={() => app.addTags([name], null)}>Add to the list</Item>
  {/if}
  <hr />
  <div class="caption">In the files of this folder</div>
  <Item icon="filter" onclick={() => app.setFilter({ tag: name })}>Show files with this tag</Item>
  <Item icon="edit" onclick={() => renameInFiles(name)}>Rename in all files</Item>
  <Item icon="trash" onclick={() => app.changeTagInFiles(name, null)}>Remove from all files</Item>
</Menu>
