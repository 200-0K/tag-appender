<!-- Minimize, maximize and close. The window has no frame of its own, because the header is the title bar. -->
<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window'
  import { onMount } from 'svelte'
  import { api, boundsOf, on } from '../lib/api'
  import Icon from './Icon.svelte'

  const frame = getCurrentWindow()
  let maximize: HTMLElement
  let maximized = $state(false)
  let over = $state(false)

  async function look() {
    maximized = await frame.isMaximized()
    const { x, y, width, height } = boundsOf(maximize)
    // The top edge changes the height of the window, unless it fills the screen.
    const edge = maximized ? 0 : Math.round(6 * devicePixelRatio)
    api.maximizeButton({ x, y: y + edge, width, height: height - edge })
  }

  onMount(() => {
    look()
    // On a small screen the page keeps its size when the window is maximized, so the window has to tell.
    const resized = frame.onResized(look)
    // Windows keeps the mouse to itself here, to offer its window layouts.
    const told = on('maximize', (what) => {
      over = what === 'over'
      if (what === 'click') frame.toggleMaximize()
    })
    return () => {
      resized.then((stop) => stop())
      told.then((stop) => stop())
    }
  })
</script>

<svelte:window onresize={look} />

<div class="window-buttons">
  <button tabindex="-1" title="Minimize" onclick={() => frame.minimize()}>
    <Icon name="minus" weight={1.5} />
  </button>
  <button
    bind:this={maximize}
    class={{ over }}
    tabindex="-1"
    title={maximized ? 'Restore' : 'Maximize'}
    onclick={() => frame.toggleMaximize()}
  >
    <Icon name={maximized ? 'restore' : 'maximize'} size={14} weight={1.5} />
  </button>
  <button class="close" tabindex="-1" title="Close" onclick={() => frame.close()}>
    <Icon name="close" weight={1.5} />
  </button>
</div>

<style>
  .window-buttons {
    position: fixed;
    z-index: 40;
    top: 0;
    right: 0;
    display: flex;
    height: var(--bar);
  }
  button {
    display: grid;
    place-items: center;
    width: 46px;
    color: var(--mute);
  }
  button:hover,
  .over {
    background: var(--raise);
    color: var(--text);
  }
  .close:hover {
    background: #c42b1c;
    color: #fff;
  }
</style>
