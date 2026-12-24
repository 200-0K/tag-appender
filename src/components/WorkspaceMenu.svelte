<script lang="ts">
  import { app } from '../lib/app.svelte'
  import { deleteWorkspace, newWorkspace, renameWorkspace } from '../lib/ask'
  import type { Place } from '../lib/menu'
  import Item from './Item.svelte'
  import Menu from './Menu.svelte'

  const { at, close }: { at: Place; close: () => void } = $props()
  let folder = $state(app.workspace.folder ?? '')
</script>

<Menu {at} {close} width={340}>
  <div class="caption">Workspaces</div>
  <div class="many">
    {#each app.workspaces as { id, name } (id)}
      <Item icon="folder" chosen={id === app.workspace.id} onclick={() => app.openWorkspace(id)}>{name}</Item>
    {/each}
  </div>
  <Item icon="plus" onclick={newWorkspace}>New workspace</Item>
  <hr />
  <div class="caption ellipsis">{app.workspace.name}</div>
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
      placeholder="Paste the path of a folder"
      bind:value={folder}
      spellcheck="false"
    />
    <button
      class="button"
      type="button"
      onclick={() => {
        close()
        app.chooseFolder()
      }}
    >
      Browse
    </button>
  </form>
  <Item icon="refresh" key="F5" onclick={app.refresh}>Read the folder again</Item>
  <Item icon="edit" onclick={renameWorkspace}>Rename</Item>
  <Item icon="trash" disabled={app.workspaces.length < 2} onclick={deleteWorkspace}>Delete</Item>
</Menu>

<style>
  form {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 6px;
    padding: 2px 6px 6px;
  }
</style>
