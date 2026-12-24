<!--
  Video and sound by the bundled player. Its picture is in a window of its own below the page, so the page leaves out its
  background there.
-->
<script lang="ts">
  import { untrack } from 'svelte'
  import { api, boundsOf, type FileInfo } from '../../lib/api'
  import { app } from '../../lib/app.svelte'
  import Controls from './Controls.svelte'

  interface Props {
    file: FileInfo
    onsize: (size: { width: number; height: number }) => void
    onproblem: (path: string, text: string) => void
  }
  const { file, onsize, onproblem }: Props = $props()

  let screen: HTMLElement
  const path = $derived(file.path)
  const now = $derived(app.playing?.path === path ? app.playing : null)
  const visible = $derived(now?.picture ?? file.kind === 'video')

  const place = () => api.playerBounds(visible ? boundsOf(screen) : null)
  const open = (file: FileInfo) => api.play(file).catch((e) => onproblem(file.path, String(e)))

  // Only another file starts from the beginning, not news about this one, such as a bookmark.
  $effect(() => {
    void path
    untrack(() => open(file))
  })

  $effect(() => {
    if (now?.error) onproblem(now.path, now.error)
    else if (now?.width) onsize({ width: now.width, height: now.height })
  })

  // Moving a file hides the video, so the next one has to be placed again.
  $effect(() => {
    void path
    place()
  })

  function follow(node: HTMLElement) {
    screen = node
    const sized = new ResizeObserver(place)
    sized.observe(node)
    addEventListener('resize', place)
    return () => {
      sized.disconnect()
      removeEventListener('resize', place)
      api.stopPlayer()
    }
  }
</script>

<Controls
  {file}
  {now}
  set={(name, value) => {
    // It was let go of to move it, but that did not work.
    if (name === 'pause' && now?.idle) return open(file)
    // It counts from now on, and not only once the player has heard of it.
    if (now && name === 'pause') app.playing = { ...now, paused: value === true, asked: now.asked + 1 }
    if (now && name === 'time') {
      app.playing = { ...now, time: Number(value), ended: false, asked: now.asked + 1 }
    }
    api.playerSet(name, value)
  }}
>
  <div class={['area', { visible }]} {@attach follow}></div>
</Controls>

<style>
  .area {
    width: 100%;
    height: 100%;
  }
  .area:not(.visible) {
    background: var(--bg);
  }
  /* Whatever is beside the video has a colour of its own. */
  :global(body:has(.area)) {
    background: none;
  }
</style>
