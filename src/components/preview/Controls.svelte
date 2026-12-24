<!-- Everything around a playing video or sound, whichever player does the playing. -->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import type { FileInfo, PlayerSetting, Playing } from '../../lib/api'
  import { app } from '../../lib/app.svelte'
  import { clock } from '../../lib/format'
  import { keyName } from '../../lib/keys'
  import Icon from '../Icon.svelte'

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

  export function toggle() {
    if (!now) return
    if (now.ended) set('time', 0)
    set('pause', playing)
  }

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
    if (now?.duration) set('time', Math.min(Math.max(time + seconds, 0), now.duration))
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
  <div class="screen" onclick={toggle}>
    {#if file.kind === 'audio' || now?.width === 0}<span class="mute">
        <Icon name="audio" size={72} weight={1.25} />
      </span>{/if}
    {@render children?.()}
  </div>
  <div class="controls numbers">
    <button class="icon-button" onclick={toggle} title={playing ? 'Pause (Space)' : 'Play (Space)'}>
      <Icon name={playing ? 'pause' : 'play'} />
    </button>
    <span>{clock(time)}</span>
    <input
      class="timeline"
      type="range"
      aria-label="Position"
      title="Back and forward 5 seconds with Shift+← →"
      min="0"
      max={now?.duration || 1}
      step="any"
      value={time}
      oninput={(e) => set('time', (held = e.currentTarget.valueAsNumber))}
      onchange={() => (held = null)}
    />
    <span class="mute length">{clock(now?.duration ?? 0)}</span>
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

<style>
  .player {
    display: grid;
    grid-template: minmax(0, 1fr) auto / minmax(0, 1fr);
    min-width: 0;
    min-height: 0;
    container-type: inline-size;
  }
  .screen {
    display: grid;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    place-items: center;
    min-height: 0;
  }
  .screen > :global(*) {
    grid-area: 1 / 1;
  }
  .controls {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-top: 8px;
  }
  input {
    flex: 1;
    min-width: 0;
    accent-color: var(--blue);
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
  /* In a small window, the timeline gets its own row. */
  @container (width < 500px) {
    .controls {
      flex-wrap: wrap;
      row-gap: 4px;
    }
    .timeline {
      order: -1;
      flex-basis: 100%;
    }
    .loop {
      margin-left: auto;
    }
  }
  @container (width < 380px) {
    .volume {
      display: none;
    }
  }
</style>
