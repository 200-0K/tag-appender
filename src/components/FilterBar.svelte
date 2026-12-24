<script lang="ts">
  import { app } from '../lib/app.svelte'
  import type { Kind } from '../lib/api'
  import { exporting } from '../lib/exporting.svelte'
  import { number } from '../lib/format'
  import { below, type Place } from '../lib/menu'
  import { keyName } from '../lib/keys'
  import Icon from './Icon.svelte'
  import Menu from './Menu.svelte'

  const kinds: [Kind, string][] = [
    ['image', 'Images'],
    ['video', 'Videos'],
    ['audio', 'Sound'],
    ['document', 'Documents'],
    ['project', 'Project files'],
    ['other', 'Other files']
  ]
  const states: [boolean | null, string][] = [
    [null, 'Any'],
    [false, 'Untagged'],
    [true, 'Tagged']
  ]

  /** What one chooses with one click. */
  const usual: [readonly Kind[], string][] = [
    [[], 'All files'],
    [['image', 'video'], 'Images and videos']
  ]
  const isChosen = (some: readonly Kind[]) =>
    some.length === app.filter.kinds.length && some.every((kind) => app.filter.kinds.includes(kind))

  /** Adds a kind to the chosen ones, or takes it away. Every kind is the same as all files. */
  function toggle(kind: Kind) {
    const now = app.filter.kinds
    const next = now.includes(kind) ? now.filter((k) => k !== kind) : [...now, kind]
    app.setFilter({ kinds: next.length === kinds.length ? [] : next })
  }

  let menu = $state<Place | null>(null)
  let text = $state(app.filter.text)
  let timer = 0

  $effect(() => {
    text = app.filter.text
  })

  function typed() {
    clearTimeout(timer)
    timer = setTimeout(() => app.setFilter({ text }), 120)
  }
</script>

<div class="filter">
  <Icon name="search" />
  <input
    type="search"
    id="filter"
    placeholder="Filter files"
    aria-label="Filter files by name"
    spellcheck="false"
    bind:value={text}
    oninput={typed}
    onkeydown={(e) => keyName(e) === 'Escape' && (e.currentTarget.blur(), app.setFilter({ text: '' }))}
  />
  {#if app.filter.tag !== null}
    <button class="chip" onclick={() => app.setFilter({ tag: null })} title="Show all files again">
      <span class="ellipsis">{app.filter.tag}</span><Icon name="close" size={12} />
    </button>
  {/if}
  {#if app.grid}
    {#if app.focus.selected > 1}
      <b class="numbers">{number(app.focus.selected)} selected</b>
      <button class="text-button" onclick={() => app.go({ to: 'none' })}>Clear</button>
    {/if}
    <button class="text-button" onclick={() => app.go({ to: 'all' })}>Select all</button>
    <button
      class={['icon-button', { on: exporting.open }]}
      title="Export (Ctrl+E)"
      aria-pressed={exporting.open}
      disabled={!exporting.open && app.focus.selected === 0}
      onclick={exporting.toggle}
    >
      <Icon name="export" />
    </button>
  {/if}
  <button
    class={['icon-button', { on: app.filtered }]}
    onclick={(e) => (menu = menu ? null : below(e.currentTarget, 230))}
    title="Show only some files"
    aria-haspopup="menu"
    aria-expanded={menu !== null}
  >
    <Icon name="filter" />
  </button>
</div>

<Menu at={menu} close={() => (menu = null)} stay>
  <div class="caption">Show</div>
  {#each usual as [some, name] (name)}
    <button
      class="item"
      role="menuitemradio"
      aria-checked={isChosen(some)}
      onclick={() => app.setFilter({ kinds: some })}
    >
      <Icon name={isChosen(some) ? 'check' : some.length ? 'shown' : 'folder'} />
      {name}
    </button>
  {/each}
  <hr />
  {#each kinds as [kind, name] (kind)}
    {const chosen = $derived(app.filter.kinds.includes(kind))}
    <button class="item" role="menuitemcheckbox" aria-checked={chosen} onclick={() => toggle(kind)}>
      <Icon name={chosen ? 'check' : kind} />
      {name}
    </button>
  {/each}
  <hr />
  <div class="states" role="group" aria-label="Tagged or not">
    {#each states as [tagged, name] (name)}
      <button
        class={{ on: app.filter.tagged === tagged }}
        aria-pressed={app.filter.tagged === tagged}
        onclick={() => app.setFilter({ tagged })}
      >
        {name}
      </button>
    {/each}
  </div>
  <button
    class="item"
    role="menuitemcheckbox"
    aria-checked={app.filter.bookmarked}
    onclick={() => app.setFilter({ bookmarked: !app.filter.bookmarked })}
  >
    <Icon name={app.filter.bookmarked ? 'check' : 'bookmark'} />
    Only bookmarked
  </button>
  <hr />
  <button
    class="item"
    role="menuitemcheckbox"
    aria-checked={app.workspace.subfolders}
    onclick={() => app.change({ subfolders: !app.workspace.subfolders })}
  >
    <Icon name={app.workspace.subfolders ? 'check' : 'folder'} />
    Include subfolders
  </button>
</Menu>

<style>
  .filter {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 40px;
    flex: none;
    padding: 0 6px 0 14px;
    border-bottom: 1px solid var(--line);
    color: var(--mute);
  }
  input[type='search'] {
    flex: 1;
    min-width: 0;
    width: 0;
    min-height: 30px;
    padding: 0 4px;
    border: 0;
    background: none;
    color: var(--text);
  }
  b {
    color: var(--text);
    font-weight: 600;
  }
  .chip {
    display: flex;
    align-items: center;
    gap: 6px;
    max-width: 160px;
    height: 24px;
    padding: 0 8px;
    border-radius: 12px;
    background: var(--blue-soft);
    color: var(--text);
  }
  .states {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    margin: 4px;
    border-radius: 7px;
    background: var(--bg);
  }
  .states button {
    height: 28px;
    border-radius: 7px;
    color: var(--mute);
  }
  .states .on {
    background: var(--raise);
    color: var(--text);
  }
</style>
