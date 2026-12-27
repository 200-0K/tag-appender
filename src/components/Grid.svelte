<script lang="ts">
  import type { Row } from '../lib/api'
  import { app } from '../lib/app.svelte'
  import Badges from './Badges.svelte'
  import Empty from './Empty.svelte'
  import Files from './Files.svelte'
  import FilterBar from './FilterBar.svelte'
  import Folder from './Folder.svelte'
  import Thumbnail from './Thumbnail.svelte'

  let { columns = $bindable(1) }: { columns?: number } = $props()

  /** Like in other programs, a right click selects a file that is not selected yet. */
  function menu(e: MouseEvent, file: Row, position: number) {
    app.include(position)
    app.openMenu(e, file)
  }

  /** Without them, nearly all files are in the same folder. */
  const folders = $derived(app.workspace.subfolders)

  function click(e: MouseEvent, position: number) {
    if (e.shiftKey) app.go({ to: 'range', position })
    else if (e.ctrlKey || e.metaKey) app.go({ to: 'toggle', position })
    else app.go({ to: 'at', position })
  }
</script>

<section>
  <FilterBar />
  {#if app.library.shown === 0}
    <Empty />
  {:else}
    <Files tile={172} height={(width) => width + (folders ? 38 : 24)} label="Files" bind:columns>
      {#snippet item(file, position, hurried)}
        <button
          class={['tile', { folders, selected: file.selected, current: position === app.focus.position }]}
          role="option"
          aria-selected={file.selected}
          title={file.path}
          onclick={(e) => click(e, position)}
          ondblclick={() => app.showGrid(false)}
          oncontextmenu={(e) => menu(e, file, position)}
        >
          <span class="picture"><Thumbnail {file} icon={28} wait={hurried} /></span>
          <span class="caption">
            <span class="ellipsis" dir="auto">{file.name}</span>
            <Badges {file} elsewhere={!folders} />
          </span>
          {#if folders}<small class="mute"><Folder path={file.folder} /></small>{/if}
        </button>
      {/snippet}
    </Files>
  {/if}
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .tile {
    display: grid;
    /* Without a limit, the column would be as wide as the name. */
    grid-template: minmax(0, 1fr) 24px / minmax(0, 1fr);
    min-width: 0;
    padding: 6px;
    outline-offset: -4px;
  }
  .folders {
    grid-template-rows: minmax(0, 1fr) 22px 16px;
  }
  small {
    padding: 0 2px;
    font-size: 11px;
    text-align: left;
  }
  .picture {
    overflow: hidden;
    border-radius: 5px;
    background: var(--panel);
  }
  .tile:hover .picture {
    background: var(--raise);
  }
  .selected .picture {
    outline: 2px solid var(--blue);
    outline-offset: 2px;
  }
  .caption {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 5px 2px 0;
    color: var(--mute);
    font-size: 12px;
  }
  /* What is beside it gives way first. */
  .caption > :first-child {
    flex: 1 0 45%;
    text-align: left;
  }
  .selected .caption,
  .current .caption {
    color: var(--text);
  }
</style>
