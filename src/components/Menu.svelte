<!-- A small panel that opens from a button, or at the mouse for right clicks. -->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import { app } from '../lib/app.svelte'
  import type { Place } from '../lib/menu'
  import { keyName } from '../lib/keys'

  interface Props {
    at: Place | null
    close: () => void
    width?: number
    /** Keeps the panel open when an item is clicked. */
    stay?: boolean
    children: Snippet
  }
  const { at, close, width = 230, stay = false, children }: Props = $props()

  /** Keeps the panel inside the window, on top of everything, and closes it on a click elsewhere. */
  function open(node: HTMLElement) {
    const before = document.activeElement
    const place = () => {
      const { width, height } = node.getBoundingClientRect()
      node.style.left = `${Math.max(6, Math.min(at!.x, innerWidth - width - 6))}px`
      node.style.top = `${Math.max(6, Math.min(at!.y, innerHeight - height - 6))}px`
    }
    place()
    const sized = new ResizeObserver(place)
    sized.observe(node)
    const uncover = app.cover()
    // Its button closes the panel itself. Closing it here too would make the button open it again.
    const outside = (e: Event) => [node, at?.button].some((own) => own?.contains(e.target as Node)) || close()
    const key = (e: KeyboardEvent) => {
      const by = { ArrowDown: 1, ArrowUp: -1 }[keyName(e)]
      if (by && !(e.target as HTMLElement).matches('input')) {
        const items = [...node.querySelectorAll<HTMLElement>('.item:not(:disabled)')]
        const now = items.indexOf(document.activeElement as HTMLElement)
        // Before the first one comes the last one.
        items.at(now < 0 && by < 0 ? -1 : (now + by) % items.length)?.focus()
      } else if (keyName(e) === 'Escape') close()
      else return
      e.preventDefault()
      e.stopPropagation()
    }
    node.querySelector<HTMLElement>('input, button')?.focus({ focusVisible: false } as FocusOptions)
    // The click that opened the panel is still on its way.
    const timer = setTimeout(() => addEventListener('pointerdown', outside, true))
    addEventListener('keydown', key, true)
    addEventListener('blur', close)
    return () => {
      uncover()
      sized.disconnect()
      clearTimeout(timer)
      removeEventListener('pointerdown', outside, true)
      removeEventListener('keydown', key, true)
      removeEventListener('blur', close)
      if (before instanceof HTMLElement && node.contains(document.activeElement)) before.focus()
    }
  }
</script>

{#if at}
  <!-- Runs after the item's own handler. Items are buttons, so the keyboard clicks them too. -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div
    class="menu"
    role="menu"
    tabindex="-1"
    style:width="{width}px"
    onclick={(e) => !stay && (e.target as HTMLElement).closest('.item') && close()}
    {@attach open}
  >
    {@render children()}
  </div>
{/if}

<style>
  .menu {
    position: fixed;
    z-index: 20;
    max-height: calc(100vh - 12px);
    overflow: auto;
    padding: 6px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--panel);
    box-shadow: var(--shadow);
  }
  .menu :global(.item) {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 32px;
    padding: 0 10px;
    border-radius: 6px;
    text-align: left;
  }
  .menu :global(.item:hover:not(:disabled)),
  .menu :global(.item:focus-visible) {
    background: var(--raise);
  }
  .menu :global(.item:disabled) {
    opacity: 0.45;
  }
  .menu :global(.item > :first-child) {
    color: var(--mute);
  }
  .menu :global(kbd) {
    margin-left: auto;
    color: var(--mute);
    font: inherit;
    font-size: 12px;
    font-weight: 400;
  }
  .menu :global(hr) {
    margin: 6px 4px;
    border: 0;
    border-top: 1px solid var(--line);
  }
  .menu :global(.caption) {
    padding: 8px 10px 4px;
    color: var(--mute);
    font-size: 12px;
  }
</style>
