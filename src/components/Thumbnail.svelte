<script lang="ts">
  import { url, type Row } from '../lib/api'
  import Icon from './Icon.svelte'

  /** With `crop`, the picture fills its place. Otherwise all of it is shown. */
  const { file, icon = 16, crop = false }: { file: Row; icon?: number; crop?: boolean } = $props()

  let failed = $state('')
</script>

{#if failed !== file.path}
  <img
    class={{ crop }}
    src={url(file.path, 'thumb')}
    alt=""
    draggable="false"
    decoding="async"
    onerror={() => (failed = file.path)}
  />
{:else}
  <span><Icon name={file.kind} size={icon} weight={1.5} /></span>
{/if}

<style>
  img {
    width: 100%;
    height: 100%;
    object-fit: scale-down;
    display: block;
  }
  .crop {
    object-fit: cover;
  }
  span {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    color: var(--mute);
  }
</style>
