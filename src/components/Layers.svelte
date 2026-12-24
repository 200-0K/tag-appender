<!-- The layers of a Photoshop file. They can be hidden, shown and made fainter, but the file stays as it is. -->
<script lang="ts">
  import type { FileInfo, Size } from '../lib/api'
  import { app } from '../lib/app.svelte'
  import { count, depth, fromPercent, missing, note, percent, seen } from '../lib/layers'
  import { layers } from '../lib/layers.svelte'
  import Icon from './Icon.svelte'
  import LayerPicture from './LayerPicture.svelte'

  /** `screen` is the size of the place for the picture. */
  const { file, screen }: { file: FileInfo; screen: Size } = $props()

  /** What moving over other eyes with the button held down does. */
  let sweep: boolean | null = null

  const path = $derived(file.path)
  const shown = $derived(seen(layers.rows, layers.looks))
  const total = $derived(count(layers.rows, layers.looks))
  /** Whether they are drawn here, instead of Photoshop's own picture. */
  const drawn = $derived(layers.isChanged || !layers.finished)
  const problem = $derived(drawn ? note(layers.rows, layers.looks) : null)
  const picked = $derived([...layers.picks])
  const allHidden = $derived(picked.every((at) => !layers.looks[at]!.visible))

  $effect(() => {
    // The place for the picture gets its size a moment later.
    if (layers.path !== path && screen[0] > 0) void layers.open(file, screen)
  })

  function press(e: PointerEvent, at: number) {
    if (e.button !== 0) return
    if (e.altKey) return layers.only(new Set([at]))
    sweep = !layers.looks[at]!.visible
    layers.show(layers.with(at), sweep)
  }

  function over(e: PointerEvent, at: number) {
    // The button may have been let go of outside of the window.
    if (!(e.buttons & 1)) sweep = null
    if (sweep !== null) layers.show(new Set([at]), sweep)
  }
</script>

<svelte:window onpointerup={() => (sweep = null)} />

<aside aria-label="Layers" inert={layers.path !== path}>
  <header>
    <b>Layers</b>
    {#if total.all > 0}<span class="mute numbers">{total.seen} of {total.all}</span>{/if}
    {#if layers.isChanged}
      <button
        class="text-button"
        title="Show the layers as they were saved in Photoshop"
        onclick={() => layers.reset()}
      >
        Reset
      </button>
    {/if}
  </header>

  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="list" onclick={(e) => e.target === e.currentTarget && (layers.picks = new Set())}>
    {#if layers.problem}<p class="mute">{layers.problem}</p>{/if}
    {#each layers.list as at (at)}
      {const { name, what, inexact } = $derived(layers.rows[at]!)}
      {const { visible, opacity } = $derived(layers.looks[at]!)}
      <div
        class={['layer', { picked: layers.picks.has(at), faint: !shown[at] }]}
        style:--depth={depth(layers.rows, at)}
        oncontextmenu={(e) => {
          if (!layers.picks.has(at)) layers.pick(at)
          app.openMenu(e, file, layers.picks)
        }}
      >
        <button
          class="eye"
          aria-label="{visible ? 'Hide' : 'Show'} {name}"
          title="Show or hide. Drag over several eyes to change them all. Alt+click shows only this layer"
          onpointerdown={(e) => press(e, at)}
          onpointerenter={(e) => over(e, at)}
          onclick={(e) => {
            // Only from the keyboard. The mouse has already done it.
            if (e.detail === 0) layers.show(layers.with(at), !visible)
          }}
        >
          <Icon name={visible ? 'shown' : 'hidden'} />
        </button>
        {#if what === 'group'}
          {const closed = $derived(layers.closed.has(at))}
          <button
            class={['fold', { closed }]}
            aria-label="{closed ? 'Open' : 'Close'} {name}"
            aria-expanded={!closed}
            onclick={() => layers.fold(at)}
          >
            <Icon name="down" size={14} />
          </button>
        {/if}
        <button
          class="name"
          aria-pressed={layers.picks.has(at)}
          title={name}
          onclick={(e) => layers.pick(at, e.ctrlKey || e.metaKey, e.shiftKey)}
        >
          {#if what !== 'group'}
            {#key layers.path}<LayerPicture {file} {screen} layer={at} />{/key}
          {/if}
          <span class="ellipsis" dir="auto">{name}</span>
          {#if inexact && shown[at] && drawn}
            <span class="warning" title={missing(inexact).text}><Icon name="warning" size={14} /></span>
          {/if}
          {#if percent(opacity) < 100}<span class="mute numbers">{percent(opacity)}%</span>{/if}
        </button>
      </div>
    {/each}
  </div>

  {#if picked.length > 0}
    {const value = $derived(percent(layers.looks[picked[0]!]!.opacity))}
    <footer>
      <div>
        <span class="numbers">{picked.length} selected</span>
        <button class="button" title="Hide all other layers" onclick={() => layers.only(layers.picks)}>
          Show only
        </button>
        <button class="button" onclick={() => layers.show(layers.picks, allHidden)}>
          {allHidden ? 'Show' : 'Hide'}
        </button>
      </div>
      <label class="mute">
        Opacity
        <input
          type="range"
          min="0"
          max="100"
          {value}
          oninput={(e) => layers.fade(layers.picks, fromPercent(e.currentTarget.valueAsNumber))}
          onpointerup={(e) => e.currentTarget.blur()}
        />
        <span class="numbers">{value}%</span>
      </label>
    </footer>
  {/if}
  {#if problem}
    <p class="note"><span class="warning"><Icon name="warning" size={15} /></span> {problem}</p>
  {/if}
</aside>

<style>
  aside {
    display: flex;
    flex-direction: column;
    min-height: 0;
    border: solid var(--line);
    border-width: 1px 0 0 1px;
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
    height: 38px;
    padding: 0 6px 0 14px;
  }
  header b {
    font-weight: 600;
  }
  header .text-button {
    height: 28px;
    margin-left: auto;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 0 6px 8px;
  }
  .list p {
    padding: 4px 8px;
  }
  .layer {
    display: flex;
    align-items: center;
    height: 32px;
    border-radius: 6px;
  }
  .layer:hover {
    background: var(--hover);
  }
  .layer.picked {
    background: var(--raise);
  }
  .eye {
    display: grid;
    place-items: center;
    flex: none;
    width: 30px;
    height: 32px;
    /* Deep groups must leave some room for the name. */
    margin-right: calc(min(var(--depth), 5) * 16px);
    color: var(--mute);
    touch-action: none;
  }
  .name {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 1;
    min-width: 0;
    height: 32px;
    padding: 0 8px 0 2px;
  }
  .name .ellipsis {
    flex: 1;
  }
  .name .numbers {
    font-size: 12px;
  }
  .faint .name,
  .faint .eye {
    color: var(--mute);
  }
  .faint .eye {
    opacity: 0.6;
  }
  .fold {
    display: grid;
    place-items: center;
    flex: none;
    width: 20px;
    height: 32px;
    color: var(--mute);
  }
  .fold:hover {
    color: var(--text);
  }
  .fold.closed {
    rotate: -90deg;
  }
  .warning {
    display: grid;
    color: var(--yellow);
  }
  footer {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 8px;
    flex: none;
    padding: 10px 12px;
    border-top: 1px solid var(--line);
  }
  footer div,
  footer label {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  footer div > span {
    flex: 1;
    white-space: nowrap;
  }
  footer .button {
    min-height: 28px;
    padding: 0 8px;
  }
  footer label {
    gap: 10px;
  }
  footer label span {
    width: 34px;
    text-align: right;
  }
  input {
    flex: 1;
    min-width: 0;
    accent-color: var(--blue);
  }
  .note {
    display: flex;
    gap: 8px;
    flex: none;
    margin: 0 8px 8px;
    padding: 7px 10px;
    border-radius: 6px;
    background: var(--yellow-soft);
    overflow-wrap: anywhere;
  }
  .note .warning {
    align-self: start;
    padding-top: 1px;
  }
</style>
