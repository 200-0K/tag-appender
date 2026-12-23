<!-- One file, with its details above and the right kind of preview below. -->
<script lang="ts">
  import { app } from '../lib/app.svelte'
  import { day, extension, moment, number, size } from '../lib/format'
  import Icon from './Icon.svelte'
  import Details from './preview/Details.svelte'
  import Pdf from './preview/Pdf.svelte'
  import Picture from './preview/Picture.svelte'
  import Player from './preview/Player.svelte'
  import Text from './preview/Text.svelte'
  import WebPlayer from './preview/WebPlayer.svelte'

  const file = $derived(app.focus.file)
  let measured = $state<{ path: string; width: number; height: number } | null>(null)
  let problem = $state<{ path: string; text: string } | null>(null)

  const dimensions = $derived(
    measured && measured.path === file?.path && measured.width > 0 ? measured : null
  )
  const failed = $derived(problem && problem.path === file?.path ? problem.text : null)

  const about = $derived(
    file
      ? [
          file.folder,
          extension(file.name).toUpperCase() || 'No type',
          dimensions && `${dimensions.width} × ${dimensions.height}`,
          file.size !== null && size(file.size)
        ].filter(Boolean)
      : []
  )
</script>

<section>
  {#if file}
    <div class="title">
      <button
        class={['icon-button', { on: app.showList }]}
        title="File list (L)"
        aria-pressed={app.showList}
        onclick={app.toggleList}
      >
        <Icon name="sidebar" />
      </button>
      <div>
        <b class="ellipsis" dir="auto" title={file.path}>{file.name}</b>
        <p class="ellipsis">
          {about.join(', ')}{#if file.created}, <span title={moment(file.created)}>
              created {day(file.created)}
            </span>{/if}{#if file.modified}, <span title={moment(file.modified)}>
              modified {day(file.modified)}
            </span>{/if}
        </p>
      </div>
      {#if file.moved}<span class="moved" title="In {app.workspace.moveTo}">
          <Icon name="moved" size={14} /> Moved
        </span>{/if}
      {#if file.canReturn}
        <button class="text-button" onclick={() => app.returnFile(file.id)}>
          <Icon name="back" /> Undo move
        </button>
      {/if}
      <span class="position numbers mute">
        {app.focus.position === null
          ? 'Not in this filter'
          : `${number(app.focus.position + 1)} of ${number(app.focus.shown)}`}
      </span>
      <button
        class={['icon-button', { on: file.bookmarked }]}
        title={file.bookmarked ? 'Remove bookmark (B)' : 'Bookmark (B)'}
        onclick={() => app.bookmark(file)}
      >
        <Icon name={file.bookmarked ? 'bookmarked' : 'bookmark'} />
      </button>
      <button class="icon-button" title="Show in folder" onclick={() => app.openFile(true)}>
        <Icon name="folder" />
      </button>
      <button class="icon-button" title="Open in its own app (O)" onclick={() => app.openFile()}>
        <Icon name="open" />
      </button>
    </div>
    <div class="stage">
      {#if failed !== null}
        <Details {file} message={failed} />
      {:else if file.viewer === 'native' || file.viewer === 'converted'}
        <Picture
          {file}
          onsize={(s) => (measured = { path: file.path, ...s })}
          onproblem={(path, text) => (problem = { path, text })}
        />
      {:else if file.viewer === 'player' && app.boot.player}
        <Player
          {file}
          onsize={(s) => (measured = { path: file.path, ...s })}
          onproblem={(path, text) => (problem = { path, text })}
        />
      {:else if file.viewer === 'player'}
        {#key file.path}
          <WebPlayer
            {file}
            onsize={(s) => (measured = { path: file.path, ...s })}
            onproblem={(path, text) => (problem = { path, text })}
          />
        {/key}
      {:else if file.viewer === 'pdf'}
        {#key file.path}
          <Pdf {file} onproblem={(path, text) => (problem = { path, text })} />
        {/key}
      {:else if file.viewer === 'text'}
        <Text {file} />
      {:else}
        <Details {file} />
      {/if}
    </div>
  {:else}
    <div class="empty">
      {#if !app.workspace.folder}
        <h2>Choose a folder to start tagging</h2>
        <p class="mute">Tags are saved as small text files next to your files.</p>
        <button class="button primary" onclick={app.chooseFolder}>Choose a folder</button>
      {:else if app.library.scanning}
        <p class="mute">Reading the folder</p>
      {:else if app.library.total > 0}
        <h2>No file matches the filter</h2>
        <button class="button" onclick={app.clearFilter}>Show all files</button>
      {:else}
        <h2>There are no files in this folder</h2>
        <p class="mute">{app.workspace.folder}</p>
        <button class="button" onclick={app.chooseFolder}>Choose another folder</button>
      {/if}
    </div>
  {/if}
</section>

<style>
  section {
    display: grid;
    grid-template-rows: 56px minmax(0, 1fr);
    min-width: 0;
    min-height: 0;
  }
  .title {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 0 8px 0 10px;
  }
  .title > div {
    flex: 1;
    margin-left: 8px;
    min-width: 0;
  }
  .title b {
    display: block;
    font-size: 14px;
    font-weight: 600;
  }
  .title p {
    margin-top: 1px;
    color: var(--mute);
    font-size: 12px;
  }
  .position {
    padding: 0 10px;
    white-space: nowrap;
  }
  .moved {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0 6px;
    color: var(--green);
    white-space: nowrap;
  }
  .stage {
    position: relative;
    display: grid;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    min-height: 0;
    margin: 0 18px 18px;
  }
  .empty {
    grid-row: 1 / -1;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 10px;
    padding: 24px;
    text-align: center;
  }
  h2 {
    font-size: 16px;
    font-weight: 600;
  }
</style>
