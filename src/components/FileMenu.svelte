<!-- What can be done with a file, or with layers of the one on screen, on a right click. -->
<script lang="ts">
  import { app, type FileMenu } from '../lib/app.svelte'
  import { exporting } from '../lib/exporting.svelte'
  import { number } from '../lib/format'
  import { layers } from '../lib/layers.svelte'
  import { all, isDocument, isPlayed, quickLayers } from '../lib/saving'
  import Item from './Item.svelte'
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
  /** What is copied, unless it is a sound. */
  const seen = $derived.by(() => {
    if (picks) {
      const [layer] = first?.files ?? []
      return layer?.kind === 'picture' ? all(layer.looks) : null
    }
    return exporting.seenOf(file)
  })
</script>

<Menu at={menu.at} {close}>
  {#each quick as option, nth (option.text)}
    <Item
      icon={nth === 0 ? 'save' : 'files'}
      key={nth === 0 && keys && !exporting.open && 'Ctrl+S'}
      main={nth === 0}
      disabled={option.files.length === 0}
      onclick={() => app.save(file, option)}
    >
      {option.text}
    </Item>
  {/each}
  {#if first && first.files[0]?.kind !== 'clip'}
    <Item
      icon="copy"
      key={keys && 'Ctrl+C'}
      disabled={first.files.length === 0 || !seen}
      onclick={() => seen && app.copy(file, seen)}
    >
      Copy {what}
    </Item>
  {/if}
  {#if picks}
    <hr />
    <Item icon="shown" onclick={() => layers.only(picks)}>
      Show only {picks.size === 1 ? 'this' : 'these'}
    </Item>
  {:else}
    {#if many || app.canExport(file)}
      <Item icon="export" key={(keys || many) && 'Ctrl+E'} onclick={exportFile}>
        {many ? `Export ${number(app.focus.selected)} files…` : 'Export…'}
      </Item>
    {/if}
    {#if first || many || app.canExport(file)}<hr />{/if}
    <Item
      icon={file.bookmarked ? 'bookmarked' : 'bookmark'}
      key={keys && 'B'}
      onclick={() => app.bookmark(file)}
    >
      {file.bookmarked ? 'Remove bookmark' : 'Bookmark'}
    </Item>
    <Item icon="folder" onclick={() => app.openFile(true, file)}>Show in folder</Item>
    <Item icon="open" key={keys && 'O'} onclick={() => app.openFile(false, file)}>Open in its own app</Item>
  {/if}
</Menu>
