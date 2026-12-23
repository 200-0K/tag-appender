<script lang="ts">
  import { tick } from 'svelte'
  import { api, type Tag } from '../lib/api'
  import { app } from '../lib/app.svelte'
  import { folderName, number, plural } from '../lib/format'
  import { difference, mark, split, type Mark } from '../lib/tags'
  import Icon, { type IconName } from './Icon.svelte'
  import Menu from './Menu.svelte'
  import Toast from './Toast.svelte'

  type Point = { x: number; y: number }
  /** Where a dragged tag or group would land: in a group, before a tag or at its end. */
  type Drop = { group: number | null; before: number | null }

  const icons: Record<Mark, IconName | null> = {
    off: null,
    all: 'check',
    some: 'minus',
    new: 'plus',
    gone: 'minus'
  }

  let text = $state('')
  let into = $state<number | null>(null)
  let field: HTMLInputElement
  let listMenu = $state<Point | null>(null)
  let tagMenu = $state<{ at: Point; name: string; tag: Tag | null } | null>(null)
  let groupMenu = $state<{ at: Point; id: number; name: string } | null>(null)

  /** Editing the list: clicks select rows instead of tagging files. */
  let editing = $state(false)
  let chosen = $state.raw<ReadonlySet<number>>(new Set())
  let anchor = $state(0)

  let dragged = $state.raw<{ tags: number[]; add?: string; group?: number } | null>(null)
  let drop = $state.raw<Drop | null>(null)

  const tags = $derived(app.list?.tags ?? [])
  const names = $derived(new Set(tags.map((t) => t.name)))
  const search = $derived(text.trim().toLowerCase())
  const typed = $derived(split(text))
  const fresh = $derived(typed.filter((t) => !names.has(t)))
  const searching = $derived(search !== '' && typed.length === 1)
  const visible = $derived(searching ? tags.filter((t) => t.name.toLowerCase().includes(search)) : tags)
  /** Tags the files have that are not in the list. */
  const others = $derived(
    [...new Set([...app.known.counts.keys(), ...app.choice.on])]
      .filter((t) => !names.has(t) && (!searching || t.toLowerCase().includes(search)))
      .sort()
  )
  const sections = $derived(
    [...(app.list?.groups ?? []), { id: null, name: 'Ungrouped' }].map((group) => ({
      ...group,
      tags: visible.filter((t) => t.group === group.id)
    }))
  )
  const inOrder = $derived(sections.flatMap((s) => s.tags))
  const picked = $derived(tags.filter((t) => chosen.has(t.id)))

  const count = $derived(app.focus.selected || (app.focus.file ? 1 : 0))
  const change = $derived(difference(app.choice, app.known))
  const textFile = $derived(count === 1 && /\.txt$/i.test(app.focus.file?.name ?? ''))
  const moves = $derived(app.workspace.moveOn && app.workspace.moveTo !== null)
  const summary = $derived.by(() => {
    if (count === 0) return ''
    if (!app.counts) return 'Reading tags'
    if (textFile) return 'Text files cannot hold tags'
    const parts = [
      change.adds && `Adds ${plural(change.adds, 'tag')}`,
      change.removes &&
        `${change.adds ? 'removes' : 'Removes'} ${change.adds ? change.removes : plural(change.removes, 'tag')}`
    ]
    return parts.filter(Boolean).join(', ') || 'No tag changes'
  })

  const below = (e: MouseEvent): Point => {
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect()
    return { x: box.left, y: box.bottom + 4 }
  }

  function amount(name: string): string {
    const { total, counts } = app.known
    const n = counts.get(name) ?? 0
    if (total < 2 || n === 0) return ''
    return n === total ? `all ${number(total)}` : `${number(n)} of ${number(total)}`
  }

  // Adding

  async function enter(e: Event) {
    e.preventDefault()
    if (fresh.length > 0) {
      const [names, group] = [typed, into]
      text = ''
      await app.addTags(names, group)
    } else if (typed.length === 1) {
      // It is in the list already, so Enter works like Ctrl+click.
      app.toggleTag(typed[0]!, false)
      text = ''
    }
  }

  function paste(e: ClipboardEvent) {
    const pasted = e.clipboardData?.getData('text') ?? ''
    if (!/[\r\n]/.test(pasted)) return
    // A text field drops line breaks, which would glue the tags together.
    e.preventDefault()
    text = split(`${text}${pasted}`).join(', ')
  }

  async function addTo(group: number | null) {
    into = group
    await tick()
    field.focus()
  }

  // Clicking

  function click(e: MouseEvent, name: string, tag: Tag | null) {
    if (!editing || !tag) return app.toggleTag(name, !(e.ctrlKey || e.metaKey))
    const at = inOrder.indexOf(tag)
    if (e.shiftKey) {
      const range = inOrder.slice(Math.min(anchor, at), Math.max(anchor, at) + 1).map((t) => t.id)
      chosen = new Set(e.ctrlKey ? [...chosen, ...range] : range)
      return
    }
    anchor = at
    const next = new Set(e.ctrlKey || e.metaKey ? chosen : [])
    if (chosen.has(tag.id) && (e.ctrlKey || chosen.size === 1)) next.delete(tag.id)
    else next.add(tag.id)
    chosen = next
  }

  function stopEditing() {
    editing = false
    chosen = new Set()
  }

  function removeChosen() {
    app.deleteTags(picked)
    chosen = new Set()
  }

  const askName = (
    title: string,
    value: string,
    button: string,
    done: (name: string) => Promise<unknown>,
    text?: string
  ) => (app.dialog = { kind: 'name', title, value, button, done, text })

  const newList = () =>
    askName('New tag list', '', 'Create', async (name) => app.openList(await api.addList(name)))
  const newGroup = () => askName('New group', '', 'Create', (name) => app.editList({ do: 'addGroup', name }))

  async function importLists() {
    try {
      const last = await api.importLists()
      if (last !== null) await app.openList(last)
    } catch (e) {
      app.fail(e)
    }
  }

  function deleteList() {
    const list = app.list!
    app.dialog = {
      kind: 'confirm',
      title: `Delete the tag list ${list.name}?`,
      text: `Its ${plural(list.tags.length, 'tag')} and groups are gone from the app. Files keep their tags.`,
      button: 'Delete',
      done: async () => {
        await api.deleteList(list.id)
        await app.openList(null)
      }
    }
  }

  // Dragging

  function dragTag(e: DragEvent, name: string, tag: Tag | null) {
    const many =
      tag && chosen.has(tag.id)
        ? inOrder.filter((t) => chosen.has(t.id)).map((t) => t.id)
        : tag
          ? [tag.id]
          : []
    dragged = tag ? { tags: many } : { tags: [], add: name }
    e.dataTransfer!.effectAllowed = 'move'
    e.dataTransfer!.setData('text/plain', name)
  }

  function dragGroup(e: DragEvent, id: number) {
    dragged = { tags: [], group: id }
    e.dataTransfer!.effectAllowed = 'move'
    e.dataTransfer!.setData('text/plain', '')
  }

  function over(e: DragEvent, group: number | null, before: number | null) {
    if (!dragged) return
    e.preventDefault()
    e.stopPropagation()
    if (drop?.group !== group || drop?.before !== before) drop = { group, before }
  }

  /** The upper half of a row means before it, the lower half after it. */
  function overTag(e: DragEvent, tag: Tag, following: Tag | undefined) {
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect()
    over(e, tag.group, e.clientY < box.top + box.height / 2 ? tag.id : (following?.id ?? null))
  }

  async function dropped(e: DragEvent) {
    e.preventDefault()
    const [what, where] = [dragged, drop]
    dragged = drop = null
    if (!what || !where) return
    if (what.group !== undefined) {
      if (where.group !== what.group)
        await app.editList({ do: 'moveGroup', id: what.group, before: where.group })
      return
    }
    let ids = what.tags
    if (what.add !== undefined) {
      await app.addTags([what.add], where.group)
      ids = tags.filter((t) => t.name === what.add).map((t) => t.id)
    }
    if (!ids.includes(where.before ?? -1)) await app.editList({ do: 'moveTags', ids, ...where })
  }
</script>

{#snippet row(name: string, tag: Tag | null, following?: Tag)}
  {const state = $derived(mark(name, app.choice, app.known))}
  {const selected = $derived(tag !== null && chosen.has(tag.id))}
  <div
    class={[
      'tag',
      !(editing && tag) && state,
      {
        selected,
        other: !tag && state === 'all' && !editing,
        before: tag && dragged?.group === undefined && drop?.before === tag.id
      }
    ]}
    role="listitem"
    draggable="true"
    ondragstart={(e) => dragTag(e, name, tag)}
    ondragend={() => (dragged = drop = null)}
    ondragover={tag ? (e) => overTag(e, tag, following) : undefined}
    oncontextmenu={(e) => {
      e.preventDefault()
      tagMenu = { at: { x: e.clientX, y: e.clientY }, name, tag }
    }}
  >
    <button
      class="pick"
      aria-pressed={editing && tag ? selected : app.choice.on.has(name)}
      onclick={(e) => click(e, name, tag)}
      ondblclick={() =>
        editing &&
        tag &&
        askName('Rename tag', name, 'Rename', (name) => app.editList({ do: 'renameTag', id: tag.id, name }))}
    >
      <span class="mark">
        {#if editing && tag}
          {#if selected}<Icon name="check" size={12} weight={2.8} />{/if}
        {:else if icons[state]}
          <Icon name={icons[state]!} size={12} weight={2.8} />
        {/if}
      </span>
      <span class="ellipsis name" dir="auto">{name}</span>
      <small class="numbers">{amount(name)}</small>
    </button>
    {#if !tag}
      <button class="side" title="Add to the list" onclick={() => app.addTags([name], null)}>
        <Icon name="plus" size={14} />
      </button>
    {:else}
      <button
        class={['side', { locked: tag.locked }]}
        title={tag.locked ? 'Unlock' : 'Lock: keep this tag selected for every file'}
        onclick={() => app.lock([tag], !tag.locked)}
      >
        <Icon name={tag.locked ? 'lock' : 'unlock'} size={14} />
      </button>
    {/if}
  </div>
{/snippet}

<aside>
  <div class="head">
    <button
      class="text-button title"
      onclick={(e) => (listMenu = listMenu ? null : below(e))}
      title="Tag lists"
      aria-haspopup="menu"
    >
      <b class="ellipsis">{app.list?.name ?? 'No tag list'}</b>
      <Icon name="down" size={13} />
    </button>
    {#if editing}
      <button class="text-button" onclick={newGroup}><Icon name="plus" size={14} />Group</button>
      <button class="text-button" onclick={stopEditing}>Done</button>
    {:else}
      <button
        class="text-button"
        disabled={count === 0 || app.busy}
        title="Run your own tagging program (Ctrl+click to change it)"
        onclick={(e) => (e.ctrlKey ? (app.dialog = { kind: 'autoTag' }) : app.autoTag())}
      >
        <Icon name="bolt" size={14} />Auto tag
      </button>
      <button class="icon-button" title="Back to the tags in the file" onclick={app.resetTags}>
        <Icon name="reset" />
      </button>
      <button
        class="icon-button"
        title="Edit the tag list"
        disabled={!app.list}
        onclick={() => (editing = true)}
      >
        <Icon name="edit" />
      </button>
    {/if}
  </div>

  <form class="add" onsubmit={enter}>
    <Icon name="search" />
    <input
      type="text"
      id="tags"
      bind:this={field}
      bind:value={text}
      onpaste={paste}
      onkeydown={(e) => {
        if (e.key !== 'Escape') return
        text = ''
        into = null
        field.blur()
      }}
      placeholder={into === null
        ? 'Find or add tags'
        : `Add tags to ${app.list?.groups.find((g) => g.id === into)?.name}`}
      aria-label="Find or add tags"
      spellcheck="false"
      autocomplete="off"
    />
  </form>
  {#if fresh.length > 0}
    <button class="hint" onclick={enter}>
      {#if typed.length === 1}
        Enter adds <b>{typed[0]}</b> to the list
      {:else}
        Enter adds {plural(fresh.length, 'tag')}{typed.length > fresh.length
          ? `, ${typed.length - fresh.length} already in the list`
          : ''}
      {/if}
    </button>
  {/if}

  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    class="tags"
    role="list"
    ondrop={dropped}
    ondragleave={(e) => e.currentTarget === e.target && (drop = null)}
  >
    {#each sections as section (section.id)}
      {#if section.id !== null ? !searching || section.tags.length : section.tags.length || others.length || editing}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div
          class={[
            'group',
            {
              before: dragged?.group !== undefined && drop?.group === section.id,
              into:
                dragged && dragged.group === undefined && drop?.group === section.id && drop.before === null
            }
          ]}
          role="listitem"
          draggable={section.id !== null}
          ondragstart={(e) => section.id !== null && dragGroup(e, section.id)}
          ondragend={() => (dragged = drop = null)}
          ondragover={(e) => over(e, section.id, section.tags[0]?.id ?? null)}
          oncontextmenu={(e) => {
            e.preventDefault()
            if (section.id !== null)
              groupMenu = { at: { x: e.clientX, y: e.clientY }, id: section.id, name: section.name }
          }}
        >
          <span class="ellipsis">{section.name}</span>
          <button class="side" title="Add tags to {section.name}" onclick={() => addTo(section.id)}>
            <Icon name="plus" size={14} />
          </button>
        </div>
        {#each section.tags as tag, i (tag.id)}
          {@render row(tag.name, tag, section.tags[i + 1])}
        {/each}
        {#if section.id === null}
          {#each others as name (name)}
            {@render row(name, null)}
          {/each}
        {/if}
      {/if}
    {/each}
    {#if !tags.length && !others.length && !text}
      <p class="mute">
        Type a tag above and press Enter. You can paste many at once, separated by commas or line breaks.
      </p>
    {:else if searching && !visible.length && !others.length}
      <p class="mute">No tag matches.</p>
    {/if}
  </div>

  <Toast />

  <div class="foot">
    {#if editing}
      <div class="sum">
        {chosen.size
          ? `${plural(chosen.size, 'tag')} selected`
          : 'Click tags to select them. Shift and Ctrl select more.'}
      </div>
      <div class="edit">
        <select
          aria-label="Move to group"
          disabled={!chosen.size}
          onchange={(e) => {
            const value = e.currentTarget.value
            e.currentTarget.value = ''
            app.editList({
              do: 'moveTags',
              ids: picked.map((t) => t.id),
              group: value === 'none' ? null : Number(value),
              before: null
            })
          }}
        >
          <option value="" hidden>Move to</option>
          {#each app.list?.groups ?? [] as group (group.id)}<option value={group.id}>
              {group.name}
            </option>{/each}
          <option value="none">Ungrouped</option>
        </select>
        <button
          class="button"
          disabled={!chosen.size}
          onclick={() => app.lock(picked, !picked.every((t) => t.locked))}
        >
          {picked.length && picked.every((t) => t.locked) ? 'Unlock' : 'Lock'}
        </button>
        <button class="button" disabled={!chosen.size} onclick={removeChosen}>Delete</button>
      </div>
    {:else}
      <div class="destination">
        <button
          class="ellipsis"
          onclick={app.chooseDestination}
          title={app.workspace.moveTo
            ? `${app.workspace.moveTo}\nClick to choose another folder`
            : 'Choose where tagged files go'}
        >
          <Icon name="folder" />
          <span class="ellipsis">
            {app.workspace.moveTo ? `Move to ${folderName(app.workspace.moveTo)}` : 'Move tagged files'}
          </span>
        </button>
        <button
          class="switch"
          role="switch"
          aria-checked={moves}
          aria-label="Move files when tagging them"
          onclick={app.toggleMove}
        ></button>
      </div>
      <div class="go">
        <button
          class="button"
          title="Previous (Ctrl+click moves 5)"
          aria-label="Previous"
          disabled={!app.focus.position}
          onclick={(e) => app.go({ to: 'step', by: e.ctrlKey ? -5 : -1 })}
        >
          <Icon name="left" />
        </button>
        <button
          class="button primary"
          id="tag"
          title="Save the tags and go to the next file (Enter)"
          disabled={count === 0 || app.busy || !app.counts || (textFile && !moves)}
          onclick={app.tag}
        >
          {count > 1 ? `Tag ${number(count)} files` : 'Tag'}
        </button>
        <button
          class="button"
          title="Next (Ctrl+click moves 5)"
          aria-label="Next"
          disabled={app.focus.position === null || app.focus.position + 1 >= app.focus.shown}
          onclick={(e) => app.go({ to: 'step', by: e.ctrlKey ? 5 : 1 })}
        >
          <Icon name="right" />
        </button>
      </div>
      <div class="sum" aria-live="polite">{summary}</div>
    {/if}
  </div>
</aside>

<Menu at={listMenu} close={() => (listMenu = null)} width={280}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div onclick={() => (listMenu = null)}>
    <div class="caption">Tag lists</div>
    {#each app.lists as list (list.id)}
      <button
        class="item"
        role="menuitemradio"
        aria-checked={list.id === app.list?.id}
        onclick={() => app.openList(list.id)}
      >
        <Icon name={list.id === app.list?.id ? 'check' : 'document'} />
        <span class="ellipsis">{list.name}</span>
      </button>
    {/each}
    <hr />
    <button class="item" role="menuitem" onclick={newList}><Icon name="plus" /> New tag list</button>
    <button class="item" role="menuitem" onclick={newGroup} disabled={!app.list}>
      <Icon name="plus" /> New group
    </button>
    <button class="item" role="menuitem" onclick={importLists}><Icon name="open" /> Import tag lists</button>
    {#if app.list}
      {const list = $derived(app.list)}
      <button
        class="item"
        role="menuitem"
        onclick={() =>
          askName('Rename tag list', list.name, 'Rename', (name) => app.editList({ do: 'rename', name }))}
      >
        <Icon name="edit" /> Rename {list.name}
      </button>
      <button class="item" role="menuitem" onclick={deleteList}>
        <Icon name="trash" /> Delete {list.name}
      </button>
    {/if}
  </div>
</Menu>

<Menu at={tagMenu?.at ?? null} close={() => (tagMenu = null)} width={260}>
  {#if tagMenu}
    {const { name, tag } = $derived(tagMenu)}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div onclick={() => (tagMenu = null)}>
      <div class="caption ellipsis">{name}</div>
      {#if tag}
        <button class="item" role="menuitem" onclick={() => app.lock([tag], !tag.locked)}>
          <Icon name={tag.locked ? 'unlock' : 'lock'} />
          {tag.locked ? 'Unlock' : 'Lock'}
        </button>
        <button
          class="item"
          role="menuitem"
          onclick={() =>
            askName(
              'Rename tag',
              name,
              'Rename',
              (name) => app.editList({ do: 'renameTag', id: tag.id, name }),
              'This changes the list. Files keep the old tag.'
            )}
        >
          <Icon name="edit" /> Rename in the list
        </button>
        <button class="item" role="menuitem" onclick={() => app.deleteTags([tag])}>
          <Icon name="trash" /> Delete from the list
        </button>
      {:else}
        <button class="item" role="menuitem" onclick={() => app.addTags([name], null)}>
          <Icon name="plus" /> Add to the list
        </button>
      {/if}
      <hr />
      <div class="caption">In the files of this folder</div>
      <button class="item" role="menuitem" onclick={() => app.setFilter({ tag: name })}>
        <Icon name="filter" /> Show files with this tag
      </button>
      <button
        class="item"
        role="menuitem"
        onclick={() =>
          askName(`Rename ${name} in all files`, name, 'Continue', (to) => app.changeTagInFiles(name, to))}
      >
        <Icon name="edit" /> Rename in all files
      </button>
      <button class="item" role="menuitem" onclick={() => app.changeTagInFiles(name, null)}>
        <Icon name="trash" /> Remove from all files
      </button>
    </div>
  {/if}
</Menu>

<Menu at={groupMenu?.at ?? null} close={() => (groupMenu = null)}>
  {#if groupMenu}
    {const { id, name } = $derived(groupMenu)}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div onclick={() => (groupMenu = null)}>
      <div class="caption ellipsis">{name}</div>
      <button class="item" role="menuitem" onclick={() => addTo(id)}><Icon name="plus" /> Add tags</button>
      <button
        class="item"
        role="menuitem"
        onclick={() =>
          askName('Rename group', name, 'Rename', (name) => app.editList({ do: 'renameGroup', id, name }))}
      >
        <Icon name="edit" /> Rename
      </button>
      <button
        class="item"
        role="menuitem"
        title="Its tags stay in the list"
        onclick={() => app.editList({ do: 'deleteGroup', id })}
      >
        <Icon name="trash" /> Delete group, keep its tags
      </button>
    </div>
  {/if}
</Menu>

<style>
  aside {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border-left: 1px solid var(--line);
    background: var(--panel);
  }
  .head {
    display: flex;
    align-items: center;
    height: 48px;
    flex: none;
    padding: 0 6px;
  }
  .title {
    min-width: 0;
    margin-right: auto;
  }
  .title b {
    color: var(--text);
    font-weight: 600;
  }
  .add {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 34px;
    flex: none;
    margin: 0 12px 6px;
    padding-left: 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--mute);
  }
  .add:focus-within {
    border-color: var(--blue);
  }
  .add input {
    min-height: 30px;
    padding: 0 10px 0 0;
    border: 0;
    background: none;
    color: var(--text);
  }
  .hint {
    flex: none;
    margin: 0 12px 4px;
    padding: 4px 10px;
    border-radius: 6px;
    background: var(--blue-soft);
    text-align: left;
    overflow-wrap: anywhere;
  }
  .hint b {
    font-weight: 600;
  }
  .tags {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 0 6px 12px;
  }
  .tags > p {
    padding: 14px 10px;
  }
  .group {
    display: flex;
    align-items: center;
    height: 30px;
    padding: 6px 0 0 8px;
    color: var(--mute);
    font-size: 12px;
  }
  .group span {
    flex: 1;
  }
  .group:not(:hover) .side:not(:focus-visible) {
    opacity: 0;
  }
  .group.before,
  .tag.before {
    box-shadow: inset 0 2px var(--blue);
  }
  .group.into {
    box-shadow: inset 0 -2px var(--blue);
  }
  .tag {
    display: flex;
    align-items: center;
    height: 30px;
    border-radius: 5px;
    /* Long lists only lay out what is in sight. */
    content-visibility: auto;
    contain-intrinsic-height: 30px;
  }
  .tag:hover {
    background: var(--raise);
  }
  .pick {
    display: flex;
    align-items: center;
    flex: 1;
    gap: 10px;
    min-width: 0;
    height: 100%;
    padding-left: 8px;
    border-radius: 5px;
    text-align: left;
  }
  .name {
    flex: 1;
  }
  small {
    color: var(--mute);
    font-size: 12px;
  }
  .side {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    flex: none;
    color: var(--mute);
  }
  .side:hover {
    color: var(--text);
  }
  .tag .side:not(.locked):not(:focus-visible) {
    opacity: 0;
  }
  .tag:hover .side:not(.locked),
  .tag.other .side {
    opacity: 1;
  }
  .mark {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    flex: none;
    border: 1.5px solid var(--edge);
    border-radius: 4px;
    color: var(--mark);
  }
  .all {
    background: var(--green-soft);
  }
  .all .mark {
    border-color: var(--green);
    background: var(--green);
  }
  .new {
    background: var(--blue-soft);
  }
  .new .mark,
  .selected .mark {
    border-color: var(--blue);
    background: var(--blue);
    color: var(--blue-text);
  }
  .selected {
    background: var(--raise);
  }
  .other {
    background: var(--yellow-soft);
  }
  .other .mark {
    border-color: var(--yellow);
    background: var(--yellow);
  }
  .some .mark {
    border-color: var(--green);
    color: var(--green);
  }
  .gone .mark {
    border-color: var(--red);
    color: var(--red);
  }
  .gone .name {
    color: var(--mute);
    text-decoration: line-through;
  }
  .foot {
    display: grid;
    gap: 10px;
    flex: none;
    padding: 10px 12px 12px;
    border-top: 1px solid var(--line);
  }
  .destination {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .destination button:first-child {
    display: flex;
    align-items: center;
    flex: 1;
    gap: 8px;
    min-width: 0;
    height: 24px;
    color: var(--mute);
  }
  .destination button:first-child:hover {
    color: var(--text);
  }
  .switch {
    position: relative;
    width: 28px;
    height: 16px;
    flex: none;
    border-radius: 8px;
    background: var(--edge);
    outline-offset: 2px;
  }
  .switch::after {
    content: '';
    position: absolute;
    top: 2px;
    left: 2px;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: #fff;
    transition: translate 0.12s;
  }
  .switch[aria-checked='true'] {
    background: var(--blue);
  }
  .switch[aria-checked='true']::after {
    translate: 12px;
  }
  .go {
    display: grid;
    grid-template-columns: 38px 1fr 38px;
    gap: 6px;
  }
  .go .button {
    height: 38px;
    padding: 0;
    outline-offset: 2px;
  }
  .go .primary {
    font-size: 14px;
  }
  .sum {
    min-height: 17px;
    color: var(--mute);
    font-size: 12px;
    text-align: center;
  }
  .edit {
    display: grid;
    grid-template-columns: 1fr auto auto;
    gap: 6px;
  }
</style>
