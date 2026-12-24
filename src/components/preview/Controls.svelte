<!-- Everything around a playing video or sound, whichever player does the playing. -->
<script lang="ts">
  import { untrack, type Snippet } from 'svelte'
  import type { FileInfo, PlayerSetting, Playing } from '../../lib/api'
  import { app } from '../../lib/app.svelte'
  import { exporting } from '../../lib/exporting.svelte'
  import { clock } from '../../lib/format'
  import { keyName } from '../../lib/keys'
  import { exact } from '../../lib/time'
  import Icon from '../Icon.svelte'
  import Crop from './Crop.svelte'
  import Timeline from './Timeline.svelte'

  interface Props {
    file: FileInfo
    /** `null` until the player knows about the file. */
    now: Playing | null
    set: (name: PlayerSetting, value: number | boolean) => void
    children?: Snippet
  }
  const { file, now, set, children }: Props = $props()

  const SPEEDS = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 2, 3]

  /** Where the timeline is being held with the mouse. */
  let held = $state<number | null>(null)
  const playing = $derived(!!now && !now.paused && !now.ended)
  // The last picture starts a little before the end.
  const time = $derived(held ?? (now?.ended ? now.duration : (now?.time ?? 0)))
  const muted = $derived(app.settings.muted === true)
  const loop = $derived(app.settings.loop === true)

  /** The part to export. Playing stops at its end, so that one hears and sees what one gets. */
  const part = $derived(exporting.isTrimming && exporting.path === file.path ? exporting.part : null)
  const inPart = $derived(part !== null && time >= part.start && time <= part.end)
  /** Whoever goes behind the part looks for a better end, so it does not stop there. */
  let isBehind = false

  function goTo(time: number) {
    isBehind = part !== null && time > part.end
    set('time', time)
  }

  const restart = () => goTo(part?.start ?? 0)

  function toggle() {
    if (!now || cropping) return
    const pause = playing
    if (now.ended || (part && Math.abs(time - part.end) < 0.05)) restart()
    set('pause', pause)
  }

  $effect(() => {
    if (!part || !playing || isBehind || time < part.end) return
    if (loop) restart()
    else cut(part.end)
  })

  function cut(time: number) {
    if (playing) set('pause', true)
    goTo(time)
  }
  exporting.cut = cut

  // A menu is about what one sees when it opens, so the video waits for as long as that takes.
  let waiting = false
  const menu = $derived(app.menu?.file.path === file.path)
  $effect(() => {
    if (menu) {
      if (!untrack(() => playing)) return
      waiting = true
      set('pause', true)
    } else if (waiting) {
      waiting = false
      app.done().then(() => exporting.open || set('pause', false))
    }
  })

  let [width, height] = $state([0, 0])
  const size = $derived(exporting.path === file.path && exporting.isStill ? exporting.size : null)
  /** One chooses a part of a picture that stands still. */
  const cropping = $derived(size !== null && exporting.area !== null)
  $effect(() => {
    if (cropping && playing) set('pause', true)
  })

  /** Changes something that also counts for the next file. */
  function keep(name: PlayerSetting, value: number | boolean) {
    app.set(name, value)
    set(name, value)
  }

  function setVolume(value: number) {
    keep('volume', value)
    if (muted) keep('muted', false)
  }

  function skip(seconds: number) {
    if (now?.duration) goTo(Math.min(Math.max(time + seconds, 0), now.duration))
  }

  function key(e: KeyboardEvent) {
    const target = e.target as HTMLElement
    if (app.overlays || e.ctrlKey || e.metaKey || e.altKey || target.matches('input, select, textarea'))
      return
    const keys: Record<string, () => void> = {
      ' ': toggle,
      r: () => keep('loop', !loop),
      m: () => keep('muted', !muted)
    }
    if (e.shiftKey) Object.assign(keys, { ArrowLeft: () => skip(-5), ArrowRight: () => skip(5) })
    const action = keys[keyName(e)]
    // A focused button uses the space bar itself.
    if (!action || (e.key === ' ' && target.matches('button'))) return
    e.preventDefault()
    if (!e.repeat || e.shiftKey) action()
  }
</script>

<svelte:window onkeydown={key} />

<div class="player">
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="screen" onclick={toggle} bind:clientWidth={width} bind:clientHeight={height}>
    {#if !(now?.picture ?? file.kind === 'video')}<span class="mute">
        <Icon name="audio" size={72} weight={1.25} />
      </span>{/if}
    {@render children?.()}
    {#if cropping}<Crop area={exporting.area!} of={size!} place={[width, height]} enlarged />{/if}
  </div>
  <div class="below">
    <Timeline
      {file}
      {time}
      duration={now?.duration ?? 0}
      {part}
      seek={(time) => goTo((held = time))}
      release={() => (held = null)}
    />
    <div class="controls numbers">
      <button
        class="icon-button"
        onclick={toggle}
        disabled={cropping}
        title={playing ? 'Pause (Space)' : 'Play (Space)'}
      >
        <Icon name={playing ? 'pause' : 'play'} />
      </button>
      <span>
        {exporting.open ? exact(time, 1) : clock(time)}
        <span class="mute">of {clock(now?.duration ?? 0)}</span>
      </span>
      <span class="mute ellipsis hint">
        {inPart && exporting.isTrimmed ? 'Plays only the chosen part' : ''}
      </span>
      <button
        class={['icon-button', 'loop', { on: loop }]}
        onclick={() => keep('loop', !loop)}
        title="Loop (R)"
        aria-pressed={loop}
      >
        <Icon name="loop" />
      </button>
      <select
        aria-label="Speed"
        title="Speed"
        value={Number(app.settings.speed ?? 1)}
        onchange={(e) => {
          keep('speed', Number(e.currentTarget.value))
          // The keyboard goes back to the player.
          e.currentTarget.blur()
        }}
      >
        {#each SPEEDS as speed (speed)}<option value={speed}>{speed}×</option>{/each}
      </select>
      <button
        class="icon-button"
        onclick={() => keep('muted', !muted)}
        title={muted ? 'Sound on (M)' : 'Sound off (M)'}
      >
        <Icon name={muted ? 'muted' : 'volume'} />
      </button>
      <input
        class="volume"
        type="range"
        aria-label="Volume"
        min="0"
        max="100"
        value={muted ? 0 : Number(app.settings.volume ?? 100)}
        oninput={(e) => setVolume(e.currentTarget.valueAsNumber)}
      />
    </div>
  </div>
</div>

<style>
  .player {
    display: grid;
    grid-template: minmax(0, 1fr) auto / minmax(0, 1fr);
    min-width: 0;
    min-height: 0;
    container-type: inline-size;
  }
  .screen {
    position: relative;
    display: grid;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    place-items: center;
    min-height: 0;
  }
  .screen > :global(*) {
    grid-area: 1 / 1;
  }
  .below {
    display: grid;
    row-gap: 10px;
    min-width: 0;
    padding-top: 10px;
    background: var(--bg);
  }
  .controls {
    display: flex;
    align-items: center;
    gap: 8px;
    white-space: nowrap;
  }
  .hint {
    flex: 1;
    text-align: right;
  }
  select {
    flex: none;
    width: 74px;
    height: 30px;
    padding: 0 8px;
  }
  .volume {
    flex: none;
    width: 90px;
  }
  @container (width < 380px) {
    .volume {
      display: none;
    }
  }
</style>
