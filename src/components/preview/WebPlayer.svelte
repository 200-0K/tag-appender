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
      asked: 0,
      idle: false,
      picture: media.readyState ? width > 0 : null,
      width,
      height,
      error: null
    }
  }

  /**
   * Whether there is something to play from here on. The web view of Linux sometimes does not notice that it has
   * arrived, and would wait forever. Only a new start wakes it up.
   */
  function hasMore() {
    const { buffered, currentTime, duration, ended } = media
    if (ended) return false
    const wanted = Math.min(duration, currentTime + 2) - 0.1
    return [...Array(buffered.length).keys()].some(
      // Some files begin a little later than at 0.
      (i) => buffered.start(i) <= currentTime + 0.1 && buffered.end(i) > wanted
    )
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
    let last = { time: -1, at: 0 }
    const tick = (at = performance.now()) => {
      tell()
      if (node.paused) return
      if (node.currentTime !== last.time) last = { time: node.currentTime, at }
      else if (at - last.at > 500 && hasMore()) {
        node.pause()
        set('pause', false)
      }
      frame = requestAnimationFrame(tick)
    }
    node.onplay = () => {
      cancelAnimationFrame(frame)
      last.time = -1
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
