<!-- A few options side by side, one of which is chosen. -->
<script lang="ts" generics="T">
  import { keyName } from '../lib/keys'

  interface Props {
    label: string
    options: readonly (readonly [T, string])[]
    value: T
    choose: (option: T) => void
  }
  const { label, options, value, choose }: Props = $props()

  function key(e: KeyboardEvent & { currentTarget: HTMLElement }) {
    const by = { ArrowLeft: -1, ArrowRight: 1 }[keyName(e)]
    if (!by) return
    e.preventDefault()
    e.stopPropagation()
    const next = options.findIndex(([option]) => option === value) + by
    if (!options[next]) return
    ;(e.currentTarget.children[next] as HTMLElement).focus()
    choose(options[next][0])
  }
</script>

<!-- svelte-ignore a11y_interactive_supports_focus, a11y_no_noninteractive_element_interactions -->
<div
  role="group"
  aria-label={label}
  style:grid-template-columns="repeat({options.length}, 1fr)"
  onkeydown={key}
>
  {#each options as [option, name] (option)}
    <button type="button" aria-pressed={option === value} onclick={() => choose(option)}>{name}</button>
  {/each}
</div>

<style>
  div {
    display: grid;
    padding: 2px;
    border-radius: var(--round);
    background: var(--track);
  }
  button {
    height: 28px;
    padding: 0 6px;
    border-radius: calc(var(--round) - 2px);
    color: var(--mute);
    white-space: nowrap;
  }
  button:hover {
    color: var(--text);
  }
  [aria-pressed='true'] {
    background: var(--chosen);
    color: var(--text);
  }
</style>
