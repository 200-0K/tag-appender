<!-- A few options side by side, one of which is chosen. -->
<script lang="ts" generics="T">
  interface Props {
    label: string
    options: readonly (readonly [T, string])[]
    value: T
    choose: (option: T) => void
  }
  const { label, options, value, choose }: Props = $props()
</script>

<div role="group" aria-label={label} style:grid-template-columns="repeat({options.length}, 1fr)">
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
