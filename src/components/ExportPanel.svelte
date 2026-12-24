<!-- Makes new files from the one on screen or from the selected ones. It takes the place of the tags meanwhile. -->
<script lang="ts">
  import { api } from '../lib/api'
  import { app } from '../lib/app.svelte'
  import { FORMATS, hint, LIMITS, placeName, shares, SHAPES } from '../lib/exporting'
  import { exporting } from '../lib/exporting.svelte'
  import { number, plural } from '../lib/format'
  import { keyName } from '../lib/keys'
  import Icon from './Icon.svelte'
  import Toast from './Toast.svelte'

  const file = $derived(exporting.file)
  const format = $derived(exporting.format)
  const formatName = $derived(FORMATS.find(([id]) => id === format)![1])
  const { place, limit, quality } = $derived(exporting.kept)
  const [pictures, layered] = $derived(exporting.pictures)
  const others = $derived(Math.max(app.focus.selected, 1) - pictures)
  const tip = $derived(file ? hint(file.name, format) : '')

  // Only asked for while it is needed, because the selection can be large.
  $effect(() => {
    if (!app.grid || !app.focus.file) exporting.pictures = [0, 0]
    else api.countPictures().then((found) => (exporting.pictures = found), app.fail)
  })

  const places = $derived([
    ['beside', app.grid ? 'Next to the originals' : placeName('beside')],
    ['exports', 'Exports'],
    ...(typeof place === 'object' ? [['at', placeName(place)]] : []),
    ['other', 'Another folder…']
  ])

  function setPlace(e: Event & { currentTarget: HTMLSelectElement }) {
    const { value } = e.currentTarget
    // It stays as it is until another folder is chosen.
    e.currentTarget.value = typeof place === 'object' ? 'at' : place
    if (value === 'other') exporting.choosePlace()
    else if (value !== 'at') exporting.keep({ place: value as 'beside' | 'exports' })
  }
  /** After a click, the arrow keys go to the next file again instead of changing the same thing further. */
  function release(e: Event) {
    const field = e.target as HTMLElement
    if (!field.matches('[type=text], :focus-visible')) field.blur()
  }

  function typeName(e: KeyboardEvent & { currentTarget: HTMLInputElement }) {
    const key = keyName(e)
    const saves = key === 'Enter' || (key === 's' && (e.ctrlKey || e.metaKey))
    if (!saves && key !== 'Escape') return
    e.preventDefault()
    e.stopPropagation()
    if (key === 'Escape') exporting.resetName()
    e.currentTarget.blur()
    if (saves) exporting.save()
  }
</script>

{#snippet formats()}
  <span class="label">Format</span>
  <div class="choice" role="group" aria-label="Format">
    {#each FORMATS as [id, name] (id)}
      <button
        class={{ on: format === id }}
        aria-pressed={format === id}
        onclick={() => exporting.keep({ format: id })}
      >
        {name}
      </button>
    {/each}
  </div>
  {#if format === 'jpg'}
    <label class="label" for="quality">Quality</label>
    <div class="slider">
      <input
        id="quality"
        type="range"
        min="40"
        max="100"
        value={quality}
        oninput={(e) => exporting.keep({ quality: e.currentTarget.valueAsNumber })}
      />
      <span class="numbers">{quality}%</span>
    </div>
  {/if}
  {#if tip}<span class="label wide">{tip}</span>{/if}
{/snippet}

{#snippet folder()}
  <label class="label" for="place">Folder</label>
  <select
    id="place"
    title={typeof place === 'object' ? place.at : undefined}
    value={typeof place === 'object' ? 'at' : place}
    onchange={setPlace}
  >
    {#each places as [id, name] (id)}<option value={id}>{name}</option>{/each}
  </select>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<aside aria-label="Export" onchange={release}>
  <header>
    <b>Export</b>
    <button class="icon-button" title="Back to the tags (Esc)" onclick={exporting.toggle}>
      <Icon name="close" />
    </button>
  </header>

  <div class="settings">
    {#if app.grid}
      {#if pictures > 0}
        <section>
          <span class="wide">
            {plural(pictures, 'picture')}{layered ? `, ${number(layered)} from Photoshop` : ''}
          </span>
          {@render formats()}
          <label class="label" for="limit">Size</label>
          <select
            id="limit"
            value={String(limit)}
            onchange={(e) => exporting.keep({ limit: LIMITS[e.currentTarget.selectedIndex]![0] })}
          >
            {#each LIMITS as [most, name] (most)}<option value={String(most)}>{name}</option>{/each}
          </select>
        </section>
        <section>{@render folder()}</section>
      {/if}
      {#if others > 0}
        <p class="mute">
          {pictures === 0
            ? 'Select pictures to export them.'
            : `${plural(others, 'other file')} cannot be exported and ${others === 1 ? 'is' : 'are'} left out.`}
        </p>
      {/if}
    {:else if file}
      <section>
        <label class="label" for="shape">Crop</label>
        <select
          id="shape"
          value={exporting.shape}
          onchange={(e) => exporting.setShape(SHAPES[e.currentTarget.selectedIndex]![0])}
        >
          {#each SHAPES as [id, name] (id)}<option value={id}>{name}</option>{/each}
        </select>
        <label class="label" for="share">Size</label>
        <select
          id="share"
          value={String(exporting.share)}
          onchange={(e) => (exporting.share = Number(e.currentTarget.value))}
        >
          {#each shares(file.name) as [share, name] (share)}
            {const size = $derived(exporting.sizeWith(share))}
            <option value={String(share)}>{name}{size ? `, ${size[0]} × ${size[1]}` : ''}</option>
          {/each}
        </select>
      </section>
      <section>{@render formats()}</section>
      <section>
        <div class="name wide">
          <input
            type="text"
            aria-label="Name of the new file"
            title="Name of the new file"
            spellcheck="false"
            autocomplete="off"
            dir="auto"
            value={exporting.name}
            oninput={(e) => (exporting.name = e.currentTarget.value)}
            onblur={() => exporting.name.trim() || exporting.resetName()}
            onkeydown={typeName}
          />
          <span class="mute">.{format}</span>
        </div>
        {@render folder()}
      </section>
    {:else}
      <p class="mute">This file cannot be exported.</p>
    {/if}
  </div>

  <Toast />
  <footer>
    {#if exporting.isEmpty}
      <p class="note inexact">
        <Icon name="warning" size={15} /> No layer is shown, so there is nothing to export.
      </p>
    {:else if exporting.note}
      <p class="note inexact">
        <Icon name="warning" size={15} />
        <span>Not exact: {exporting.note[0]!.toLowerCase()}{exporting.note.slice(1)}</span>
      </p>
    {:else if exporting.layers.drawn || (exporting.layers.known && file)}
      <p class="note">
        <Icon name="check" size={15} weight={2.2} />
        <span>
          {exporting.layers.drawn
            ? 'Drawn from the layers, same as Photoshop.'
            : 'Photoshop’s own picture, exact.'}
        </span>
      </p>
    {/if}
    <button class="button primary" id="export" disabled={!exporting.ready} onclick={exporting.save}>
      {app.grid ? `Export ${plural(pictures, 'file')}` : `Export ${formatName}`}
    </button>
    <div class="sum">
      {app.grid && pictures !== 1
        ? 'New files, the originals stay as they are'
        : 'A new file, the original stays as it is'}
    </div>
  </footer>
</aside>

<style>
  aside {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border-left: 1px solid var(--line);
    background: var(--panel);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 48px;
    flex: none;
    padding: 0 8px 0 14px;
    font-size: 14px;
  }
  header b {
    font-weight: 600;
  }
  .settings {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .settings > p {
    padding: 4px 14px 14px;
  }
  section {
    display: grid;
    grid-template-columns: 56px minmax(0, 1fr);
    align-items: center;
    gap: 8px;
    padding: 14px;
    border-top: 1px solid var(--line);
  }
  section:first-child {
    padding-top: 2px;
    border: 0;
  }
  .label {
    color: var(--mute);
    font-size: 12px;
  }
  .wide {
    grid-column: 1 / -1;
  }
  .choice {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    padding: 2px;
    border-radius: 7px;
    background: var(--bg);
  }
  .choice button {
    height: 28px;
    border-radius: 6px;
    color: var(--mute);
  }
  .choice button:hover {
    color: var(--text);
  }
  .choice .on {
    background: var(--raise);
    color: var(--text);
  }
  .slider {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 36px;
    align-items: center;
    gap: 8px;
    height: 28px;
    text-align: right;
  }
  .slider input {
    width: 100%;
    accent-color: var(--blue);
  }
  .name {
    display: flex;
    align-items: center;
    padding-right: 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
  }
  .name:focus-within {
    border-color: var(--blue);
  }
  .name input {
    min-width: 0;
    min-height: 32px;
    border: 0;
    background: none;
    text-overflow: ellipsis;
  }
  footer {
    display: grid;
    gap: 10px;
    flex: none;
    padding: 12px;
    border-top: 1px solid var(--line);
  }
  .primary {
    height: 38px;
    font-size: 14px;
    outline-offset: 2px;
  }
  .note {
    display: flex;
    gap: 8px;
    padding: 7px 10px;
    border-radius: 6px;
    background: var(--green-soft);
    overflow-wrap: anywhere;
  }
  .note :global(svg) {
    margin-top: 1px;
    flex: none;
    color: var(--green);
  }
  .inexact {
    background: var(--yellow-soft);
  }
  .inexact :global(svg) {
    color: var(--yellow);
  }
  .sum {
    min-height: 17px;
    color: var(--mute);
    font-size: 12px;
    text-align: center;
  }
</style>
