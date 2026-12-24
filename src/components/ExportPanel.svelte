<!-- Makes new files from the one on screen or from the selected ones. It takes the place of the tags meanwhile. -->
<script lang="ts">
  import { app } from '../lib/app.svelte'
  import {
    clipHint,
    DETAILS,
    FORMATS,
    GIFS,
    hint,
    LIMITS,
    PAPERS,
    placeName,
    shares,
    SHAPES,
    SOUNDS,
    VIDEOS
  } from '../lib/exporting'
  import { exporting } from '../lib/exporting.svelte'
  import { number, plural } from '../lib/format'
  import { keyName } from '../lib/keys'
  import { readPages, writePages } from '../lib/pages'
  import { isPlayed } from '../lib/saving'
  import { exact, readTime } from '../lib/time'
  import Icon from './Icon.svelte'
  import Toast from './Toast.svelte'

  const file = $derived(exporting.file)
  const format = $derived(exporting.format)
  const { place, limit, quality, dpi, paper, gif } = $derived(exporting.kept)
  const { counted, found, part } = $derived(exporting)
  const others = $derived(Math.max(app.focus.selected, 1) - found)
  const pages = $derived(exporting.pages)
  const tip = $derived(file ? hint(file.name, format) : '')
  const ending = $derived(exporting.isDocument ? paper : exporting.isTrimming ? exporting.clip : format)
  const action = $derived.by(() => {
    if (app.grid) return plural(found, 'file')
    const name = [...FORMATS, ...PAPERS, ...VIDEOS, ...SOUNDS].find(([id]) => id === ending)![1]
    return exporting.isEach ? plural(pages.length, `${name} file`) : name
  })
  const isEmpty = $derived(exporting.isEmpty || (exporting.isDocument && pages.length === 0))

  // Only asked for while it is needed, because the selection can be large.
  $effect(() => {
    exporting.count().catch(app.fail)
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
  const WHATS = [
    ['video', 'Video'],
    ['still', 'Picture'],
    ['sound', 'Sound']
  ] as const

  /** What cannot be understood is taken back. */
  function typeTime(field: HTMLInputElement, side: 'start' | 'end') {
    const time = readTime(field.value)
    if (time !== null) {
      exporting.setPart({ [side]: time })
      exporting.cut(exporting.part[side])
    }
    field.value = exact(exporting.part[side])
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

{#snippet choice(
  names: readonly (readonly [string, string])[],
  now: string,
  choose: (id: never) => void,
  title = 'Format'
)}
  <span class="label">{title}</span>
  <div
    class="choice"
    role="group"
    aria-label={title}
    style:grid-template-columns="repeat({names.length}, 1fr)"
  >
    {#each names as [id, name] (id)}
      <button class={{ on: now === id }} aria-pressed={now === id} onclick={() => choose(id as never)}>
        {name}
      </button>
    {/each}
  </div>
  {#if now === 'jpg'}
    <span class="label">Quality</span>
    <div class="slider">
      <input
        type="range"
        aria-label="Quality"
        min="40"
        max="100"
        value={quality}
        oninput={(e) => exporting.keep({ quality: e.currentTarget.valueAsNumber })}
      />
      <span class="numbers">{quality}%</span>
    </div>
  {/if}
{/snippet}

{#snippet formats()}
  {@render choice(FORMATS, format, (format) => exporting.keep({ format }))}
  {#if tip}<span class="label wide">{tip}</span>{/if}
{/snippet}

{#snippet papers(names: typeof PAPERS, now: string)}
  {@render choice(names, now, (paper) => exporting.keep({ paper }))}
  {#if now !== 'pdf'}
    <label class="label" for="dpi">Size</label>
    <select
      id="dpi"
      value={String(dpi)}
      onchange={(e) => exporting.keep({ dpi: Number(e.currentTarget.value) })}
    >
      {#each DETAILS as [dots, name] (dots)}<option value={String(dots)}>{name}, {dots} dpi</option>{/each}
    </select>
  {/if}
{/snippet}

{#snippet clips(names: typeof VIDEOS | typeof SOUNDS, now: (typeof VIDEOS | typeof SOUNDS)[number][0])}
  {@render choice(names, now, (format) =>
    exporting.keep(names[0]![0] === 'mp4' ? { video: format } : { sound: format })
  )}
  {#if now === 'gif'}
    <label class="label" for="gif">Size</label>
    <select
      id="gif"
      value={String(gif)}
      onchange={(e) => exporting.keep({ gif: Number(e.currentTarget.value) })}
    >
      {#each GIFS as [most, name] (most)}<option value={String(most)}>{name}, {most} pixels</option>{/each}
    </select>
  {/if}
  {#if clipHint(now)}<span class="label wide">{clipHint(now)}</span>{/if}
{/snippet}

{#snippet time(side: 'start' | 'end', name: string)}
  <label class="label" for={side}>{name}</label>
  <div class="time">
    <input
      id={side}
      type="text"
      class="numbers"
      title="Minutes and seconds, like 1:07.5"
      spellcheck="false"
      autocomplete="off"
      value={exact(part[side])}
      onchange={(e) => typeTime(e.currentTarget, side)}
    />
    <button
      class="button"
      title="{name} at the position in the timeline"
      onclick={() => exporting.setPart({ [side]: app.playing?.time ?? 0 })}
    >
      Here
    </button>
  </div>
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

{#snippet picture(name: string)}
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
      {#each shares(name) as [share, text] (share)}
        {const size = $derived(exporting.sizeWith(share))}
        <option value={String(share)}>{text}{size ? `, ${size[0]} × ${size[1]}` : ''}</option>
      {/each}
    </select>
  </section>
  <section>{@render formats()}</section>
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
      {#if counted.pictures > 0}
        <section>
          <span class="wide">
            {plural(counted.pictures, 'picture')}{counted.layered
              ? `, ${number(counted.layered)} from Photoshop`
              : ''}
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
      {/if}
      {#if counted.videos > 0}
        <section>
          <span class="wide">{plural(counted.videos, 'video')}</span>
          {@render clips(VIDEOS, exporting.kept.video)}
        </section>
      {/if}
      {#if counted.sounds > 0}
        <section>
          <span class="wide">{plural(counted.sounds, 'sound')}</span>
          {@render clips(SOUNDS, exporting.kept.sound)}
        </section>
      {/if}
      {#if counted.documents > 0}
        <section>
          <span class="wide">{plural(counted.documents, 'PDF')}, one picture for each page</span>
          {@render papers(PAPERS.slice(1), exporting.pictureOfPage)}
        </section>
      {/if}
      {#if found > 0}<section>{@render folder()}</section>{/if}
      {#if others > 0}
        <p class="mute">
          {found === 0
            ? app.boot.clips
              ? 'Select pictures, videos, sounds or PDFs to export them.'
              : 'Select pictures or PDFs to export them.'
            : `${plural(others, 'other file')} cannot be exported and ${others === 1 ? 'is' : 'are'} left out.`}
        </p>
      {/if}
    {:else if file}
      {#if exporting.taken}
        <section>
          {#if file.kind === 'video'}
            {@render choice(WHATS, exporting.taken, (what) => (exporting.what = what), 'Take')}
          {/if}
          {#if exporting.isStill}
            <span class="label">Time</span>
            <span class="numbers">{exact(app.playing?.time ?? 0, 1)}, the picture you see</span>
          {:else}
            {@render time('start', 'Start')}
            {@render time('end', 'End')}
            <span class="label">Length</span>
            <span class="numbers">{exact(part.end - part.start)}</span>
          {/if}
        </section>
      {/if}
      {#if exporting.isDocument}
        <section>
          <label class="label" for="pages">Pages</label>
          <input
            id="pages"
            type="text"
            placeholder="2-4, 7"
            title="For example 2-4, 7. You can also click the pages"
            spellcheck="false"
            autocomplete="off"
            value={writePages(pages)}
            onchange={(e) => {
              exporting.pages = readPages(e.currentTarget.value, app.page?.count ?? 0)
              e.currentTarget.value = writePages(pages)
            }}
          />
          <span></span>
          <div class="both">
            <button
              class="button"
              onclick={() =>
                (exporting.pages = Array.from({ length: app.page?.count ?? 0 }, (_, at) => at + 1))}
            >
              All
            </button>
            <button class="button" onclick={() => (exporting.pages = [])}>None</button>
          </div>
        </section>
        <section>
          {@render papers(PAPERS, exporting.kept.paper)}
          {#if exporting.isEach}<span class="label wide">One picture for each page.</span>{/if}
        </section>
      {:else if exporting.isTrimming}
        <section>
          {@render clips(exporting.taken === 'sound' ? SOUNDS : VIDEOS.slice(0, 2), exporting.clip)}
        </section>
      {:else}
        {@render picture(file.name)}
      {/if}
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
          <span class="mute">{exporting.isEach ? ' 1' : ''}.{ending}</span>
        </div>
        {@render folder()}
      </section>
    {:else}
      <p class="mute">
        {app.focus.file && isPlayed(app.focus.file)
          ? 'To export videos and sounds, install mpv and start the app again.'
          : 'This file cannot be exported.'}
      </p>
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
    {:else if exporting.layers.drawn || (exporting.layers.known && file && !exporting.isDocument)}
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
      Export {action}
    </button>
    <div class="sum">
      {#if isEmpty}
        Nothing is chosen
      {:else if (app.grid && found !== 1) || counted.documents}
        New files, the originals stay as they are
      {:else if exporting.isEach}
        New files, the original stays as it is
      {:else}
        A new file, the original stays as it is
      {/if}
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
  .time {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 6px;
  }
  .both {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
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
