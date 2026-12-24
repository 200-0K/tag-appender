<script lang="ts">
  interface Props {
    id?: string
    label?: string
    min?: number
    max?: number
    value: number
    change: (value: number) => void
  }
  const { id, label, min = 0, max = 100, value, change }: Props = $props()
</script>

<!-- After a click, the arrow keys go to the next file again instead of moving the slider further. -->
<input
  {id}
  type="range"
  aria-label={label}
  {min}
  {max}
  {value}
  style:--share={(value - min) / (max - min)}
  oninput={(e) => change(e.currentTarget.valueAsNumber)}
  onpointerup={(e) => e.currentTarget.blur()}
/>

<style>
  input {
    /* The handle is 14 pixels wide, and the filled part ends in its middle. */
    --filled: calc(var(--share) * (100% - 14px) + 7px);
    width: 100%;
    min-width: 0;
    height: 16px;
    margin: 0;
    border-radius: 8px;
    background: none;
    appearance: none;
  }
  input::-webkit-slider-runnable-track {
    height: 4px;
    border-radius: 2px;
    background: linear-gradient(to right, var(--blue) var(--filled), var(--edge) var(--filled));
  }
  input::-webkit-slider-thumb {
    width: 14px;
    height: 14px;
    margin-top: -5px;
    border-radius: 50%;
    background: #fff;
    box-shadow: 0 1px 3px #0008;
    appearance: none;
  }
  input:focus-visible {
    outline: 2px solid var(--blue);
    outline-offset: 2px;
  }
</style>
