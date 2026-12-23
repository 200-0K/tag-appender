<!-- For files without a preview of their own: the system's picture of them, or an icon. -->
<script lang="ts">
  import type { FileInfo } from '../../lib/api'
  import { app } from '../../lib/app.svelte'
  import Thumbnail from '../Thumbnail.svelte'

  const { file, message }: { file: FileInfo; message?: string } = $props()
</script>

<div class="details">
  <div class="picture"><Thumbnail file={{ ...file, viewer: 'details' }} icon={72} /></div>
  {#if message}<p class="mute">{message}</p>{/if}
  <button class="button" onclick={() => app.openFile()}>Open in its own app</button>
</div>

<style>
  .details {
    display: grid;
    align-content: center;
    justify-items: center;
    gap: 14px;
    min-height: 0;
  }
  .picture {
    width: min(360px, 60%);
    height: 240px;
  }
  /* Only an icon */
  .picture:has(:global(span)) {
    height: 90px;
  }
  .picture :global(img) {
    object-fit: contain;
  }
  p {
    max-width: 460px;
    text-align: center;
  }
</style>
