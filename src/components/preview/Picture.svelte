<!-- The previous picture stays until the next one is ready, so nothing flickers. -->
<script lang="ts">
  import type { FileInfo } from '../../lib/api'
  import { picture, release } from '../../lib/pictures'

  interface Props {
    file: FileInfo
    onsize: (size: { width: number; height: number }) => void
    onproblem: (path: string, text: string) => void
  }
  const { file, onsize, onproblem }: Props = $props()

  let box: HTMLElement
  let slow = $state(false)
  let actual = $state(false)
  const path = $derived(file.path)

  $effect(() => {
    const wanted = path
    const patience = setTimeout(() => (slow = true), 250)
    let current = true
    actual = false
    picture(file)
      .then((image) => {
        if (!current) return
        box.replaceChildren(image)
        release()
        onsize({ width: image.naturalWidth, height: image.naturalHeight })
      })
      .catch(() => current && onproblem(wanted, 'This picture cannot be shown.'))
      .finally(() => {
        clearTimeout(patience)
        if (current) slow = false
      })
    return () => {
      current = false
      clearTimeout(patience)
    }
  })
</script>

<button
  class={['picture', { actual }]}
  onclick={() => (actual = !actual)}
  title={actual ? 'Fit to window' : 'Show at full size'}
>
  <span bind:this={box}></span>
</button>
{#if slow}<div class="loading mute">Loading</div>{/if}

<style>
  .picture {
    display: block;
    width: 100%;
    height: 100%;
    overflow: hidden;
    outline-offset: 2px;
    cursor: zoom-in;
  }
  .picture span {
    display: contents;
  }
  .picture :global(img) {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: scale-down;
  }
  .actual {
    overflow: auto;
    cursor: zoom-out;
  }
  .actual :global(img) {
    width: auto;
    height: auto;
    margin: auto;
  }
  .loading {
    position: absolute;
    right: 0;
    bottom: 0;
    padding: 4px 10px;
    border-radius: 6px;
    background: var(--panel);
  }
</style>
