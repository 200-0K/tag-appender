<!-- What is in a layer. It is made when it comes into view, because a file can have hundreds of layers. -->
<script lang="ts">
  import { untrack } from 'svelte'
  import type { FileInfo, Size } from '../lib/api'
  import { drop, layerPicture } from '../lib/pictures'

  const { file, screen, layer }: { file: FileInfo; screen: Size; layer: number } = $props()

  const SIDE = 28

  function load(node: HTMLElement) {
    let ended = false
    let free = () => {}
    const seen = new IntersectionObserver(async ([entry]) => {
      if (!entry?.isIntersecting) return
      seen.disconnect()
      const picture = await untrack(() =>
        layerPicture(file, screen, layer, Math.round(SIDE * devicePixelRatio))
      )
      if (!picture) return
      free = () => drop(picture)
      if (ended) return free()
      node.replaceChildren(picture.element)
    })
    seen.observe(node)
    return () => {
      ended = true
      seen.disconnect()
      node.replaceChildren()
      free()
    }
  }
</script>

<span class="checks" {@attach load}></span>

<style>
  span {
    display: grid;
    place-items: center;
    flex: none;
    width: 28px;
    height: 21px;
    border-radius: 3px;
    background-size: 8px 8px;
    overflow: hidden;
  }
  span > :global(*) {
    width: 28px;
    height: 21px;
    object-fit: contain;
  }
</style>
