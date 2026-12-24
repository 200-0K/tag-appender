<!-- A button that shows what is chosen, and a menu to choose something else. -->
<script lang="ts" generics="T">
  import { below, type Place } from '../lib/menu'
  import { keyName } from '../lib/keys'
  import Icon from './Icon.svelte'
  import Item from './Item.svelte'
  import Menu from './Menu.svelte'

  interface Props {
    id?: string
    /** For where no `label` belongs to it. */
    label?: string
    /** Each with its name, and whether it cannot be chosen. */
    options: readonly (readonly [T, string, boolean?])[]
    /** Nothing is chosen if it is none of the options. */
    value?: T
    /** What it says as long as nothing is chosen. */
    empty?: string
    title?: string
    disabled?: boolean
    choose: (option: T) => void
  }
  const { id, label, options, value, empty = '', title, disabled, choose }: Props = $props()

  let button = $state<HTMLElement>()
  let menu = $state<Place | null>(null)
  const name = $derived(options.find(([option]) => option === value)?.[1])

  function key(e: KeyboardEvent) {
    if (menu || !['ArrowDown', 'ArrowUp'].includes(keyName(e))) return
    e.preventDefault()
    e.stopPropagation()
    menu = below(button!)
  }
</script>

<button
  bind:this={button}
  {id}
  type="button"
  class={{ mute: name === undefined }}
  {title}
  {disabled}
  aria-label={label && `${label}: ${name ?? empty}`}
  aria-haspopup="menu"
  aria-expanded={menu !== null}
  onclick={() => (menu = menu ? null : below(button!))}
  onkeydown={key}
>
  <span class="ellipsis">{name ?? empty}</span>
  <Icon name="down" size={14} />
</button>

<Menu at={menu} close={() => (menu = null)} width={Math.max(120, button?.offsetWidth ?? 0)}>
  {#each options as [option, name, off] (option)}
    <Item chosen={option === value} disabled={off} onclick={() => option !== value && choose(option)}>
      {name}
    </Item>
  {/each}
</Menu>

<style>
  button {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    min-width: 0;
    height: 32px;
    padding: 0 8px 0 10px;
    border: 1px solid var(--line);
    border-radius: var(--round);
    background: var(--bg);
  }
  button:hover:not(:disabled),
  button[aria-expanded='true'] {
    border-color: var(--edge);
  }
  .ellipsis {
    flex: 1;
  }
  button :global(.icon) {
    color: var(--mute);
  }
</style>
