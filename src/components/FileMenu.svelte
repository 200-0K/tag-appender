<!-- What can be done with a file, or with layers of the one on screen, on a right click. -->
<script lang="ts">
  import { app, type FileMenu } from '../lib/app.svelte'
  import { layers } from '../lib/layers.svelte'
  import { isPicture, quickLayers } from '../lib/saving'
  import Icon from './Icon.svelte'
  import Menu from './Menu.svelte'

  const { menu, close }: { menu: FileMenu; close: () => void } = $props()

  const file = $derived(menu.file)
  const picks = $derived(menu.picks)
  const quick = $derived(
    picks ? quickLayers(layers.rows, layers.looks, picks) : isPicture(file) ? [app.quickView(file)] : []
  )
  const [first] = $derived(quick)
  /** The keys are for the file on screen. */
  const keys = $derived(!picks && file.path === app.focus.file?.path)
  const what = $derived(picks ? (picks.size === 1 ? 'layer' : 'layers') : 'picture')
</script>

<Menu at={menu.at} {close} width={280}>
  {#each quick as option, nth (option.text)}
    <button
      class={['item', { main: nth === 0 }]}
      role="menuitem"
      disabled={option.pictures.length === 0}
      onclick={() => app.save(file, option)}
    >
      <Icon name={nth === 0 ? 'save' : 'files'} />
      <span class="ellipsis">{option.text}</span>
      {#if keys}<kbd>Ctrl+S</kbd>{/if}
    </button>
  {/each}
  {#if first}
    <button
      class="item"
      role="menuitem"
      disabled={first.pictures.length === 0}
      onclick={() => app.copy(file, first.pictures[0]!.looks)}
    >
      <Icon name="copy" /> <span>Copy {what}</span>
      {#if keys}<kbd>Ctrl+C</kbd>{/if}
    </button>
    <hr />
  {/if}
  {#if picks}
    <button class="item" role="menuitem" onclick={() => layers.only(picks)}>
      <Icon name="shown" /> <span>Show only {picks.size === 1 ? 'this' : 'these'}</span>
    </button>
  {:else}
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
