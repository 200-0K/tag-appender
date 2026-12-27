<!--
  Shows any number of files as rows or tiles. Only the visible ones exist. Many more are known on both sides of them, so
  scrolling does not have to wait for the core.
-->
<script lang="ts">
  import { tick, untrack, type Snippet } from 'svelte'
  import { api, type Row } from '../lib/api'
  import { app } from '../lib/app.svelte'
  import { missing, nearest, Scale, type Part } from '../lib/scroll'

  interface Props {
    /** Narrowest width of a tile. Leave it out for a single column. */
    tile?: number
    height: (columnWidth: number) => number
    label: string
    /** Gets the file, its position, and whether it only flies by. */
    item: Snippet<[Row, number, boolean]>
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
  let known = $state.raw<Part<Row>>({ first: 0, rows: [] })
  /** Too fast to see any pictures, so it is not worth making them. */
  let hurried = $state(false)

  const count = $derived(app.library.shown)
  const across = $derived(tile ? Math.max(1, Math.floor((width - 2 * PADDING) / tile)) : 1)
  const rowHeight = $derived(Math.max(1, Math.round(height((width - 2 * PADDING) / across))))
  const scale = $derived(new Scale(Math.ceil(count / across) * rowHeight + 2 * PADDING, view))
  const visible = $derived(Math.floor(top / rowHeight) * across)
  const from = $derived(Math.max(0, visible - SPARE * across))
  const wanted = $derived((Math.ceil(view / rowHeight) + 2 * SPARE + 1) * across)
  const files = $derived(nearest(known, from, wanted, count, across))
  const tall = $derived(Math.ceil(files.rows.length / across) * rowHeight + 2 * PADDING)
  /** Where it ends up by itself, as long as it does not have to stick to the edge. */
  const place = $derived(Math.floor(files.first / across) * rowHeight - top + bar)

  $effect(() => {
    columns = across
  })

  let reading = false
  let version = -1
  let last = ''
  /** Reads one part after the other until enough is known. Each one counts, even if the list has moved on. */
  async function read() {
    if (reading) return
    reading = true
    try {
      while (view) {
        const next = missing(version === app.version ? known : { first: 0, rows: [] }, from, wanted, count)
        // The list may have just become shorter, which is not known here yet. Asking again would not help.
        if (!next || last === (last = `${next} ${app.version}`)) break
        const newest = app.version
        known = { first: next[0], rows: await api.rows(...next) }
        version = newest
      }
    } finally {
      reading = false
    }
  }
  $effect(() => {
    void [app.version, from, wanted, count, view]
    untrack(read)
  })

  $effect(() => {
    void app.version
    if (!hurried) api.rowsOnScreen(from, wanted, visible)
  })

  /**
   * A tile stays with its file, so the next folder never shows under the pictures of the last one. Names that
   * are not valid text can look the same, so those files go by their number.
   */
  const key = (file: Row) => (file.path.includes('\uFFFD') ? file.id : file.path)

  let settle = 0
  let rest = 0
  $effect(() => () => [settle, rest].forEach(clearTimeout))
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
    if (Math.abs(by) > view / 5) hurried = true
    clearTimeout(rest)
    if (hurried) rest = setTimeout(() => (hurried = false), 80)
    clearTimeout(settle)
    if (scale.shortened) settle = setTimeout(() => scrollTo(top), 160)
  }

  function scrollTo(position: number) {
    top = Math.max(0, Math.min(scale.end, position))
    if (!box) return
    box.scrollTop = scale.toBar(top)
    bar = box.scrollTop
  }

  /** Where the row of a file begins, and how far that is above and below what can be seen. */
  function find(position: number, { across, rowHeight }: { across: number; rowHeight: number }) {
    const y = Math.floor(position / across) * rowHeight + PADDING
    return { y, above: top - y, below: y + rowHeight - top - view }
  }

  // When the tiles get another size, the same files stay in sight. If the current one is among them, that one above all.
  let before: { across: number; rowHeight: number } | null = null
  $effect(() => {
    const [was, now] = [before, { across, rowHeight }]
    before = now
    if (!was || (was.across === across && was.rowHeight === rowHeight)) return
    untrack(() => {
      const { position } = app.focus
      const at = position === null ? null : find(position, was)
      const share = rowHeight / across / (was.rowHeight / was.across)
      scrollTo((top - PADDING) * share + PADDING)
      if (at && at.above < was.rowHeight && at.below < was.rowHeight) reveal(position!)
    })
  })

  // Keep the current file in sight when it changes.
  let shown = ''
  $effect(() => {
    const position = app.focus.position
    // While the folder is read again, the list is too short for it, and scrolls up by itself.
    if (position === null || position >= count) return void (shown = '')
    const key = `${position} ${app.focus.file?.path}`
    if (!view || key === shown) return
    shown = key
    // The size may have been measured only just now. Until the page has the height that follows from it, it cannot
    // scroll that far.
    tick().then(() => reveal(position))
  })

  function reveal(position: number) {
    const { y, above, below } = find(position, { across, rowHeight })
    if (above <= 0 && below <= 0) return
    if (Math.max(above, below) > view) scrollTo(y - (view - rowHeight) / 2)
    else scrollTo(above > 0 ? y - PADDING : y + rowHeight + PADDING - view)
  }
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
    <!-- Not a margin of the window, because that would keep it from sticking to the lower edge. -->
    <div style:height="{Math.max(0, Math.min(place, scale.height - tall))}px"></div>
    <div
      class="window"
      style:inset-block="{Math.min(0, view - tall)}px"
      style:grid-template-columns="repeat({across}, minmax(0, 1fr))"
      style:grid-auto-rows="{rowHeight}px"
    >
      {#each files.rows as file, i (key(file))}
        {@render item(file, files.first + i, hurried)}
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
    /* Not `hidden`, because the window would stick to this box then. */
    overflow: clip;
  }
  /* It is taller than the view, and sticks to it with its far edge. So it never leaves the view empty, even if the web
     view scrolls faster than this can follow. */
  .window {
    position: sticky;
    display: grid;
    padding: 6px;
  }
</style>
