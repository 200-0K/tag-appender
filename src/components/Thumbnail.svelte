<script lang="ts">
  import { url, type Row } from '../lib/api'
  import Icon from './Icon.svelte'

  const { file, icon = 16 }: { file: Row; icon?: number } = $props()

  let failed = $state('')
</script>

{#if failed !== file.path}
  <img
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
