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

  function key(e: KeyboardEvent & { currentTarget: HTMLElement }, at: number) {
    const by = { ArrowLeft: -1, ArrowRight: 1 }[keyName(e)]
    if (!by) return
    e.preventDefault()
    e.stopPropagation()
    const next = options[at + by]
    if (!next) return
    const buttons = e.currentTarget.parentElement!.children
    ;(buttons[at + by] as HTMLElement).focus()
    choose(next[0])
  }
</script>

<div role="group" aria-label={label} style:grid-template-columns="repeat({options.length}, 1fr)">
  {#each options as [option, name], at (option)}
    <button
      type="button"
      aria-pressed={option === value}
      onclick={() => choose(option)}
      onkeydown={(e) => key(e, at)}
    >
      {name}
    </button>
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
