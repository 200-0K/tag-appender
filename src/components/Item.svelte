<!-- One entry of a menu. -->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import Icon, { type IconName } from './Icon.svelte'

  interface Props {
    icon?: IconName
    /** The key that does the same. */
    key?: string | false | null
    /** Whether this is what was chosen. Leave it out for something to do. */
    chosen?: boolean
    /** Several can be chosen at once. */
    many?: boolean
    /** What a menu is opened for most of the time. */
    main?: boolean
    disabled?: boolean
    onclick: () => unknown
    children: Snippet
  }
  const { icon, key, chosen, many, main, disabled, onclick, children }: Props = $props()
</script>

<button
  class={['item', { main }]}
  type="button"
  role={chosen === undefined ? 'menuitem' : many ? 'menuitemcheckbox' : 'menuitemradio'}
  aria-checked={chosen}
  {disabled}
  {onclick}
>
  {#if icon}<Icon name={icon} />{/if}
  <span class="ellipsis">{@render children()}</span>
  {#if chosen}<Icon name="check" />{:else if key}<kbd>{key}</kbd>{/if}
</button>

<style>
  .item {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 32px;
    padding: 0 10px;
    border-radius: var(--round);
    text-align: left;
  }
  .item:hover:not(:disabled),
  .item:focus-visible {
    background: var(--raise);
  }
  .item :global(.icon) {
    color: var(--mute);
  }
  .item[aria-checked='true'] :global(.icon) {
    color: var(--blue);
  }
  .ellipsis {
    flex: 1;
  }
  .main {
    font-weight: 600;
  }
  kbd {
    color: var(--mute);
    font: inherit;
    font-size: 12px;
    font-weight: 400;
  }
</style>
