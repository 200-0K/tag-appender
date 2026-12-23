<script lang="ts">
  import { url, type Row } from '../lib/api'
  import Icon from './Icon.svelte'

  const { file, icon = 16 }: { file: Row; icon?: number } = $props()

  // Some pictures the web view shows cannot be made smaller, such as SVG. Those are used as they are.
  const sources = $derived([
    url(file.path, 'thumb'),
    ...(file.viewer === 'native' ? [url(file.path, 'file')] : [])
  ])
  let failed = $state({ path: '', times: 0 })
  const source = $derived(sources[failed.path === file.path ? failed.times : 0])
</script>

{#if source}
  <img
    src={source}
    alt=""
    draggable="false"
    decoding="async"
    onerror={() => (failed = { path: file.path, times: (failed.path === file.path ? failed.times : 0) + 1 })}
  />
{:else}
  <span><Icon name={file.kind} size={icon} weight={1.5} /></span>
{/if}

<style>
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  span {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    color: var(--mute);
  }
</style>
