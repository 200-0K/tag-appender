<!-- Video and sound by the web view, for systems without the bundled player. -->
<script lang="ts">
  import { url, type FileInfo } from '../../lib/api'
  import { app } from '../../lib/app.svelte'

  interface Props {
    file: FileInfo
    onsize: (size: { width: number; height: number }) => void
    onproblem: (path: string, text: string) => void
  }
  const { file, onsize, onproblem }: Props = $props()

  function setUp(media: HTMLVideoElement) {
    media.volume = Number(app.settings.volume ?? 100) / 100
    media.muted = app.settings.muted === true
    media.onvolumechange = () => {
      if (media.volume * 100 !== app.settings.volume) app.set('volume', media.volume * 100)
      if (media.muted !== app.settings.muted) app.set('muted', media.muted)
    }
    media.onloadedmetadata = () => onsize({ width: media.videoWidth, height: media.videoHeight })
    media.onerror = () => onproblem(file.path, 'This file cannot be played here.')
    // Lets go of the file, so that it can be moved.
    return () => {
      media.onerror = null
      media.removeAttribute('src')
      media.load()
    }
  }
</script>

<!-- svelte-ignore a11y_media_has_caption, a11y_autoplay -->
<video
  src={app.boot.stream ? app.boot.stream + encodeURIComponent(file.path) : url(file.path, 'file')}
  controls
  autoplay
  {@attach setUp}
></video>

<style>
  video {
    width: 100%;
    height: 100%;
    outline: 0;
  }
</style>
