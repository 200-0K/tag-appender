<!-- One file, with its details above and the right kind of preview below. -->
<script lang="ts">
  import type { Size } from '../lib/api'
  import { app } from '../lib/app.svelte'
  import { day, extension, moment, number, size } from '../lib/format'
  import { hasLayers } from '../lib/layers'
  import { layers } from '../lib/layers.svelte'
  import Empty from './Empty.svelte'
  import Icon from './Icon.svelte'
  import Layers from './Layers.svelte'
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

  // Not from the file itself, which is another object after every step.
  const path = $derived(file?.path ?? '')
  const layered = $derived(!!file && hasLayers(file) && failed === null)
  const looks = $derived(layered ? layers.numbers(path) : null)
  let [width, height] = $state([0, 0])
  const screen = $derived([width, height].map((side) => Math.round(side * devicePixelRatio)) as Size)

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

<section class={{ layered: layered && app.showLayers }}>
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
      {#if file.movedFrom}
        <span class="moved" title="From {file.movedFrom}"><Icon name="moved" size={14} /> Moved</span>
        <button class="text-button" onclick={() => app.returnFile(file)}>
          <Icon name="back" /> Undo move
        </button>
      {/if}
      <span class="position numbers mute">
        {app.focus.position === null
          ? 'Not in this filter'
          : `${number(app.focus.position + 1)} of ${number(app.focus.shown)}`}
      </span>
      {#if layered}
        <button
          class={['icon-button', 'layers', { on: app.showLayers, changed: looks }]}
          title="Layers (Y)"
          aria-pressed={app.showLayers}
          onclick={app.toggleLayers}
        >
          <Icon name="layers" />
        </button>
      {/if}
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
    <!-- Text has the usual menu, to copy parts of it. -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="stage"
      bind:clientWidth={width}
      bind:clientHeight={height}
      oncontextmenu={(e) => (e.target as HTMLElement).closest('pre') || app.openMenu(e, file)}
    >
      {#if failed !== null}
        <Details {file} message={failed} />
      {:else if file.viewer === 'picture'}
        <Picture
          {file}
          {screen}
          {looks}
          checks={layered}
          onsize={(s) => (measured = { path: file.path, ...s })}
          onproblem={(path, text) => (problem = { path, text })}
          onlayers={(error) => {
            layers.forget()
            app.fail(error)
          }}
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
    {#if layered && app.showLayers}<Layers {file} {screen} />{/if}
  {:else}
    <div class="nothing"><Empty /></div>
  {/if}
</section>

<style>
  section {
    display: grid;
    grid-template: 56px minmax(0, 1fr) / minmax(0, 1fr);
    min-width: 0;
    min-height: 0;
  }
  .layered {
    grid-template-columns: minmax(0, 1fr) 240px;
  }
  /* In a small window, the layers go below the picture. */
  @media (width < 1140px) {
    .layered {
      grid-template: 56px minmax(0, 3fr) minmax(0, 2fr) / minmax(0, 1fr);
    }
  }
  .title {
    grid-column: 1 / -1;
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
  .layers {
    position: relative;
  }
  .changed::after {
    content: '';
    position: absolute;
    top: 5px;
    right: 5px;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--blue);
  }
  .stage {
    position: relative;
    display: grid;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    min-height: 0;
    margin: 0 18px 18px;
  }
  .nothing {
    grid-row: 1 / -1;
    display: grid;
  }
</style>
