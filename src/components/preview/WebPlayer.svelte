<!-- Video and sound by the web view, for systems without the bundled player. -->
<script lang="ts">
  import { untrack } from 'svelte'
  import { url, type FileInfo, type PlayerSetting, type Playing } from '../../lib/api'
  import { app } from '../../lib/app.svelte'
  import Controls from './Controls.svelte'

  interface Props {
    file: FileInfo
    onsize: (size: { width: number; height: number }) => void
    onproblem: (path: string, text: string) => void
  }
  const { file, onsize, onproblem }: Props = $props()

  let media: HTMLVideoElement
  let now = $state.raw<Playing | null>(null)
  /** Done here, because the web view of Linux stops after the first round of its own. */
  let loop = false

  function set(name: PlayerSetting, value: number | boolean) {
    if (name === 'pause') value ? media.pause() : media.play().catch(() => {})
    else if (name === 'time') media.currentTime = Number(value)
    else if (name === 'volume') media.volume = Number(value) / 100
    else if (name === 'muted') media.muted = value === true
    else if (name === 'loop') loop = value === true
    else media.playbackRate = media.defaultPlaybackRate = Number(value)
  }

  function tell() {
    const { currentTime: time, duration, paused, ended, videoWidth: width, videoHeight: height } = media
    const known = Number.isFinite(duration) ? duration : 0
    now = { path: file.path, time, duration: known, paused, ended, idle: false, width, height, error: null }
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
    }
  }
</script>

<Controls {file} {now} {set}>
  <!-- svelte-ignore a11y_media_has_caption, a11y_autoplay -->
  <video
    src={app.boot.stream ? app.boot.stream + encodeURIComponent(file.path) : url(file.path, 'file')}
    autoplay
    {@attach setUp}
  ></video>
</Controls>

<style>
  video {
    width: 100%;
    height: 100%;
  }
</style>
