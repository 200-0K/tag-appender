<!-- The sound of a video or sound file as waves, with the position in it, and with the part that will be exported. -->
<script lang="ts">
  import { untrack } from 'svelte'
  import type { FileInfo } from '../../lib/api'
  import { app } from '../../lib/app.svelte'
  import { exporting } from '../../lib/exporting.svelte'
  import { keyName } from '../../lib/keys'
  import { bars, exact } from '../../lib/time'
  import { listen } from '../../lib/waves'

  interface Props {
    file: FileInfo
    time: number
    /** 0 until it is known. */
    duration: number
    /** The part that is chosen, while one can choose it. */
    part: { start: number; end: number } | null
    seek: (time: number) => void
    /** The mouse has let go of the timeline. */
    release: () => void
  }
  const { file, time, duration, part, seek, release }: Props = $props()

  const HEIGHT = 40
  /** How wide a bar and the gap after it are. */
  const [BAR, GAP] = [2, 2]

  let width = $state(0)
  let levels = $state.raw<readonly number[]>([])
  /** Not from the file itself, which is another object after every step. */
  const path = $derived(file.path)
  const length = $derived(app.playing?.path === path ? duration : 0)

  $effect(() => {
    void path
    levels = []
    if (length > 0 && app.boot.clips) {
      return listen(
        untrack(() => file),
        length,
        (now) => (levels = now)
      )
    }
  })

  const waves = $derived.by(() => {
    const count = Math.floor(width / (BAR + GAP))
    return bars(levels, count)
      .map((level, at) => {
        // Where it is silent, there is still a line.
        const half = Math.max(0.5, (level * (HEIGHT - 10)) / 2)
        return `M${at * (BAR + GAP) + BAR / 2 + 1} ${HEIGHT / 2 - half}v${half * 2}`
      })
      .join('')
  })

  const percent = (time: number) => `${duration > 0 ? Math.min(time / duration, 1) * 100 : 0}%`

  let bar: HTMLElement
  let held: { side: 'start' | 'end'; from: number; x: number } | null = null

  function move(side: 'start' | 'end', to: number) {
    exporting.setPart({ [side]: to })
    exporting.cut(exporting.part[side])
  }

  function grab(e: PointerEvent & { currentTarget: HTMLElement }, side: 'start' | 'end') {
    if (e.button !== 0 || !part) return
    e.preventDefault()
    e.currentTarget.setPointerCapture(e.pointerId)
    e.currentTarget.focus({ focusVisible: false } as FocusOptions)
    held = { side, from: part[side], x: e.clientX }
  }

  function drag(e: PointerEvent) {
    if (held) move(held.side, held.from + ((e.clientX - held.x) / bar.clientWidth) * duration)
  }

  function letGo() {
    held = null
  }

  function key(e: KeyboardEvent & { currentTarget: HTMLElement }, side: 'start' | 'end') {
    const by = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[keyName(e)]
    if (!by || !part || e.ctrlKey || e.metaKey || e.altKey) return
    e.preventDefault()
    e.stopPropagation()
    move(side, part[side] + by * (e.shiftKey ? 1 : 0.1))
  }
</script>

<div
  class={['bar', { choosing: part }]}
  style:height="{HEIGHT}px"
  bind:this={bar}
  bind:clientWidth={width}
  style:--at={percent(time)}
>
  <svg viewBox="0 0 {Math.max(width, 1)} {HEIGHT}" preserveAspectRatio="none" aria-hidden="true">
    <path d={waves} />
    <path class="played" d={waves} />
  </svg>
  {#if part}
    <div class="part" style:left={percent(part.start)} style:right="calc(100% - {percent(part.end)})"></div>
  {/if}
  <input
    class="timeline"
    type="range"
    aria-label="Position"
    title="Back and forward 5 seconds with Shift+← →"
    min="0"
    max={duration || 1}
    step="any"
    value={time}
    oninput={(e) => seek(e.currentTarget.valueAsNumber)}
    onchange={release}
  />
  <span class="now"></span>
  {#if part}
    {#each ['start', 'end'] as const as side (side)}
      <div
        class={['handle', side]}
        role="slider"
        tabindex="0"
        aria-label={side === 'start' ? 'Start of the part' : 'End of the part'}
        aria-valuemin={0}
        aria-valuemax={duration}
        aria-valuenow={part[side]}
        aria-valuetext={exact(part[side])}
        title="{side === 'start' ? 'Start' : 'End'}. Drag it, or use the arrow keys"
        style:left={percent(part[side])}
        onpointerdown={(e) => grab(e, side)}
        onpointermove={drag}
        onpointerup={letGo}
        onpointercancel={letGo}
        onkeydown={(e) => key(e, side)}
      ></div>
    {/each}
  {/if}
</div>

<style>
  .bar {
    position: relative;
    border-radius: var(--round);
    background: var(--panel);
  }
  /* Room for the handles, which are beside the part. */
  .choosing {
    margin: 0 14px;
    border-radius: 0;
  }
  svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  path {
    fill: none;
    stroke: var(--edge);
    stroke-width: 2;
  }
  .played {
    stroke: var(--mute);
    clip-path: inset(0 calc(100% - var(--at)) 0 0);
  }
  input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    appearance: none;
    background: none;
    cursor: pointer;
  }
  /* The line below is drawn by itself, because a thumb never reaches the very ends. */
  input::-webkit-slider-thumb {
    appearance: none;
    width: 1px;
    height: 1px;
    opacity: 0;
  }
  .now {
    position: absolute;
    top: -3px;
    bottom: -3px;
    left: var(--at);
    width: 3px;
    margin-left: -1.5px;
    border-radius: 2px;
    background: var(--text);
    box-shadow: 0 0 0 1px var(--bg);
    pointer-events: none;
  }
  .part {
    position: absolute;
    top: 0;
    bottom: 0;
    border: solid var(--blue);
    border-width: 2px 0;
    background: var(--blue-soft);
  }
  .handle {
    position: absolute;
    top: 0;
    bottom: 0;
    display: grid;
    place-items: center;
    width: 14px;
    background: var(--blue);
    cursor: ew-resize;
    touch-action: none;
  }
  .handle::after {
    content: '';
    width: 2px;
    height: 14px;
    border-radius: 1px;
    background: var(--blue-text);
  }
  .start {
    margin-left: -14px;
    border-radius: var(--round) 0 0 var(--round);
  }
  .end {
    border-radius: 0 var(--round) var(--round) 0;
  }
</style>
