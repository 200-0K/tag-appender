<script lang="ts">
  import { app } from '../lib/app.svelte'
  import Choice from './Choice.svelte'
  import Dialog from './Dialog.svelte'
  import Select from './Select.svelte'

  const PAGES = [
    ['general', 'General'],
    ['keys', 'Shortcuts'],
    ['about', 'About']
  ] as const
  let page = $state<(typeof PAGES)[number][0]>('general')

  const themes = [
    ['dark', 'Dark'],
    ['light', 'Light'],
    ['system', 'System']
  ] as const
  const clash = [
    [null, 'Ask every time'],
    ['keepBoth', 'Keep both'],
    ['replace', 'Replace', !app.boot.canReplace],
    ['skip', 'Do not move']
  ] as const
  const shared = [
    [null, 'Ask every time'],
    ['rename', 'Rename them'],
    ['share', 'Keep sharing tags']
  ] as const

  const keys: [string, [string, string][]][] = [
    [
      'Files',
      [
        ['← →', 'Previous and next, with Ctrl 5 at a time'],
        ['G', 'Switch between one file and the grid'],
        ['Ctrl+A, Esc', 'Select all or nothing in the grid'],
        ['L', 'Show or hide the file list'],
        ['F', 'Filter files'],
        ['B', 'Bookmark'],
        ['O', 'Open in its own app'],
        ['F5', 'Read the folder again']
      ]
    ],
    [
      'Tags',
      [
        ['Enter', 'Tag and go to the next file'],
        ['T', 'Find or add a tag'],
        ['Ctrl+Z', 'Undo the last change'],
        ['Ctrl+Shift+Del', 'Clear history']
      ]
    ],
    [
      'Save and export',
      [
        ['Ctrl+S', 'Save what you see as a new picture'],
        ['Ctrl+C', 'Copy the picture'],
        ['Ctrl+E', 'Export a part, some pages, another size or format'],
        ['Y', 'Show or hide the layers of a Photoshop file']
      ]
    ],
    [
      'Video and sound',
      [
        ['Space', 'Play or pause, like a click on the video'],
        ['Shift+← →', 'Back and forward 5 seconds'],
        ['R', 'Loop'],
        ['M', 'Sound on or off']
      ]
    ]
  ]
</script>

<Dialog title="Settings" wide submit={() => (app.dialog = null)}>
  <Choice label="Page" options={PAGES} value={page} choose={(chosen) => (page = chosen)} />
  <div class="page">
    {#if page === 'general'}
      <section>
        <span>Theme</span>
        <Choice
          label="Theme"
          options={themes}
          value={(app.settings.theme ?? 'dark') as (typeof themes)[number][0]}
          choose={(theme) => app.set('theme', theme)}
        />
      </section>
      <section>
        <label for="set-clash">A moved file has a name that is taken</label>
        <Select
          id="set-clash"
          options={clash}
          value={(app.settings.clash ?? null) as (typeof clash)[number][0]}
          choose={(answer) => app.set('clash', answer)}
        />
        <label for="set-shared">Several files share one tag file</label>
        <Select
          id="set-shared"
          options={shared}
          value={(app.settings.shared ?? null) as (typeof shared)[number][0]}
          choose={(answer) => app.set('shared', answer)}
        />
      </section>
      <section>
        <span>Auto tagging<small>Your own program that tags files</small></span>
        <button class="button" type="button" onclick={() => (app.dialog = { kind: 'autoTag' })}>
          {app.workspace.autoTag ? 'Change' : 'Set up'}
        </button>
        <span>History<small>Viewed and moved files, changes and bookmarks</small></span>
        <button class="button" type="button" onclick={() => (app.dialog = { kind: 'history' })}>Clear</button>
      </section>
    {:else if page === 'keys'}
      {#each keys as [title, some] (title)}
        <section class="keys">
          <h2>{title}</h2>
          {#each some as [key, what] (key)}<kbd>{key}</kbd><span>{what}</span>{/each}
        </section>
      {/each}
    {:else}
      <section>
        <span>
          Tag Appender {app.boot.version}
          {#if app.update}<small>Version {app.update.version} is available.</small>
          {:else if !app.boot.updates}<small>This build does not update itself.</small>{/if}
          {#if app.updateAnswer}<small role="status">{app.updateAnswer}</small>{/if}
        </span>
        {#if app.update?.progress != null}
          <progress value={app.update.progress} aria-label="Download"></progress>
        {:else if app.update}
          <button class="button primary" type="button" onclick={app.installUpdate}>
            {app.update.installs ? 'Update and restart' : 'Open the download page'}
          </button>
        {:else}
          <button class="button" type="button" disabled={!app.boot.updates} onclick={app.checkUpdate}>
            Check for updates
          </button>
        {/if}
      </section>
      <section>
        <span class="path">
          Tag lists, settings and history are kept in<small>{app.boot.dataFile}</small>
        </span>
      </section>
    {/if}
  </div>

  {#snippet buttons()}
    <button class="button" type="submit">Close</button>
  {/snippet}
</Dialog>

<style>
  .page {
    /* The same for every page, so that nothing moves when one goes to another. */
    height: min(370px, 100vh - 2 * var(--bar) - 176px);
    overflow: auto;
  }
  section {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 200px;
    align-items: center;
    gap: 10px 16px;
    padding: 14px 0;
    border-bottom: 1px solid var(--line);
  }
  section:first-child {
    padding-top: 2px;
  }
  section:last-child {
    border: 0;
  }
  .keys {
    grid-template-columns: 110px 1fr;
    gap: 6px 16px;
  }
  h2 {
    grid-column: 1 / -1;
    color: var(--mute);
    font-size: 12px;
    font-weight: 400;
  }
  small {
    display: block;
    color: var(--mute);
    font-size: 12px;
  }
  .path {
    grid-column: 1 / -1;
    overflow-wrap: anywhere;
    user-select: text;
  }
  kbd {
    font: inherit;
    color: var(--mute);
  }
  progress {
    width: 100%;
  }
</style>
