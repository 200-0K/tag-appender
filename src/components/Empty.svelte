<!-- Says why there is nothing to see, and offers what helps. -->
<script lang="ts">
  import { app } from '../lib/app.svelte'
</script>

<div class="empty">
  {#if !app.workspace.folder}
    <h2>Choose a folder to start tagging</h2>
    <p class="mute">Tags are saved as small text files next to your files.</p>
    <button class="button primary" onclick={app.chooseFolder}>Choose a folder</button>
  {:else if app.library.scanning}
    <p class="mute reading">Reading the folder</p>
  {:else if app.library.total > 0}
    <h2>No file matches the filter</h2>
    <button class="button" onclick={app.clearFilter}>Show all files</button>
  {:else}
    <h2>
      {app.library.unreadable.length ? 'This folder could not be read' : 'There are no files in this folder'}
    </h2>
    <p class="mute">{app.workspace.folder}</p>
    <button class="button" onclick={app.chooseFolder}>Choose another folder</button>
  {/if}
</div>

<style>
  .empty {
    flex: 1;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 10px;
    padding: 24px;
    text-align: center;
  }
  h2 {
    font-size: 16px;
    font-weight: 600;
  }
  p {
    overflow-wrap: anywhere;
  }
  /* Most folders are read before anyone could read this. */
  .reading {
    animation: appear 0s 0.3s backwards;
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
</style>
