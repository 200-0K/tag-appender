<!--
  The previous picture stays for a moment until there is something of the next one, so nothing flickers. If that takes
  longer, it goes away, because nobody should tag a file by the picture of another one.
-->
<script lang="ts">
  import { untrack } from 'svelte'
  import type { FileInfo, Size } from '../../lib/api'
  import { lookClosely } from '../../lib/closeup'
  import { drawn, drop, picture, quickPicture, release, type Picture as Loaded } from '../../lib/pictures'

  interface Props {
    file: FileInfo
    /** The size of the place for it, in real pixels. */
    screen: Size
    /** How to draw a picture with layers, if not like it was saved. */
    looks?: readonly number[] | null
    /** Keeps all of it in view. */
    fit?: boolean
    /** Shows where it is transparent. */
    checks?: boolean
    onsize: (size: { width: number; height: number }) => void
    onproblem: (path: string, text: string) => void
    /** The layers could not be drawn. */
    onlayers?: (error: unknown) => void
  }
  const {
    file,
    screen,
    looks = null,
    fit = false,
    checks = false,
    onsize,
    onproblem,
    onlayers = () => {}
  }: Props = $props()

  let box: HTMLElement
  let view: HTMLElement
  let parts: HTMLElement
  /** What is on screen: the file it belongs to, and whether it is only there until the picture is. */
  let shown = $state.raw<{
    path: string
    picture: Loaded
    quick: boolean
    looks: readonly number[] | null
  } | null>(null)
  let slow = $state(false)
  let wantsClose = $state(false)
  const close = $derived(wantsClose && !fit)
  const path = $derived(file.path)

  function show(from: string, picture: Loaded, looks: readonly number[] | null, quick = false) {
    shown = { path: from, picture, quick, looks }
    picture.element.classList.toggle('checks', checks)
    box.replaceChildren(picture.element)
    release()
    onsize(picture)
  }

  function clear() {
    shown = null
    box.replaceChildren()
    release()
  }

  $effect(() => {
    void path
    wantsClose = false
  })

  $effect(() => {
    const [wanted, drawing] = [path, looks]
    let current = true
    const patience = setTimeout(() => {
      slow = true
      if (shown && shown.path !== wanted) clear()
    }, 250)
    const ready = untrack(() => (drawing ? drawn(file, screen, drawing) : picture(file)))
    let done = false
    ready
      .then((found) => {
        done = true
        if (!found) return
        // While a slider moves, this one is late, but still newer than what is on screen.
        const late = drawing && looks && path === wanted
        if (current || late) show(wanted, found, drawing)
        // It is only for now, while the picture itself may be needed again.
        if (drawing) drop(found)
      })
      .catch((error) => {
        if (!current) return
        if (drawing) onlayers(error)
        else onproblem(wanted, 'This picture cannot be shown.')
      })
      .finally(() => {
        clearTimeout(patience)
        if (current) slow = false
      })
    if (!drawing && untrack(() => shown?.path) !== wanted) {
      untrack(() => quickPicture(file)).then((found) => {
        if (!found) return
        if (current && !done) show(wanted, found, null, true)
        drop(found)
      })
    }
    return () => {
      current = false
      clearTimeout(patience)
    }
  })

  // Looking closely starts with the picture that is there, and every pixel follows.
  $effect(() => {
    if (!close || !shown || shown.path !== path || shown.quick || !isReduced(shown.picture)) return
    return lookClosely(
      untrack(() => file),
      shown.picture,
      view,
      parts,
      shown.looks ?? undefined
    )
  })

  const isReduced = ({ element, width }: Loaded) =>
    element instanceof HTMLCanvasElement && element.width < width

  /** Keeps the spot that was clicked under the pointer. */
  function toggle(event: MouseEvent) {
    const element = box.firstElementChild
    if (!element || !shown) return
    const { left, top, width, height } = element.getBoundingClientRect()
    const scale = Math.min(width / shown.picture.width, height / shown.picture.height, 1)
    const spot = (at: number, start: number, room: number, side: number) =>
      (at - start - (room - side * scale) / 2) / scale
    const x = spot(event.clientX, left, width, shown.picture.width)
    const y = spot(event.clientY, top, height, shown.picture.height)
    wantsClose = !close
    if (!close) return
    // A press of the space bar has no position. Then the middle comes into view.
    const byKey = event.detail === 0
    const area = view.getBoundingClientRect()
    requestAnimationFrame(() => {
      if (byKey) {
        view.scrollLeft = (view.scrollWidth - area.width) / 2
        view.scrollTop = (view.scrollHeight - area.height) / 2
      } else {
        view.scrollLeft = x - (event.clientX - area.left)
        view.scrollTop = y - (event.clientY - area.top)
      }
    })
  }
</script>

<button
  bind:this={view}
  class={['picture', { close, checked: checks, reduced: shown && isReduced(shown.picture) }]}
  style:--width="{shown?.picture.width ?? 0}px"
  style:--height="{shown?.picture.height ?? 0}px"
  style:--ratio={shown ? shown.picture.width / shown.picture.height : 1}
  data-path={shown?.path}
  data-quick={shown?.quick || undefined}
  data-looks={shown?.looks || undefined}
  onclick={toggle}
  title={close ? 'Fit to window' : 'Show at full size'}
>
  <span class="whole">
    <span class="fitted" bind:this={box}></span>
    <span class="parts" bind:this={parts}></span>
  </span>
</button>
{#if slow}<div class="loading mute">Loading</div>{/if}

<style>
  .picture {
    display: block;
    width: 100%;
    height: 100%;
    overflow: hidden;
    outline-offset: 2px;
    cursor: zoom-in;
  }
  .picture span {
    display: contents;
  }
  .fitted > :global(*) {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: scale-down;
  }
  .reduced .fitted > :global(*) {
    object-fit: contain;
  }
  /* Exactly as large as the picture, because the squares would show beside it. */
  .checked {
    display: grid;
    place-items: center;
    container-type: size;
  }
  .checked .fitted > :global(*) {
    width: min(var(--width), 100cqw, 100cqh * var(--ratio));
    height: auto;
    aspect-ratio: var(--ratio);
  }
  .close {
    display: grid;
    overflow: auto;
    cursor: zoom-out;
  }
  .close .whole {
    position: relative;
    display: block;
    width: var(--width);
    height: var(--height);
    margin: auto;
  }
  .close .fitted > :global(*) {
    width: 100%;
    height: 100%;
    object-fit: fill;
  }
  .close .parts {
    position: absolute;
    inset: 0;
    display: block;
  }
  /* They must hide what is below them where they are transparent. */
  .parts > :global(*) {
    background: var(--bg);
  }
  .checked .parts > :global(*) {
    background: repeating-conic-gradient(var(--check) 0 25%, var(--bg) 0 50%) 0 0 / 16px 16px;
  }
  .loading {
    position: absolute;
    right: 0;
    bottom: 0;
    padding: 4px 10px;
    border-radius: 6px;
    background: var(--panel);
  }
</style>
