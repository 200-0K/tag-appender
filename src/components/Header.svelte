<script lang="ts">
  import { app } from '../lib/app.svelte'
  import { api } from '../lib/api'
  import { number } from '../lib/format'
  import Icon from './Icon.svelte'
  import Menu from './Menu.svelte'

  let menu = $state<{ x: number; y: number } | null>(null)
  let typed = $state('')

  const total = $derived(app.library.total)
  const left = $derived(total - app.library.tagged)
  const close = () => (menu = null)

  function openMenu(e: MouseEvent) {
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect()
    typed = app.workspace.folder ?? ''
    menu = menu ? null : { x: box.left, y: box.bottom + 4 }
  }

  function run(action: () => unknown) {
    close()
    action()
  }

  const rename = (name: string) => app.change({ name })
</script>

<header>
  <div class="where">
    <button class="text-button name" onclick={openMenu} title="Workspace and folder" aria-haspopup="menu">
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

  <div class="progress numbers" aria-live="polite">
    {#if app.job}
      <span class="ellipsis job">{app.job.label}</span>
      <div class="bar">
        <i class="busy" style:width="{(app.job.done / Math.max(1, app.job.total)) * 100}%"></i>
      </div>
      <span class="mute">{number(app.job.done)} of {number(app.job.total)}</span>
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

  <div class="tools">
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

<Menu at={menu} {close} width={340}>
  <div class="caption">Workspaces</div>
  {#each app.workspaces as w (w.id)}
    <button
      class="item"
      role="menuitemradio"
      aria-checked={w.id === app.workspace.id}
      onclick={() => run(() => app.openWorkspace(w.id))}
    >
      <Icon name={w.id === app.workspace.id ? 'check' : 'folder'} />
      <span class="ellipsis">{w.name}</span>
    </button>
  {/each}
  <hr />
  <button
    class="item"
    role="menuitem"
    onclick={() =>
      run(
        () =>
          (app.dialog = {
            kind: 'name',
            title: 'New workspace',
            value: '',
            button: 'Create',
            done: app.addWorkspace
          })
      )}
  >
    <Icon name="plus" /> New workspace
  </button>
  <button
    class="item"
    role="menuitem"
    onclick={() =>
      run(
        () =>
          (app.dialog = {
            kind: 'name',
            title: 'Rename workspace',
            value: app.workspace.name,
            button: 'Rename',
            done: rename
          })
      )}
  >
    <Icon name="edit" /> Rename {app.workspace.name}
  </button>
  <button
    class="item"
    role="menuitem"
    disabled={app.workspaces.length < 2}
    onclick={() =>
      run(
        () =>
          (app.dialog = {
            kind: 'confirm',
            title: `Delete the workspace ${app.workspace.name}?`,
            text: 'Its folder and files are not touched.',
            button: 'Delete',
            done: app.deleteWorkspace
          })
      )}
  >
    <Icon name="trash" /> Delete {app.workspace.name}
  </button>
  <hr />
  <div class="caption">Folder</div>
  <form
    onsubmit={(e) => {
      e.preventDefault()
      run(() => app.change({ folder: typed.trim() || null, current: null }))
    }}
  >
    <input
      type="text"
      aria-label="Folder path"
      placeholder="Paste a path"
      bind:value={typed}
      spellcheck="false"
    />
    <button class="button" type="button" onclick={() => run(app.chooseFolder)}>Browse</button>
  </form>
  <button class="item" role="menuitem" onclick={() => run(app.refresh)}>
    <Icon name="reset" /> Read the folder again <kbd>F5</kbd>
  </button>
</Menu>

<style>
  header {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    gap: 16px;
    padding: 0 12px 0 6px;
    border-bottom: 1px solid var(--line);
  }
  .where {
    display: flex;
    align-items: center;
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
    min-width: 0;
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
    width: 200px;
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
