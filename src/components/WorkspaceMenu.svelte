<script lang="ts">
  import { app } from '../lib/app.svelte'
  import { deleteWorkspace, newWorkspace, renameWorkspace } from '../lib/ask'
  import type { Place } from '../lib/menu'
  import Icon from './Icon.svelte'
  import Menu from './Menu.svelte'

  const { at, close }: { at: Place; close: () => void } = $props()
  let folder = $state(app.workspace.folder ?? '')
</script>

<Menu {at} {close} width={340}>
  <div class="caption">Workspaces</div>
  {#each app.workspaces as { id, name } (id)}
    {const active = $derived(id === app.workspace.id)}
    <button class="item" role="menuitemradio" aria-checked={active} onclick={() => app.openWorkspace(id)}>
      <Icon name={active ? 'check' : 'folder'} />
      <span class="ellipsis">{name}</span>
    </button>
  {/each}
  <hr />
  <button class="item" role="menuitem" onclick={newWorkspace}><Icon name="plus" /> New workspace</button>
  <button class="item" role="menuitem" onclick={renameWorkspace}>
    <Icon name="edit" /> <span class="ellipsis">Rename {app.workspace.name}</span>
  </button>
  <button class="item" role="menuitem" disabled={app.workspaces.length < 2} onclick={deleteWorkspace}>
    <Icon name="trash" /> <span class="ellipsis">Delete {app.workspace.name}</span>
  </button>
  <hr />
  <div class="caption">Folder</div>
  <form
    onsubmit={(e) => {
      e.preventDefault()
      app.change({ folder: folder.trim() || null })
      close()
    }}
  >
    <input
      type="text"
      aria-label="Folder path"
      placeholder="Paste a path"
      bind:value={folder}
      spellcheck="false"
    />
    <button class="button item" type="button" onclick={app.chooseFolder}>Browse</button>
  </form>
  <button class="item" role="menuitem" onclick={app.refresh}>
    <Icon name="reset" /> Read the folder again <kbd>F5</kbd>
  </button>
</Menu>

<style>
  form {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 6px;
    padding: 2px 6px 6px;
  }
  kbd {
    margin-left: auto;
    color: var(--mute);
    font: inherit;
  }
</style>
