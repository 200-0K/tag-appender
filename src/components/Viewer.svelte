<!-- One file, with its details above and the right kind of preview below. -->
<script lang="ts">
  import { untrack } from 'svelte'
  import type { Size } from '../lib/api'
  import { app } from '../lib/app.svelte'
  import { exporting } from '../lib/exporting.svelte'
  import { day, extension, moment, number, size, whereabouts } from '../lib/format'
  import { layers } from '../lib/layers.svelte'
  import Empty from './Empty.svelte'
  import Folder from './Folder.svelte'
  import Icon from './Icon.svelte'
  import Layers from './Layers.svelte'
  import Crop from './preview/Crop.svelte'
  import Details from './preview/Details.svelte'
  import Pdf from './preview/Pdf.svelte'
  import Picture from './preview/Picture.svelte'
  import Player from './preview/Player.svelte'
  import Text from './preview/Text.svelte'
  import WebPlayer from './preview/WebPlayer.svelte'

  const file = $derived(app.focus.file)
  let problem = $state<{ path: string; text: string } | null>(null)

  const dimensions = $derived(
    app.measured && app.measured.path === file?.path && app.measured.width > 0 ? app.measured : null
  )
  const failed = $derived(problem && problem.path === file?.path ? problem.text : null)

  // Not from the file itself, which is another object after every step.
  const path = $derived(file?.path ?? '')
  const layered = $derived(file?.nature === 'layers' && failed === null)
  const looks = $derived(layered ? layers.numbers(path) : null)
  let [width, height] = $state([0, 0])
  const screen = $derived([width, height].map((side) => Math.round(side * devicePixelRatio)) as Size)

  const isLayersNeeded = $derived(layered && (app.showLayers || exporting.open))
  $effect(() => {
    // The place for the picture gets its size a moment later.
    if (isLayersNeeded && layers.path !== path && screen[0] > 0)
      void layers.open(
        untrack(() => file!),
        screen
      )
  })

  function onsize({ width, height }: { width: number; height: number }) {
    if (file) app.measured = { path: file.path, width, height }
  }

  const onproblem = (path: string, text: string) => (problem = { path, text })

  function openMenu(e: MouseEvent) {
    const target = e.target as HTMLElement
    // For text, the web view has a menu of its own.
    if (!file || target.closest('pre')) return
    const page = Number(target.closest<HTMLElement>('[data-page]')?.dataset.page)
    if (page && app.page) app.page = { ...app.page, now: page }
    app.openMenu(e, file)
  }

  const about = $derived(
    file
      ? [
          extension(file.name).toUpperCase() || 'No type',
          dimensions && `${dimensions.width} × ${dimensions.height}`,
          app.page?.path === file.path && `page ${number(app.page.now)} of ${number(app.page.count)}`,
          file.size !== null && size(file.size)
        ].filter(Boolean)
      : []
  )
</script>

<section class={{ layered: layered && app.showLayers }}>
  {#if file}
    <div class="toolbar title">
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
        <p>
          <span class="where" title={file.path.slice(0, -file.name.length)}>
            <Icon name="folder" size={13} />
            <Folder path={whereabouts(file)} />
          </span>
          <span class="ellipsis">
            {about.join(', ')}{#if file.created}, <span title={moment(file.created)}>
                created {day(file.created)}
              </span>{/if}{#if file.modified}, <span title={moment(file.modified)}>
                modified {day(file.modified)}
              </span>{/if}
          </span>
        </p>
      </div>
      {#if file.movedFrom}
        <span class="moved wide" title="From {file.movedFrom}"><Icon name="moved" size={14} /> Moved</span>
        <button class="text-button" title="Undo move" onclick={() => app.returnFile(file)}>
          <Icon name="back" /> <span class="wide">Undo move</span>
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
      {#if exporting.file || exporting.open}
        <button
          class={['icon-button', { on: exporting.open }]}
          title="Export (Ctrl+E)"
          aria-pressed={exporting.open}
          onclick={exporting.toggle}
        >
          <Icon name="export" />
        </button>
      {/if}
      <button
        class={['icon-button', { on: file.bookmarked }]}
        title={file.bookmarked ? 'Remove bookmark (B)' : 'Bookmark (B)'}
        onclick={() => app.bookmark(file)}
      >
        <Icon name={file.bookmarked ? 'bookmarked' : 'bookmark'} />
      </button>
      <button class="icon-button spare" title="Show in folder" onclick={() => app.openFile(true)}>
        <Icon name="folder" />
      </button>
      <button class="icon-button spare" title="Open in its own app (O)" onclick={() => app.openFile()}>
        <Icon name="open" />
      </button>
    </div>
    <!-- Text has the usual menu, to copy parts of it. -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="stage" bind:clientWidth={width} bind:clientHeight={height} oncontextmenu={openMenu}>
      {#if failed !== null}
        <Details {file} message={failed} />
      {:else if file.viewer === 'picture'}
        <Picture
          fit={exporting.area !== null}
          {file}
          {screen}
          {looks}
          checks={layered}
          {onsize}
          {onproblem}
          onlayers={(error) => {
            layers.forget()
            app.fail(error)
          }}
        />
        {#if exporting.area && exporting.size}
          <Crop area={exporting.area} of={exporting.size} place={[width, height]} />
        {/if}
      {:else if file.viewer === 'player' && app.boot.player}
        <Player {file} {onsize} {onproblem} />
      {:else if file.viewer === 'player'}
        {#key file.path}
          <WebPlayer {file} {onsize} {onproblem} />
        {/key}
      {:else if file.viewer === 'pdf'}
        {#key file.path}
          <Pdf {file} {onproblem} />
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
    grid-template: var(--bar) minmax(0, 1fr) / minmax(0, 1fr);
    min-width: 0;
    min-height: 0;
  }
  .layered {
    grid-template-columns: minmax(0, 1fr) 240px;
  }
  /* In a small window, the layers go below the picture. */
  @media (width < 1140px) {
    .layered {
      grid-template: var(--bar) minmax(0, 3fr) minmax(0, 2fr) / minmax(0, 1fr);
    }
  }
  .title {
    grid-column: 1 / -1;
    container-type: inline-size;
    gap: 2px;
    padding: 0 8px 0 10px;
    background: var(--bg);
  }
  .title > div {
    flex: 1;
    margin-left: 8px;
    min-width: 0;
  }
  .title b {
    display: block;
  }
  .title p {
    display: flex;
    gap: 12px;
    margin-top: 1px;
    color: var(--mute);
    font-size: 12px;
  }
  /* Always at the same place, and first, because it is what one looks for. */
  .where {
    display: flex;
    align-items: center;
    flex: none;
    gap: 4px;
    max-width: 55%;
  }
  /* The name and the folder need the room more. A right click on the file has the rest too. */
  @container (width < 620px) {
    .title .wide {
      display: none;
    }
  }
  @container (width < 420px) {
    .title .spare {
      display: none;
    }
    .where {
      max-width: 100%;
    }
    .title .position {
      padding: 0 4px;
    }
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
    /* Not a margin, because nothing else gives it a colour while a video is seen through the page. */
    border: 18px solid var(--bg);
  }
  .nothing {
    grid-row: 1 / -1;
    display: grid;
  }
</style>
