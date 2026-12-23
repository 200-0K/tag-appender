<!--
  The frame of every dialog. Escape and the cancel button close it. The rest of the interface is switched off
  meanwhile (`inert`), except for the title bar, so that the window can still be moved and closed.
-->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import { app } from '../lib/app.svelte'
  import { keyName } from '../lib/keys'

  interface Props {
    title: string
    width?: number
    submit?: () => void
    children: Snippet
    buttons?: Snippet
  }
  const { title, width = 440, submit, children, buttons }: Props = $props()

  function show(node: HTMLDialogElement) {
    node.show()
    return app.cover()
  }
</script>

<svelte:window onkeydown={(e) => keyName(e) === 'Escape' && (app.dialog = null)} />

<div class="cover">
  <dialog {@attach show} aria-modal="true" style:width="{width}px" aria-label={title}>
    <form
      onsubmit={(e) => {
        e.preventDefault()
        submit?.()
      }}
    >
      <h1>{title}</h1>
      <div class="body">{@render children()}</div>
      {#if buttons}<footer>{@render buttons()}</footer>{/if}
    </form>
  </dialog>
</div>

<style>
  .cover {
    position: fixed;
    z-index: 30;
    inset: 0;
    display: grid;
    place-items: center;
    padding: var(--bar) 16px;
    background: #0007;
    pointer-events: none;
  }
  dialog {
    position: static;
    max-width: 100%;
    max-height: calc(100vh - 2 * var(--bar));
    padding: 0;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--panel);
    color: var(--text);
    box-shadow: var(--shadow);
    pointer-events: auto;
  }
  form {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    max-height: calc(100vh - 2 * var(--bar) - 2px);
  }
  h1 {
    padding: 18px 20px 10px;
    font-size: 15px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .body {
    display: grid;
    gap: 14px;
    padding: 0 20px 18px;
    overflow: auto;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding: 12px 20px;
    border-top: 1px solid var(--line);
  }
</style>
