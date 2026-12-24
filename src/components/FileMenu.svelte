<!-- What can be done with a file, or with layers of the one on screen, on a right click. -->
<script lang="ts">
  import { app, type FileMenu } from '../lib/app.svelte'
  import { exporting } from '../lib/exporting.svelte'
  import { number } from '../lib/format'
  import { layers } from '../lib/layers.svelte'
  import { all, isDocument, isPlayed, quickLayers, type Quick } from '../lib/saving'
  import Icon from './Icon.svelte'
  import Menu from './Menu.svelte'

  const { menu, close }: { menu: FileMenu; close: () => void } = $props()

  const file = $derived(menu.file)
  const picks = $derived(menu.picks)
  /** The menu is for all selected files. */
  const many = $derived(!picks && app.grid && app.focus.selected > 1)
  const quick = $derived.by(() => {
    if (picks) return quickLayers(layers.rows, layers.looks, picks)
    return many ? [] : app.quick(file)
  })
  const [first] = $derived(quick)
  /** The keys are for the file on screen. */
  const keys = $derived(!picks && file.path === app.focus.file?.path)
  /** In the panel, one sees what one exports. */
  async function exportFile() {
    if (!many && file.path !== app.focus.file?.path) await app.go({ to: 'file', path: file.path })
    if (!exporting.open) exporting.toggle()
    if (exporting.isDocument && !many && app.page?.path === file.path) exporting.pages = [app.page.now]
  }

  const what = $derived(
    picks
      ? picks.size === 1
        ? 'layer'
        : 'layers'
      : isPlayed(file)
        ? 'frame'
        : isDocument(file)
          ? 'page'
          : 'picture'
  )
  const isEmpty = (option: Quick) => !option.papers && !option.clips && option.pictures.length === 0
  /** What is copied, unless it is a sound. */
  const seen = $derived.by(() => {
    if (picks) return first?.pictures[0] ? all(first.pictures[0].looks) : null
    return keys && exporting.open ? exporting.seen : app.seenOf(file)
  })
</script>

<Menu at={menu.at} {close} width={280}>
  {#each quick as option, nth (option.text)}
    <button
      class={['item', { main: nth === 0 }]}
      role="menuitem"
      disabled={isEmpty(option)}
      onclick={() => app.save(file, option)}
    >
      <Icon name={nth === 0 ? 'save' : 'files'} />
      <span class="ellipsis">{option.text}</span>
      {#if nth === 0 && keys && !exporting.open}<kbd>Ctrl+S</kbd>{/if}
    </button>
  {/each}
  {#if first}
    {#if seen || !first.clips}
      <button
        class="item"
        role="menuitem"
        disabled={isEmpty(first) || !seen}
        onclick={() => seen && app.copy(file, seen)}
      >
        <Icon name="copy" /> <span>Copy {what}</span>
        {#if keys}<kbd>Ctrl+C</kbd>{/if}
      </button>
    {/if}
    <hr />
  {/if}
  {#if picks}
    <button class="item" role="menuitem" onclick={() => layers.only(picks)}>
      <Icon name="shown" /> <span>Show only {picks.size === 1 ? 'this' : 'these'}</span>
    </button>
  {:else}
    {#if many || app.canExport(file)}
      <button class="item" role="menuitem" onclick={exportFile}>
        <Icon name="export" />
        <span>{many ? `Export ${number(app.focus.selected)} files…` : 'Export…'}</span>
        {#if keys || many}<kbd>Ctrl+E</kbd>{/if}
      </button>
    {/if}
    <button class="item" role="menuitem" onclick={() => app.openFile(false, file)}>
      <Icon name="open" /> <span>Open in its own app</span>
      {#if keys}<kbd>O</kbd>{/if}
    </button>
    <button class="item" role="menuitem" onclick={() => app.openFile(true, file)}>
      <Icon name="folder" /> <span>Show in folder</span>
    </button>
    <button class="item" role="menuitem" onclick={() => app.bookmark(file)}>
      <Icon name={file.bookmarked ? 'bookmarked' : 'bookmark'} />
      <span>{file.bookmarked ? 'Remove bookmark' : 'Bookmark'}</span>
      {#if keys}<kbd>B</kbd>{/if}
    </button>
  {/if}
</Menu>

<style>
  .main {
    font-weight: 600;
  }
  kbd {
    margin-left: auto;
    color: var(--mute);
    font: inherit;
    font-size: 12px;
    font-weight: 400;
  }
</style>
