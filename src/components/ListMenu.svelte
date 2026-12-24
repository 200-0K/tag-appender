<script lang="ts">
  import { app } from '../lib/app.svelte'
  import { deleteList, importLists, newGroup, newList, renameList } from '../lib/ask'
  import type { Place } from '../lib/menu'
  import Icon from './Icon.svelte'
  import Menu from './Menu.svelte'

  const { at, close }: { at: Place; close: () => void } = $props()
  const list = $derived(app.list)
</script>

<Menu {at} {close} width={280}>
  <div class="caption">Tag lists</div>
  {#each app.lists as { id, name } (id)}
    <button class="item" role="menuitemradio" aria-checked={id === list?.id} onclick={() => app.openList(id)}>
      <Icon name={id === list?.id ? 'check' : 'document'} />
      <span class="ellipsis">{name}</span>
    </button>
  {/each}
  <hr />
  <button class="item" role="menuitem" onclick={newList}><Icon name="plus" /> New tag list</button>
  <button class="item" role="menuitem" onclick={newGroup} disabled={!list}>
    <Icon name="plus" /> New group
  </button>
  <button class="item" role="menuitem" onclick={importLists}><Icon name="open" /> Import tag lists</button>
  {#if list}
    <button class="item" role="menuitem" onclick={() => renameList(list)}>
      <Icon name="edit" /> <span class="ellipsis">Rename {list.name}</span>
    </button>
    <button class="item" role="menuitem" onclick={() => deleteList(list)}>
      <Icon name="trash" /> <span class="ellipsis">Delete {list.name}</span>
    </button>
  {/if}
</Menu>
