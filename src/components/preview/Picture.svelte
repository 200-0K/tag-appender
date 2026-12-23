<!-- The previous picture stays until there is something of the next one, so nothing flickers. -->
<script lang="ts">
  import { untrack } from 'svelte'
  import type { FileInfo } from '../../lib/api'
  import {
    drop,
    fullPicture,
    picture,
    quickPicture,
    release,
    type Picture as Loaded
  } from '../../lib/pictures'

  interface Props {
    file: FileInfo
    onsize: (size: { width: number; height: number }) => void
    onproblem: (path: string, text: string) => void
  }
  const { file, onsize, onproblem }: Props = $props()

  let box: HTMLElement
  let view: HTMLElement
  /** What is on screen: the file it belongs to, and whether it is only there until the picture is. */
  let shown = $state.raw<{ path: string; picture: Loaded; quick: boolean } | null>(null)
  let slow = $state(false)
  let close = $state(false)
  const path = $derived(file.path)

  function show(from: string, picture: Loaded, quick = false) {
    shown = { path: from, picture, quick }
    box.replaceChildren(picture.element)
    release()
    onsize(picture)
  }

  $effect(() => {
    const wanted = path
    let current = true
    close = false
    const patience = setTimeout(() => (slow = true), 250)
    const ready = untrack(() => picture(file))
    let done = false
    ready
      .then((found) => {
        done = true
        if (current && found) show(wanted, found)
      })
      .catch(() => current && onproblem(wanted, 'This picture cannot be shown.'))
      .finally(() => {
        clearTimeout(patience)
        if (current) slow = false
      })
    untrack(() => quickPicture(file)).then((found) => {
      if (!found) return
      if (current && !done) show(wanted, found, true)
      drop(found)
    })
    return () => {
      current = false
      clearTimeout(patience)
    }
  })

  // Looking closely starts with the picture that is there, and every pixel follows.
  $effect(() => {
    const fitted = shown
    if (!close || !fitted || fitted.path !== path || fitted.quick || !isReduced(fitted.picture)) return
    let full: Loaded | null = null
    let current = true
    fullPicture(untrack(() => file))
      .then((found) => {
        full = found
        if (!found) return
        if (current) box.replaceChildren(found.element)
        else drop(found)
      })
      // It stays as sharp as it is.
      .catch(() => {})
    return () => {
      current = false
      if (!full) return
      if (full.element.isConnected) box.replaceChildren(fitted.picture.element)
      drop(full)
    }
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
    close = !close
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
  class={['picture', { close, reduced: shown && isReduced(shown.picture) }]}
  style:--width="{shown?.picture.width ?? 0}px"
  style:--height="{shown?.picture.height ?? 0}px"
  data-path={shown?.path}
  data-quick={shown?.quick || undefined}
  onclick={toggle}
  title={close ? 'Fit to window' : 'Show at full size'}
>
  <span bind:this={box}></span>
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
  .picture :global(:is(img, canvas)) {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: scale-down;
  }
  .reduced :global(canvas) {
    object-fit: contain;
  }
  .close {
    display: grid;
    overflow: auto;
    cursor: zoom-out;
  }
  .close :global(:is(img, canvas)) {
    width: var(--width);
    height: var(--height);
    max-width: none;
    margin: auto;
    object-fit: fill;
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
