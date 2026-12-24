<script lang="ts">
  import { api } from '../lib/api'
  import { app } from '../lib/app.svelte'
  import { number } from '../lib/format'
  import { below, type Place } from '../lib/menu'
  import Icon from './Icon.svelte'
  import WorkspaceMenu from './WorkspaceMenu.svelte'

  let menu = $state<Place | null>(null)

  const total = $derived(app.library.total)
  const left = $derived(total - app.library.tagged)
</script>

<!-- Also the title bar: the window is moved with it. Windows does that itself, unless a menu waits for a click. -->
<header data-tauri-drag-region="deep" class={{ 'moves-window': app.overlays === 0 }}>
  <div class="where" inert={app.dialog !== null}>
    <button
      class="text-button name"
      onclick={(e) => (menu = menu ? null : below(e))}
      title="Workspace and folder"
      aria-haspopup="menu"
      aria-expanded={menu !== null}
    >
      <Icon name="folder" />
      <b>{app.workspace.name}</b>
      <Icon name="down" size={13} />
    </button>
    <button
      class="path ellipsis"
      onclick={app.chooseFolder}
      title="{app.workspace.folder ?? ''}&#10;Click to choose another folder"
    >
      {app.workspace.folder ?? 'Choose a folder'}
    </button>
  </div>

  <div class="progress numbers" aria-live="polite" inert={app.dialog !== null}>
    {#if app.job}
      <span class="ellipsis job">{app.job.label}</span>
      <div class="bar">
        <i class="busy" style:width="{(app.job.done / Math.max(1, app.job.total)) * 100}%"></i>
      </div>
      <span class="mute">
        {app.job.percent ? `${app.job.done}%` : `${number(app.job.done)} of ${number(app.job.total)}`}
      </span>
      <button class="text-button" onclick={api.cancel}>Cancel</button>
    {:else if total > 0}
      <span>{number(app.library.tagged)} of {number(total)} tagged</span>
      <div class="bar"><i style:width="{(app.library.tagged / total) * 100}%"></i></div>
      <span class="mute">
        {app.library.scanning ? 'Still reading the folder' : left ? `${number(left)} left` : 'All done'}
      </span>
    {:else if app.library.scanning}
      <span class="mute">Reading the folder</span>
    {/if}
  </div>

  <div class="tools" inert={app.dialog !== null}>
    <button
      class="icon-button"
      onclick={app.undo}
      disabled={!app.undoable || app.job !== null}
      title={app.undoable ? `Undo: ${app.undoable} (Ctrl+Z)` : 'Nothing to undo'}
    >
      <Icon name="back" />
    </button>
    <span class="gap"></span>
    {#if app.update}
      <button class="text-button" onclick={() => (app.dialog = { kind: 'settings' })}>
        Update to {app.update.version}
      </button>
    {/if}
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
    <button class="icon-button" onclick={() => (app.dialog = { kind: 'settings' })} title="Settings">
      <Icon name="settings" />
    </button>
  </div>
</header>

{#if menu}<WorkspaceMenu at={menu} close={() => (menu = null)} />{/if}

<style>
  header {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(max-content, 1fr);
    align-items: center;
    gap: 16px;
    padding: 0 var(--right) 0 var(--left);
    border-bottom: 1px solid var(--line);
    background: var(--bg);
  }
  .where {
    display: grid;
    /* The name takes the room it needs, and the path what is left. */
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    min-width: 0;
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
    justify-self: start;
    max-width: 100%;
    height: 32px;
    padding: 0 6px;
    border-radius: 6px;
    color: var(--mute);
    direction: ltr;
  }
  .path:hover {
    color: var(--text);
  }
  .progress {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 32px;
    white-space: nowrap;
  }
  .job {
    max-width: 260px;
  }
  .bar {
    width: clamp(64px, 14vw, 200px);
    height: 4px;
    overflow: hidden;
    border-radius: 2px;
    background: var(--raise);
  }
  .bar i {
    display: block;
    height: 100%;
    background: var(--green);
  }
  .bar .busy {
    background: var(--blue);
  }
  .tools {
    display: flex;
    justify-content: flex-end;
    gap: 2px;
  }
  .gap {
    width: 10px;
  }
</style>
