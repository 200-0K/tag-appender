<!-- The frame around the part of a picture that will be exported. It lies above the picture. -->
<script lang="ts">
  import type { Size } from '../../lib/api'
  import { drag, fitted, type Area, type Handle } from '../../lib/crop'
  import { exporting } from '../../lib/exporting.svelte'
  import { ratio } from '../../lib/exporting'
  import { keyName } from '../../lib/keys'

  interface Props {
    area: Area
    of: { width: number; height: number }
    /** The size of the place for the picture. */
    place: Size
    /** A small video fills its place, unlike a small picture. */
    enlarged?: boolean
  }
  const { area, of, place, enlarged = false }: Props = $props()

  const corners: Handle[] = ['nw', 'ne', 'sw', 'se']
  const sides: Handle[] = ['n', 'e', 's', 'w']

  const seen = $derived(fitted(of, { width: place[0], height: place[1] }, enlarged))
  const proportions = $derived(ratio(exporting.shape))
  const percent = (part: number, all: number) => `${(part / all) * 100}%`

  let held: { handle: Handle; x: number; y: number; area: Area } | null = null

  function grab(e: PointerEvent, handle: Handle) {
    if (e.button !== 0) return
    e.preventDefault()
    e.stopPropagation()
    const grabbed = e.currentTarget as HTMLElement
    grabbed.setPointerCapture(e.pointerId)
    // From now on, the arrow keys move it.
    grabbed.closest<HTMLElement>('.frame')!.focus()
    held = { handle, x: e.clientX, y: e.clientY, area }
  }

  function move(e: PointerEvent) {
    if (!held) return
    const [dx, dy] = [(e.clientX - held.x) / seen.scale, (e.clientY - held.y) / seen.scale]
    exporting.setArea(drag(held.area, held.handle, dx, dy, of, proportions))
  }

  function key(e: KeyboardEvent & { currentTarget: HTMLElement }) {
    // Once this is exported, the arrow keys go to the next file again.
    if (keyName(e) === 'Enter' || (keyName(e) === 's' && (e.ctrlKey || e.metaKey))) e.currentTarget.blur()
    const by = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[keyName(e)]
    if (!by) return
    e.preventDefault()
    e.stopPropagation()
    const far = e.shiftKey ? 10 : 1
    exporting.setArea(drag(area, 'move', by[0]! * far, by[1]! * far, of, proportions))
  }
</script>

{#snippet handle(at: Handle)}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <span
    class={['handle', at]}
    onpointerdown={(e) => grab(e, at)}
    onpointermove={move}
    onpointerup={() => (held = null)}
    onpointercancel={() => (held = null)}
  ></span>
{/snippet}

<div
  class="picture"
  style:left="{seen.x}px"
  style:top="{seen.y}px"
  style:width="{seen.width}px"
  style:height="{seen.height}px"
>
  <div class="dark">
    <div
      style:left={percent(area.x, of.width)}
      style:top={percent(area.y, of.height)}
      style:width={percent(area.width, of.width)}
      style:height={percent(area.height, of.height)}
    ></div>
  </div>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="frame"
    role="group"
    aria-label="Part to export"
    title="Drag to move it. The arrow keys move it by one pixel, with Shift by ten"
    tabindex="0"
    style:left={percent(area.x, of.width)}
    style:top={percent(area.y, of.height)}
    style:width={percent(area.width, of.width)}
    style:height={percent(area.height, of.height)}
    onpointerdown={(e) => grab(e, 'move')}
    onpointermove={move}
    onpointerup={() => (held = null)}
    onpointercancel={() => (held = null)}
    onkeydown={key}
  >
    {#each proportions === null ? [...sides, ...corners] : corners as at (at)}{@render handle(at)}{/each}
  </div>
</div>

<style>
  .picture {
    position: absolute;
    touch-action: none;
  }
  .dark {
    position: absolute;
    inset: 0;
    overflow: hidden;
  }
  .dark div {
    position: absolute;
    box-shadow: 0 0 0 100vmax #000000a6;
  }
  .frame {
    position: absolute;
    border: 1.5px solid #fff;
    outline-offset: 2px;
    /* Thirds. */
    background:
      linear-gradient(#ffffff40, #ffffff40) 33.3% 0 / 1px 100% no-repeat,
      linear-gradient(#ffffff40, #ffffff40) 66.6% 0 / 1px 100% no-repeat,
      linear-gradient(#ffffff40, #ffffff40) 0 33.3% / 100% 1px no-repeat,
      linear-gradient(#ffffff40, #ffffff40) 0 66.6% / 100% 1px no-repeat;
    cursor: move;
  }
  .handle {
    position: absolute;
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    margin: -12px;
  }
  .handle::after {
    content: '';
    width: 11px;
    height: 11px;
    border: 1.5px solid #00000080;
    border-radius: 50%;
    background: #fff;
  }
  .n,
  .s {
    left: 50%;
    cursor: ns-resize;
  }
  .e,
  .w {
    top: 50%;
    cursor: ew-resize;
  }
  .n,
  .nw,
  .ne {
    top: 0;
  }
  .s,
  .sw,
  .se {
    top: 100%;
  }
  .w,
  .nw,
  .sw {
    left: 0;
  }
  .e,
  .ne,
  .se {
    left: 100%;
  }
  .nw,
  .se {
    cursor: nwse-resize;
  }
  .ne,
  .sw {
    cursor: nesw-resize;
  }
</style>
