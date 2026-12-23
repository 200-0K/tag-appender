<!-- Shows any number of files as rows or tiles. Only the visible ones exist, read from the core as needed. -->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import { api, type Row } from '../lib/api'
  import { app } from '../lib/app.svelte'
  import { Scale } from '../lib/scroll'

  interface Props {
    /** Narrowest width of a tile. Leave it out for a single column. */
    tile?: number
    height: (columnWidth: number) => number
    label: string
    item: Snippet<[Row, number]>
    columns?: number
  }
  let { tile, height, label, item, columns = $bindable(1) }: Props = $props()

  const PADDING = 6
  /** Rows kept ready above and below. */
  const SPARE = 4

  let box: HTMLElement | null
  let width = $state(0)
  let view = $state(0)
  /** What the top edge shows, measured in the full list. */
  let top = $state(0)
  /** Where the scroll bar is, which differs from `top` in a very long list. */
  let bar = $state(0)
  let files = $state.raw<Row[]>([])
  let first = $state(0)

  const count = $derived(app.library.shown)
  const across = $derived(tile ? Math.max(1, Math.floor((width - 2 * PADDING) / tile)) : 1)
  const rowHeight = $derived(Math.max(1, Math.round(height((width - 2 * PADDING) / across))))
  const scale = $derived(new Scale(Math.ceil(count / across) * rowHeight + 2 * PADDING, view))
  const visible = $derived(Math.floor(top / rowHeight) * across)
  const from = $derived(Math.max(0, visible - SPARE * across))
  const wanted = $derived((Math.ceil(view / rowHeight) + 2 * SPARE + 1) * across)

  $effect(() => {
    columns = across
  })

  let asked = 0
  $effect(() => {
    void app.version
    const [start, amount, request] = [from, wanted, ++asked]
    if (!view) return
    api.rows(start, amount, visible).then((rows) => {
      if (request !== asked) return
      files = rows
      first = start
    })
  })

  /**
   * A tile stays with its file, so the next folder never shows under the pictures of the last one. Names that
   * are not valid text can look the same, so those files go by their number.
   */
  const key = (file: Row) => (file.path.includes('\uFFFD') ? file.id : file.path)

  let settle = 0
  $effect(() => () => clearTimeout(settle))
  function scrolled() {
    // The browser may report the last movement after the list has gone.
    if (!box) return
    const now = box.scrollTop
    const by = now - bar
    // Small movements are exact. Jumps come from dragging the scroll bar.
    top = Math.max(
      0,
      Math.min(scale.end, Math.abs(by) <= view * 1.5 && scale.shortened ? top + by : scale.toFull(now))
    )
    bar = now
    clearTimeout(settle)
    if (scale.shortened) settle = setTimeout(() => scrollTo(top), 160)
  }

  function scrollTo(position: number) {
    top = Math.max(0, Math.min(scale.end, position))
    if (!box) return
    box.scrollTop = scale.toBar(top)
    bar = box.scrollTop
  }

  // Keep the current file in sight when it changes or when the list is laid out anew.
  let shown = ''
  $effect(() => {
    const position = app.focus.position
    const key = `${position} ${across} ${app.focus.file?.path}`
    if (position === null || !view || key === shown) return
    shown = key
    const y = Math.floor(position / across) * rowHeight + PADDING
    if (y < top) scrollTo(y - PADDING)
    else if (y + rowHeight > top + view) scrollTo(y + rowHeight + PADDING - view)
  })
</script>

<div
  class="files"
  role="listbox"
  aria-label={label}
  aria-multiselectable={!!tile}
  tabindex="-1"
  bind:this={box}
  bind:clientWidth={width}
  bind:clientHeight={view}
  onscroll={scrolled}
>
  <div style:height="{scale.height}px">
    <div
      class="window"
      style:transform="translateY({Math.floor(first / across) * rowHeight + PADDING - top + bar}px)"
      style:grid-template-columns="repeat({across}, minmax(0, 1fr))"
      style:grid-auto-rows="{rowHeight}px"
    >
      {#each files as file, i (key(file))}
        {@render item(file, first + i)}
      {/each}
    </div>
  </div>
</div>

<style>
  .files {
    flex: 1;
    min-height: 0;
    /* Room for the scroll bar all the time. Its coming and going would change the size of the tiles. */
    overflow: hidden scroll;
    /* The browser must not move the list by itself when rows are replaced. */
    overflow-anchor: none;
    outline: 0;
  }
  .files > div {
    overflow: hidden;
  }
  .window {
    display: grid;
    padding: 0 6px;
  }
</style>
