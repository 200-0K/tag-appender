<script lang="ts">
  import { app } from '../lib/app.svelte'
  import type { Kind } from '../lib/api'
  import { exporting } from '../lib/exporting.svelte'
  import { number } from '../lib/format'
  import { below, type Place } from '../lib/menu'
  import { keyName } from '../lib/keys'
  import { describe, DIRECTIONS, isUsual, orders } from '../lib/order'
  import Choice from './Choice.svelte'
  import Icon from './Icon.svelte'
  import Item from './Item.svelte'
  import Menu from './Menu.svelte'

  const kinds: [Kind, string][] = [
    ['image', 'Images'],
    ['video', 'Videos'],
    ['audio', 'Sound'],
    ['document', 'Documents'],
    ['project', 'Project files'],
    ['other', 'Other files']
  ]
  const states: readonly (readonly [boolean | null, string])[] = [
    [null, 'Any'],
    [false, 'Untagged'],
    [true, 'Tagged']
  ]

  const MEDIA: readonly Kind[] = ['image', 'video']
  const isChosen = (some: readonly Kind[]) =>
    some.length === app.filter.kinds.length && some.every((kind) => app.filter.kinds.includes(kind))

  /** Adds a kind to the chosen ones, or takes it away. Every kind is the same as all files. */
  function toggle(kind: Kind) {
    const now = app.filter.kinds
    const next = now.includes(kind) ? now.filter((k) => k !== kind) : [...now, kind]
    app.setFilter({ kinds: next.length === kinds.length ? [] : next })
  }

  let menu = $state<Place | null>(null)
  let sorting = $state<Place | null>(null)
  let text = $state(app.filter.text)
  let timer = 0

  $effect(() => {
    const now = app.filter.text
    // Not while someone types.
    if (!timer) text = now
  })

  function typed() {
    clearTimeout(timer)
    timer = setTimeout(apply, 120)
  }

  function apply() {
    clearTimeout(timer)
    timer = 0
    if (text !== app.filter.text) app.setFilter({ text })
  }

  /** Goes back to the files, either with what was typed or without it. */
  function leave(e: KeyboardEvent & { currentTarget: HTMLInputElement }) {
    const name = keyName(e)
    if (!['Enter', 'ArrowDown', 'Escape'].includes(name)) return
    e.preventDefault()
    e.currentTarget.blur()
    if (name === 'Escape') text = ''
    // At once, because the next key is about the files that match.
    apply()
  }
</script>

<div class="toolbar filter">
  <Icon name="search" />
  <input
    type="search"
    id="filter"
    placeholder="Filter files"
    aria-label="Filter files by name"
    spellcheck="false"
    bind:value={text}
    oninput={typed}
    onkeydown={leave}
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
    class={['icon-button', { on: !isUsual(app.order) }]}
    onclick={(e) => (sorting = sorting ? null : below(e.currentTarget, 'end'))}
    title="Sort: {describe(app.order, app.workspace.subfolders)}"
    aria-haspopup="menu"
    aria-expanded={sorting !== null}
  >
    <Icon name="sort" />
  </button>
  <button
    class={['icon-button', { on: app.filtered }]}
    onclick={(e) => (menu = menu ? null : below(e.currentTarget, 'end'))}
    title="Show only some files"
    aria-haspopup="menu"
    aria-expanded={menu !== null}
  >
    <Icon name="filter" />
  </button>
</div>

<Menu at={sorting} close={() => (sorting = null)} stay>
  <div class="caption">Sort by</div>
  {#each orders(app.workspace.subfolders) as [by, name] (by)}
    <Item
      chosen={app.order.by === by}
      onclick={() => app.order.by !== by && app.setOrder({ by, reversed: false })}
    >
      {name}
    </Item>
  {/each}
  <hr />
  <div class="choice">
    <Choice
      label="Direction"
      options={DIRECTIONS[app.order.by].map((name, i) => [i === 1, name] as const)}
      value={app.order.reversed}
      choose={(reversed) => app.setOrder({ ...app.order, reversed })}
    />
  </div>
</Menu>

<Menu at={menu} close={() => (menu = null)} stay>
  <div class="caption">Show</div>
  <Item icon="files" chosen={isChosen([])} onclick={() => app.setFilter({ kinds: [] })}>All files</Item>
  <Item icon="media" chosen={isChosen(MEDIA)} onclick={() => app.setFilter({ kinds: MEDIA })}>
    Images and videos
  </Item>
  <hr />
  {#each kinds as [kind, name] (kind)}
    <Item icon={kind} many chosen={app.filter.kinds.includes(kind)} onclick={() => toggle(kind)}>{name}</Item>
  {/each}
  <hr />
  <div class="choice">
    <Choice
      label="Tagged or not"
      options={states}
      value={app.filter.tagged}
      choose={(tagged) => app.setFilter({ tagged })}
    />
  </div>
  <Item
    icon="bookmark"
    many
    chosen={app.filter.bookmarked}
    onclick={() => app.setFilter({ bookmarked: !app.filter.bookmarked })}
  >
    Only bookmarked
  </Item>
  <hr />
  <Item
    icon="folders"
    many
    chosen={app.workspace.subfolders}
    onclick={() => app.change({ subfolders: !app.workspace.subfolders })}
  >
    Include subfolders
  </Item>
</Menu>

<style>
  .filter {
    gap: 6px;
    padding: 0 8px 0 14px;
    color: var(--mute);
  }
  input[type='search'] {
    flex: 1;
    min-width: 56px;
    width: 0;
    min-height: 30px;
    padding: 0 4px;
    border: 0;
    background: none;
    color: var(--text);
  }
  b {
    flex: none;
    color: var(--text);
    white-space: nowrap;
    font-size: 13px;
  }
  .chip {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    max-width: 160px;
    height: 24px;
    padding: 0 8px;
    border-radius: 12px;
    background: var(--blue-soft);
    color: var(--text);
  }
  .choice {
    padding: 2px 6px 4px;
  }
</style>
