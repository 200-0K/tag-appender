<!-- What just happened, right above the Tag button, with a way back. -->
<script lang="ts">
  import { app } from '../lib/app.svelte'
  import Icon from './Icon.svelte'

  const close = () => (app.toast = null)

  function act(what: 'undo' | 'show') {
    const action = app.toast?.[what]
    close()
    action?.()
  }
</script>

<div class="place" aria-live="polite">
  {#if app.toast}
    {const toast = $derived(app.toast)}
    <div class={['toast', { problem: toast.errors }]}>
      <p>{toast.text}</p>
      {#if toast.errors?.length}
        <button
          class="text-button"
          onclick={() => (app.dialog = { kind: 'errors', title: 'What went wrong', errors: toast.errors! })}
        >
          Details
        </button>
      {/if}
      {#if toast.show}
        <button class="text-button action" onclick={() => act('show')}>Show</button>
      {/if}
      {#if toast.undo}
        <button class="text-button action" onclick={() => act('undo')}>Undo</button>
      {/if}
      <button class="icon-button" title="Hide this message" onclick={close}>
        <Icon name="close" size={14} />
      </button>
    </div>
  {/if}
</div>

<style>
  .place {
    position: relative;
    flex: none;
  }
  .toast {
    position: absolute;
    right: 10px;
    bottom: 10px;
    left: 10px;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 4px 4px 4px 12px;
    border: 1px solid var(--line);
    border-radius: 9px;
    background: var(--raise);
    box-shadow: var(--shadow);
  }
  .problem {
    border-color: var(--red);
  }
  p {
    flex: 1;
    max-height: 160px;
    overflow: auto;
    padding: 4px 0;
    overflow-wrap: anywhere;
    white-space: pre-line;
  }
  .action {
    color: var(--blue);
    font-weight: 600;
  }
</style>
