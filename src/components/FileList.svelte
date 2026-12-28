<!-- The narrow list beside a single file. -->
<script lang="ts">
  import type { Row } from '../lib/api'
  import { app } from '../lib/app.svelte'
  import { plural } from '../lib/format'
  import Badges from './Badges.svelte'
  import Files from './Files.svelte'
  import FilterBar from './FilterBar.svelte'
  import Folder from './Folder.svelte'
  import Icon from './Icon.svelte'
  import Thumbnail from './Thumbnail.svelte'

  function click(e: MouseEvent, { path }: Row, position: number) {
    if (!e.ctrlKey && !e.metaKey && !e.shiftKey) return app.go({ to: 'at', position, path })
    // Selecting several files is what the grid is for.
    app.go({ to: e.shiftKey ? 'range' : 'toggle', position, path })
    app.showGrid(true)
  }
</script>

<aside>
  <FilterBar />
  <Files height={() => 44} label="Files">
    {#snippet item(file, position, hurried)}
      {const current = $derived(position === app.focus.position)}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class={['row', { current, seen: file.seen && !current }]}
        oncontextmenu={(e) => app.openMenu(e, file)}
      >
        <button
          role="option"
          aria-selected={current}
          title={file.path}
          onclick={(e) => click(e, file, position)}
        >
          <span class="picture"><Thumbnail {file} crop wait={hurried} /></span>
          <span class="text">
            <span class="ellipsis" dir="auto">{file.name}</span>
            {#if file.folder}<small><Folder path={file.folder} /></small>{/if}
          </span>
        </button>
        <span class="badges"><Badges {file} /></span>
        <span class="actions">
          <button
            class="icon-button"
            title={file.bookmarked ? 'Remove bookmark' : 'Bookmark'}
            onclick={() => app.bookmark(file)}
          >
            <Icon name={file.bookmarked ? 'bookmarked' : 'bookmark'} size={14} />
          </button>
          {#if file.moved}
            <button class="icon-button" title="Undo move" onclick={() => app.returnFile(file)}>
              <Icon name="back" size={14} />
            </button>
          {/if}
        </span>
      </div>
    {/snippet}
  </Files>
  <footer class="mute numbers">
    <span>{plural(app.focus.seen, 'file')} viewed</span>
    <button
      class="icon-button"
      disabled={!app.library.bookmarked}
      title="Previous bookmark"
      onclick={() => app.go({ to: 'bookmark', forward: false })}
    >
      <Icon name="up" size={14} />
    </button>
    <Icon name="bookmark" size={14} />
    <button
      class="icon-button"
      disabled={!app.library.bookmarked}
      title="Next bookmark"
      onclick={() => app.go({ to: 'bookmark', forward: true })}
    >
      <Icon name="down" size={14} />
    </button>
  </footer>
</aside>

<style>
  aside {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border-right: 1px solid var(--line);
    background: var(--bg);
  }
  .row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    padding-right: 8px;
    border-radius: var(--round);
  }
  .row:hover {
    background: var(--hover);
  }
  .row.current {
    background: var(--raise);
  }
  .row > button {
    display: flex;
    align-items: center;
    flex: 1;
    gap: 10px;
    min-width: 0;
    height: 100%;
    padding-left: 8px;
    border-radius: var(--round);
    text-align: left;
  }
  .seen .text {
    color: var(--mute);
  }
  .picture {
    width: 34px;
    height: 34px;
    flex: none;
    overflow: hidden;
    border-radius: 4px;
    background: var(--panel);
  }
  .text {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    flex: 1;
    min-width: 0;
  }
  small {
    font-size: 11px;
  }
  .badges {
    display: flex;
    gap: 5px;
  }
  .actions {
    display: none;
  }
  .row:hover .actions,
  .row:focus-within .actions {
    display: flex;
  }
  .row:hover .badges,
  .row:focus-within .badges {
    display: none;
  }
  .actions .icon-button {
    width: 26px;
  }
  footer {
    display: flex;
    align-items: center;
    height: 34px;
    flex: none;
    padding: 0 4px 0 14px;
    border-top: 1px solid var(--line);
    font-size: 12px;
  }
  footer span:first-child {
    flex: 1;
  }
</style>
