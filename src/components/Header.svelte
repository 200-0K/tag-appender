<script lang="ts">
  import { app } from '../lib/app.svelte'
  import { below, type Place } from '../lib/menu'
  import Folder from './Folder.svelte'
  import Icon from './Icon.svelte'
  import Status from './Status.svelte'
  import WorkspaceMenu from './WorkspaceMenu.svelte'

  let menu = $state<Place | null>(null)
</script>

<!-- Also the title bar: the window is moved with it. Windows does that itself, unless a menu waits for a click. -->
<header data-tauri-drag-region="deep" class={{ 'moves-window': app.overlays === 0 }}>
  <div class="where" inert={app.dialog !== null}>
    <button
      class="text-button name"
      onclick={(e) => (menu = menu ? null : below(e.currentTarget))}
      title="Workspace and folder"
      aria-haspopup="menu"
      aria-expanded={menu !== null}
    >
      <Icon name="folder" />
      <b>{app.workspace.name}</b>
      <Icon name="down" size={13} />
    </button>
    <button
      class="path"
      onclick={app.chooseFolder}
      title="{app.workspace.folder ?? ''}&#10;Click to choose another folder"
    >
      <Folder path={app.workspace.folder ?? 'Choose a folder'} />
    </button>
  </div>

  <Status />

  <div class="tools" inert={app.dialog !== null}>
    <button
      class={['icon-button', { on: !app.grid }]}
      onclick={() => app.showGrid(false)}
      title="One file at a time (G)"
      aria-pressed={!app.grid}
    >
      <Icon name="single" />
    </button>
    <button
      class={['icon-button', { on: app.grid }]}
      onclick={() => app.showGrid(true)}
      title="Grid (G)"
      aria-pressed={app.grid}
    >
      <Icon name="grid" />
    </button>
    <span class="gap"></span>
    <button
      class="icon-button"
      onclick={() => (app.dialog = { kind: 'settings', page: 'general' })}
      title="Settings"
    >
      <Icon name="settings" />
    </button>
  </div>
</header>

{#if menu}<WorkspaceMenu at={menu} close={() => (menu = null)} />{/if}

<style>
  header {
    display: grid;
    /* The status stays in the middle of the window, whatever is beside it. */
    grid-template-columns: minmax(0, 1fr) auto minmax(max-content, 1fr);
    align-items: center;
    gap: 16px;
    border-bottom: 1px solid var(--line);
    background: var(--bg);
  }
  .where {
    display: flex;
    /* The name takes the room it needs, and the path what is left. If that is next to nothing, it moves out of sight. */
    flex-wrap: wrap;
    height: 32px;
    overflow: clip;
    padding-left: var(--left);
  }
  .name {
    min-width: 0;
  }
  .name b {
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text);
    font-size: 14px;
    font-weight: 600;
  }
  .path {
    flex: 1 1 90px;
    min-width: 0;
    max-width: max-content;
    height: 32px;
    padding: 0 6px;
    border-radius: var(--round);
    color: var(--mute);
  }
  .path:hover {
    color: var(--text);
  }
  .tools {
    display: flex;
    justify-content: flex-end;
    gap: 2px;
    padding-right: var(--right);
  }
  .gap {
    width: 10px;
  }
</style>
