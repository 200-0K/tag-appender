<!-- Video and sound by the bundled player, which draws its picture over the empty area above the controls. -->
<script lang="ts">
  import { untrack } from 'svelte'
  import { api, boundsOf, on, type FileInfo } from '../../lib/api'
  import { app } from '../../lib/app.svelte'
  import Controls from './Controls.svelte'

  interface Props {
    file: FileInfo
    onsize: (size: { width: number; height: number }) => void
    onproblem: (path: string, text: string) => void
  }
  const { file, onsize, onproblem }: Props = $props()

  let screen: HTMLElement
  let controls: Controls
  const path = $derived(file.path)
  const now = $derived(app.playing?.path === path ? app.playing : null)
  const width = $derived(now?.width ?? 0)
  const height = $derived(now?.height ?? 0)
  /** The video lies above everything else in the window. Sound may come with a cover picture. */
  const visible = $derived(app.overlays === 0 && (file.kind === 'video' || width > 0))

  const place = () => api.playerBounds(visible ? boundsOf(screen) : null)
  const open = (id: number, wanted: string) => api.play(id).catch((e) => onproblem(wanted, String(e)))

  // Only another file starts from the beginning, not news about this one, such as a bookmark.
  $effect(() => {
    const wanted = path
    untrack(() => open(file.id, wanted))
  })

  $effect(() => {
    if (now?.error) onproblem(now.path, now.error)
    else if (width) onsize({ width, height })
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
    const tapped = on('tap', () => controls.toggle())
    return () => {
      sized.disconnect()
      removeEventListener('resize', place)
      tapped.then((stop) => stop())
      api.stopPlayer()
    }
  }
</script>

<Controls
  bind:this={controls}
  {file}
  {now}
  set={(name, value) => {
    // It was let go of to move it, but that did not work.
    if (name === 'pause' && now?.idle) open(file.id, path)
    else api.playerSet(name, value)
  }}
>
  <div class="area" {@attach follow}></div>
</Controls>

<style>
  .area {
    width: 100%;
    height: 100%;
  }
</style>
