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
  const { at, close, width = 272, stay = false, children }: Props = $props()

  /** Keeps the panel inside the window, on top of everything, and closes it on a click elsewhere. */
  function open(node: HTMLElement) {
    // Some web views count from the player or another container around it, and not from the window.
    document.body.append(node)
    // After a click, the keys are for the files again, not for the button that was clicked.
    const before = document.activeElement?.matches(':focus-visible') ? document.activeElement : null
    const place = () => {
      const { width, height } = node.getBoundingClientRect()
      const x = at!.end ? at!.x - width : at!.x
      // Above its button if there is no room below.
      const above = (at!.button?.getBoundingClientRect().top ?? 0) - 4 - height
      const y = at!.y + height + 6 > innerHeight && above >= 6 ? above : at!.y
      node.style.left = `${Math.max(6, Math.min(x, innerWidth - width - 6))}px`
      node.style.top = `${Math.max(6, Math.min(y, innerHeight - height - 6))}px`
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
        // Of options side by side, the chosen one. The keys to the left and right are for the others.
        const items = [...node.querySelectorAll<HTMLElement>('.item:not(:disabled), [aria-pressed=true]')]
        const now = items.indexOf(document.activeElement as HTMLElement)
        // Before the first one comes the last one.
        items.at(now < 0 && by < 0 ? -1 : (now + by) % items.length)?.focus()
      } else if (keyName(e) === 'Escape') close()
      else return
      e.preventDefault()
      e.stopPropagation()
    }
    const first =
      node.querySelector<HTMLElement>('[aria-checked=true]') ?? node.querySelector('input, button')
    first?.focus({ focusVisible: false } as FocusOptions)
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
      node.remove()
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
    /* Also above the dialog that it opens from. */
    z-index: 35;
    max-height: calc(100vh - 12px);
    overflow: auto;
    padding: 4px;
    border: 1px solid var(--line);
    border-radius: var(--round-panel);
    background: var(--panel);
    box-shadow: var(--shadow);
  }
  .menu :global(hr) {
    margin: 4px 6px;
    border: 0;
    border-top: 1px solid var(--line);
  }
  .menu :global(.caption) {
    padding: 8px 10px 4px;
    color: var(--mute);
    font-size: 12px;
  }
  /* Many lists or workspaces must not push what else there is out of sight. */
  .menu :global(.many) {
    max-height: 240px;
    overflow: auto;
  }
</style>
