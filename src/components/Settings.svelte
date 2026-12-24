<script lang="ts">
  import { app } from '../lib/app.svelte'
  import Dialog from './Dialog.svelte'

  /** What came of looking for a new version, or of getting it. */
  let answer = $state('')

  const choices = {
    theme: [
      ['dark', 'Dark'],
      ['light', 'Light'],
      ['system', 'Same as the system']
    ],
    clash: [
      [null, 'Ask every time'],
      ['keepBoth', 'Keep both'],
      ['replace', 'Replace'],
      ['skip', 'Do not move']
    ],
    shared: [
      [null, 'Ask every time'],
      ['rename', 'Rename them'],
      ['share', 'Keep sharing tags']
    ]
  } as const

  const keys = [
    ['← →', 'Previous and next, with Ctrl 5 at a time'],
    ['Enter', 'Tag and go to the next file'],
    ['Ctrl+Z', 'Undo the last change'],
    ['Ctrl+S', 'Save what you see as a new picture'],
    ['Ctrl+C', 'Copy the picture'],
    ['Ctrl+E', 'Export: a part, some pages, another size or format'],
    ['Space', 'Play or pause, like a click on the video'],
    ['Shift+← →', 'Back and forward 5 seconds'],
    ['R, M', 'Loop, sound on or off'],
    ['G', 'Switch between one file and the grid'],
    ['L', 'Show or hide the file list'],
    ['Y', 'Show or hide the layers of a Photoshop file'],
    ['T, F', 'Find a tag, filter files'],
    ['B', 'Bookmark'],
    ['O', 'Open in its own app'],
    ['Ctrl+A, Esc', 'Select all, select nothing (grid)'],
    ['F5', 'Read the folder again'],
    ['Ctrl+Shift+Del', 'Clear history']
  ]
</script>

{#snippet setting(key: keyof typeof choices, label: string, usual: string | null)}
  <label for="set-{key}">{label}</label>
  <select
    id="set-{key}"
    value={app.settings[key] ?? usual}
    onchange={(e) => app.set(key, choices[key][e.currentTarget.selectedIndex]![0])}
  >
    {#each choices[key] as [value, name] (name)}
      <option {value} disabled={value === 'replace' && !app.boot.canReplace}>{name}</option>
    {/each}
  </select>
{/snippet}

<Dialog title="Settings" width={560} submit={() => (app.dialog = null)}>
  <section>
    {@render setting('theme', 'Theme', 'dark')}
    {@render setting('clash', 'A moved file has a name that is taken', null)}
    {@render setting('shared', 'Several files share one tag file', null)}
    <span>Auto tagging program</span>
    <button class="button" type="button" onclick={() => (app.dialog = { kind: 'autoTag' })}>
      {app.workspace.autoTag ? 'Change' : 'Set up'}
    </button>
    <span>History of viewed files, moves and changes</span>
    <button class="button" type="button" onclick={() => (app.dialog = { kind: 'history' })}>Clear</button>
  </section>

  <section>
    <span>
      Version {app.boot.version}
      {#if app.update}<small>
          Version {app.update.version} is available.
        </small>{:else if !app.boot.updates}<small>This build does not update itself.</small>{/if}
      {#if answer}<small role="status">{answer}</small>{/if}
    </span>
    {#if app.update?.progress != null}
      <progress value={app.update.progress} aria-label="Download"></progress>
    {:else if app.update}
      <button class="button primary" type="button" onclick={async () => (answer = await app.installUpdate())}>
        {app.update.installs ? 'Update and restart' : 'Open the download page'}
      </button>
    {:else}
      <button
        class="button"
        type="button"
        disabled={!app.boot.updates}
        onclick={async () => (answer = await app.checkUpdate())}
      >
        Check for updates
      </button>
    {/if}
    <span>Lists, settings and history are kept in<small class="path">{app.boot.dataFile}</small></span>
  </section>

  <section class="keys">
    {#each keys as [key, what] (key)}<kbd>{key}</kbd><span class="mute">{what}</span>{/each}
  </section>

  {#snippet buttons()}
    <button class="button primary" type="submit">Close</button>
  {/snippet}
</Dialog>

<style>
  section {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 190px;
    align-items: center;
    gap: 10px 16px;
    padding: 4px 0 16px;
    border-bottom: 1px solid var(--line);
  }
  section:last-of-type {
    border: 0;
    padding-bottom: 0;
  }
  .keys {
    grid-template-columns: 110px 1fr;
    gap: 6px 16px;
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
  }
  progress {
    width: 100%;
  }
</style>
