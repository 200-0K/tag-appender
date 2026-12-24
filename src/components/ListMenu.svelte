<script lang="ts">
  import { app } from '../lib/app.svelte'
  import { deleteList, importLists, newGroup, newList, renameList } from '../lib/ask'
  import type { Place } from '../lib/menu'
  import Item from './Item.svelte'
  import Menu from './Menu.svelte'

  const { at, close }: { at: Place; close: () => void } = $props()
  const list = $derived(app.list)
</script>

<Menu {at} {close}>
  <div class="caption">Tag lists</div>
  <div class="many">
    {#each app.lists as { id, name } (id)}
      <Item icon="tags" chosen={id === list?.id} onclick={() => app.openList(id)}>{name}</Item>
    {/each}
  </div>
  <Item icon="plus" onclick={newList}>New tag list</Item>
  <Item icon="import" onclick={importLists}>Import tag lists</Item>
  {#if !list}
    <Item icon="text" onclick={() => (app.dialog = { kind: 'listText' })}>Write tags as text</Item>
  {:else}
    <hr />
    <div class="caption ellipsis">{list.name}</div>
    <Item icon="plus" onclick={newGroup}>New group</Item>
    <Item icon="edit" onclick={() => renameList(list)}>Rename</Item>
    <Item icon="text" onclick={() => (app.dialog = { kind: 'listText' })}>Edit as text</Item>
    <Item icon="duplicate" onclick={() => app.duplicateList(list)}>Duplicate</Item>
    <Item icon="trash" onclick={() => deleteList(list)}>Delete</Item>
  {/if}
</Menu>
