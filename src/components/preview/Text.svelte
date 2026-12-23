<script lang="ts">
  import { api, type FileInfo } from '../../lib/api'

  const { file }: { file: FileInfo } = $props()
  const content = $derived(api.readText(file.id))
</script>

<div class="text">
  {#await content then [text, more]}
    {#if !text}<p class="mute">This file is empty.</p>{/if}
    <pre dir="auto">{text}</pre>
    {#if more}<p class="mute">This is the beginning of the file. Open it to read the rest.</p>{/if}
  {:catch error}
    <p class="mute">{error}</p>
  {/await}
</div>

<style>
  .text {
    overflow: auto;
    padding: 14px 18px;
    border-radius: 8px;
    background: var(--panel);
    user-select: text;
  }
  pre {
    font:
      12.5px/1.55 'Cascadia Mono',
      Consolas,
      monospace;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  p {
    margin-top: 12px;
  }
</style>
