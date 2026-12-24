<!-- Video and sound by the bundled player, which draws its picture over the empty area above the controls. -->
<script lang="ts">
  import { untrack } from 'svelte'
  import { api, boundsOf, on, type FileInfo } from '../../lib/api'
  import { app } from '../../lib/app.svelte'
  import { exporting } from '../../lib/exporting.svelte'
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
  /** Sound may come with a cover picture. */
  const hasPicture = $derived(file.kind === 'video' || width > 0)
  const cropping = $derived(exporting.path === path && exporting.isStill && exporting.area !== null)
  /** The video lies above everything else in the window, so a picture of it takes its place meanwhile. */
  const covered = $derived(hasPicture && (app.overlays > 0 || cropping))
  let hidden = $state(false)
  let still = $state<string | null>(null)
  const visible = $derived(hasPicture && !(covered && hidden))

  function show(picture: string | null) {
    if (still) URL.revokeObjectURL(still)
    still = picture
  }

  let taking = false
  /** Shows what the video shows. While it plays, one picture is enough, otherwise it follows the timeline. */
  async function takePicture() {
    if (taking) return
    taking = true
    let taken = NaN
    while (covered && (!hidden || (now?.paused && now.time !== taken))) {
      const from = path
      taken = now?.time ?? 0
      const shown = api.playerView(cropping).then(async (picture) => {
        const image = new Image()
        image.src = URL.createObjectURL(new Blob([picture]))
        await image.decode()
        if (from === path) show(image.src)
      })
      // A menu does not wait for long.
      await Promise.race([shown.catch(() => {}), new Promise((done) => setTimeout(done, 400))])
      hidden = covered
    }
    taking = false
  }

  $effect(() => {
    void now?.time
    if (covered) takePicture()
    else hidden = false
  })

  async function place() {
    await api.playerBounds(visible ? boundsOf(screen) : null)
    // Only now is the video there again.
    if (!covered) show(null)
  }
  const open = (file: FileInfo) => api.play(file).catch((e) => onproblem(file.path, String(e)))

  // Only another file starts from the beginning, not news about this one, such as a bookmark.
  $effect(() => {
    void path
    untrack(() => {
      show(null)
      hidden = false
      open(file)
    })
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
    const events = [
      on('tap', () => controls.toggle()),
      on('menu', ([x, y]) => {
        const place = node.getBoundingClientRect()
        app.menu = { at: { x: place.x + x / devicePixelRatio, y: place.y + y / devicePixelRatio }, file }
      })
    ]
    return () => {
      sized.disconnect()
      removeEventListener('resize', place)
      events.forEach((event) => event.then((stop) => stop()))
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
    if (name === 'pause' && now?.idle) return open(file)
    // It counts from now on, and not only once the player has heard of it.
    if (now && name === 'pause') app.playing = { ...now, paused: value === true }
    if (now && name === 'time') {
      app.playing = { ...now, time: Number(value), ended: false, seeks: now.seeks + 1 }
    }
    api.playerSet(name, value)
  }}
>
  <div class="area" {@attach follow}>
    {#if still}<img src={still} alt="" />{/if}
  </div>
</Controls>

<style>
  .area {
    width: 100%;
    height: 100%;
    overflow: hidden;
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
</style>
