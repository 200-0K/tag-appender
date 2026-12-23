<!-- Controls for the bundled player, which draws its picture over the empty area above them. -->
<script lang="ts">
  import { api, type Bounds, type FileInfo } from '../../lib/api'
  import { app } from '../../lib/app.svelte'
  import { clock } from '../../lib/format'
  import Icon from '../Icon.svelte'

  interface Props {
    file: FileInfo
    onsize: (size: { width: number; height: number }) => void
    onproblem: (path: string, text: string) => void
  }
  const { file, onsize, onproblem }: Props = $props()

  let screen: HTMLElement
  const path = $derived(file.path)
  const now = $derived(app.playing?.path === path ? app.playing : null)
  const covered = $derived(app.overlays > 0)
  const volume = $derived(now?.muted ? 0 : (now?.volume ?? 100))

  function bounds(): Bounds {
    const box = screen.getBoundingClientRect()
    const real = (n: number) => Math.round(n * devicePixelRatio)
    return { x: real(box.x), y: real(box.y), width: real(box.width), height: real(box.height) }
  }

  $effect(() => {
    const [id, wanted] = [file.id, path]
    api.play(id, bounds()).catch((e) => onproblem(wanted, String(e)))
  })

  // Files with sound only, and errors, have no picture that could cover something.
  $effect(() => {
    if (now?.error) onproblem(now.path, now.error)
    else if (now?.width) onsize({ width: now.width, height: now.height })
  })

  $effect(() => {
    api.playerBounds(covered ? null : bounds())
  })

  function follow(node: HTMLElement) {
    screen = node
    const place = () => app.overlays === 0 && api.playerBounds(bounds())
    const sized = new ResizeObserver(place)
    sized.observe(node)
    addEventListener('resize', place)
    return () => {
      sized.disconnect()
      removeEventListener('resize', place)
      api.stopPlayer()
    }
  }

  function toggle() {
    if (!now) return
    if (now.ended) api.playerSet('time-pos', 0)
    api.playerSet('pause', now.ended ? false : !now.paused)
  }

  function setVolume(value: number) {
    api.playerSet('volume', value)
    app.set('volume', value)
    if (now?.muted) mute(false)
  }

  function mute(muted: boolean) {
    api.playerSet('mute', muted)
    app.set('muted', muted)
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key !== ' ' || app.overlays || (e.target as HTMLElement).matches('input, button, textarea')) return
    e.preventDefault()
    toggle()
  }}
/>

<div class="player">
  <div class="screen" {@attach follow}>
    {#if file.kind === 'audio'}<span class="mute"><Icon name="audio" size={72} weight={1.25} /></span>{/if}
  </div>
  <div class="controls numbers">
    <button
      class="icon-button"
      onclick={toggle}
      title={now?.paused || now?.ended ? 'Play (Space)' : 'Pause (Space)'}
    >
      <Icon name={now?.paused || now?.ended ? 'play' : 'pause'} />
    </button>
    <span>{clock(now?.time ?? 0)}</span>
    <input
      type="range"
      aria-label="Position"
      min="0"
      max={now?.duration || 1}
      step="0.1"
      value={now?.time ?? 0}
      oninput={(e) => api.playerSet('time-pos', e.currentTarget.valueAsNumber)}
    />
    <span class="mute">{clock(now?.duration ?? 0)}</span>
    <button
      class="icon-button"
      onclick={() => mute(!now?.muted)}
      title={now?.muted ? 'Sound on' : 'Sound off'}
    >
      <Icon name={now?.muted ? 'muted' : 'volume'} />
    </button>
    <input
      class="volume"
      type="range"
      aria-label="Volume"
      min="0"
      max="100"
      value={volume}
      oninput={(e) => setVolume(e.currentTarget.valueAsNumber)}
    />
  </div>
</div>

<style>
  .player {
    display: grid;
    grid-template-rows: minmax(0, 1fr) 40px;
    min-height: 0;
  }
  .screen {
    display: grid;
    place-items: center;
    min-height: 0;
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
  .volume {
    flex: none;
    width: 90px;
  }
</style>
