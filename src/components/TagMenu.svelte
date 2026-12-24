<script lang="ts">
  import type { Tag } from '../lib/api'
  import { app } from '../lib/app.svelte'
  import { renameInFiles, renameTag } from '../lib/ask'
  import type { Place } from '../lib/menu'
  import Icon from './Icon.svelte'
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

<Menu {at} {close} width={260}>
  <div class="caption ellipsis">{name}</div>
  {#if tag}
    <button class="item" role="menuitem" onclick={() => app.lock([tag], !tag.locked)}>
      <Icon name={tag.locked ? 'unlock' : 'lock'} />
      {tag.locked ? 'Unlock' : 'Lock'}
    </button>
    <button class="item" role="menuitem" onclick={() => renameTag(tag)}>
      <Icon name="edit" /> Rename in the list
    </button>
    <button class="item" role="menuitem" onclick={() => app.deleteTags([tag])}>
      <Icon name="trash" /> Delete from the list
    </button>
  {:else}
    <button class="item" role="menuitem" onclick={() => app.addTags([name], null)}>
      <Icon name="plus" /> Add to the list
    </button>
  {/if}
  <hr />
  <div class="caption">In the files of this folder</div>
  <button class="item" role="menuitem" onclick={() => app.setFilter({ tag: name })}>
    <Icon name="filter" /> Show files with this tag
  </button>
  <button class="item" role="menuitem" onclick={() => renameInFiles(name)}>
    <Icon name="edit" /> Rename in all files
  </button>
  <button class="item" role="menuitem" onclick={() => app.changeTagInFiles(name, null)}>
    <Icon name="trash" /> Remove from all files
  </button>
</Menu>
