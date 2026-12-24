<!-- Video and sound by the web view, for systems without the bundled player. -->
<script lang="ts">
  import { untrack } from 'svelte'
  import { api, url, type FileInfo, type PlayerSetting } from '../../lib/api'
  import { app } from '../../lib/app.svelte'
  import Controls from './Controls.svelte'

  interface Props {
    file: FileInfo
    onsize: (size: { width: number; height: number }) => void
    onproblem: (path: string, text: string) => void
  }
  const { file, onsize, onproblem }: Props = $props()

  let media: HTMLVideoElement
  const now = $derived(app.playing?.path === file.path ? app.playing : null)
  /** Done here, because the web view of Linux stops after the first round of its own. */
  let loop = false

  function set(name: PlayerSetting, value: number | boolean) {
    if (name === 'pause') value ? media.pause() : media.play().catch(() => {})
    else if (name === 'time') media.currentTime = Number(value)
    else if (name === 'volume') media.volume = Number(value) / 100
    else if (name === 'muted') media.muted = value === true
    else if (name === 'loop') loop = value === true
    else media.playbackRate = media.defaultPlaybackRate = Number(value)
    // It counts from now on, and not only once the web view is done with it.
    if ((name === 'pause' || name === 'time') && untrack(() => now)) tell()
  }

  function tell() {
    const { currentTime: time, duration, paused, ended, videoWidth: width, videoHeight: height } = media
    const known = Number.isFinite(duration) ? duration : 0
    app.playing = {
      path: file.path,
      time,
      duration: known,
      paused,
      ended,
      seeks: 0,
      idle: false,
      picture: media.readyState ? width > 0 : null,
      width,
      height,
      error: null
    }
  }

  function setUp(node: HTMLVideoElement) {
    media = node
    const usual = { volume: 100, muted: false, loop: false, speed: 1 }
    // Only for the start. A change later must not set up everything again.
    const settings = untrack(() => $state.snapshot(app.settings))
    for (const name of ['volume', 'muted', 'loop', 'speed'] as const) {
      set(name, (settings[name] as number | boolean | undefined) ?? usual[name])
    }
    node.onloadedmetadata = () => {
      // By itself, the web view of Linux sometimes waits forever for more of the file.
      set('pause', false)
      tell()
      onsize({ width: node.videoWidth, height: node.videoHeight })
    }
    node.ondurationchange = node.onpause = node.onseeked = tell
    node.onended = () => {
      if (!loop) return tell()
      set('time', 0)
      set('pause', false)
    }
    let frame = 0
    const tick = () => {
      tell()
      if (!node.paused) frame = requestAnimationFrame(tick)
    }
    node.onplay = () => {
      cancelAnimationFrame(frame)
      tick()
    }
    node.onerror = () => onproblem(file.path, 'This file cannot be played here.')
    // Lets go of the file, so that it can be moved.
    return () => {
      cancelAnimationFrame(frame)
      node.onerror = null
      node.removeAttribute('src')
      node.load()
      api.stopPlayer()
    }
  }
</script>

<Controls {file} {now} {set}>
  <!-- svelte-ignore a11y_media_has_caption -->
  <video
    src={app.boot.stream ? app.boot.stream + encodeURIComponent(file.path) : url(file.path, 'file')}
    {@attach setUp}
  ></video>
</Controls>

<style>
  video {
    width: 100%;
    height: 100%;
  }
</style>
