<!-- The frame of every dialog. Escape and the cancel button close it. -->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import { app } from '../lib/app.svelte'

  interface Props {
    title: string
    width?: number
    submit?: () => void
    children: Snippet
    buttons?: Snippet
  }
  const { title, width = 440, submit, children, buttons }: Props = $props()

  function show(node: HTMLDialogElement) {
    app.overlays++
    node.showModal()
    return () => void app.overlays--
  }
  const close = () => (app.dialog = null)
</script>

<dialog {@attach show} onclose={close} style:width="{width}px" aria-label={title}>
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

<style>
  dialog {
    max-width: calc(100vw - 32px);
    max-height: calc(100vh - 32px);
    margin: auto;
    padding: 0;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--panel);
    color: var(--text);
    box-shadow: var(--shadow);
  }
  dialog::backdrop {
    background: #0007;
  }
  form {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    max-height: calc(100vh - 34px);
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
