<!-- One calm line in the middle of the title bar that says what happens. A click shows what happened before. -->
<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window'
  import { api } from '../lib/api'
  import { app } from '../lib/app.svelte'
  import { number } from '../lib/format'
  import type { Place } from '../lib/menu'
  import { ago, pieces, statusOf, type Message, type Status } from '../lib/status'
  import Icon from './Icon.svelte'
  import Menu from './Menu.svelte'

  let line = $state<HTMLElement>()
  let now = $state<HTMLElement>()
  let menu = $state<(Place & { width: number; now: number }) | null>(null)

  /** Most folders are read in an instant, which is not worth a word. */
  let reading = $state(false)
  const scanning = $derived(app.library.scanning)
  $effect(() => {
    if (!scanning) return
    const timer = setTimeout(() => (reading = true), 300)
    return () => {
      clearTimeout(timer)
      reading = false
    }
  })

  const { job, message, library, update } = $derived(app)
  const status = $derived(statusOf({ job, message, library, reading, update }))

  /** The messages of before, where also the longest one can be read in full. */
  function toggle() {
    const { left, bottom, width } = line!.getBoundingClientRect()
    menu = menu ? null : { x: left, y: bottom + 4, width, button: now, now: Date.now() }
    app.seen()
  }

  function details({ text, errors }: Message) {
    if (!errors?.length) return toggle()
    menu = null
    app.seen()
    app.dialog = { kind: 'errors', title: text, errors }
  }

  function show(message: Message) {
    menu = null
    app.seen()
    message.show?.()
  }

  const actions: Record<NonNullable<Status['action']>, [string, () => unknown]> = {
    cancel: ['Cancel', api.cancel],
    details: ['Details', () => message && details(message)],
    show: ['Show', () => message && show(message)],
    update: ['Update', () => (app.dialog = { kind: 'settings' })]
  }

  // This is where one takes hold of a window, so it can be moved here like anywhere else in the title bar.
  let held: { x: number; y: number } | null = null
  let dragged = false
  function press({ button, clientX: x, clientY: y }: PointerEvent) {
    held = button === 0 ? { x, y } : null
    dragged = false
  }
  function move({ buttons, clientX, clientY }: PointerEvent) {
    if (!held || !(buttons & 1) || Math.hypot(clientX - held.x, clientY - held.y) < 4) return
    held = null
    dragged = true
    menu = null
    getCurrentWindow().startDragging()
  }
</script>

{#snippet sentence(text: string)}
  {#each pieces(text) as piece, i (i)}
    {#if 'text' in piece}
      <span class="words">{piece.text}</span>
    {:else}
      <bdi dir="auto"><span>{piece.start}</span><span>{piece.end}</span></bdi>
    {/if}
  {/each}
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="status"
  bind:this={line}
  inert={app.dialog !== null}
  onpointerenter={app.hold}
  onpointerleave={app.release}
>
  <button
    class={['now numbers', { quiet: !status.icon && !message }]}
    title={status.text}
    aria-haspopup="menu"
    aria-expanded={menu !== null}
    bind:this={now}
    onclick={(e) => (e.detail && dragged) || toggle()}
    ondblclick={() => getCurrentWindow().toggleMaximize()}
    onpointerdown={press}
    onpointermove={move}
  >
    {#if status.icon}<span class={status.icon}><Icon name={status.icon} /></span>{/if}
    <span class="text" role="status" aria-live={job ? 'off' : 'polite'}>{@render sentence(status.text)}</span>
    {#if status.count}<span class="mute">{status.count}</span>{/if}
  </button>
  {#if status.action}
    {const [name, act] = $derived(actions[status.action])}
    <button class="action" onclick={act}>{name}</button>
  {/if}
  <button
    class="undo"
    onclick={app.undo}
    disabled={!app.undoable || job !== null}
    title={app.undoable ? `Undo: ${app.undoable} (Ctrl+Z)` : 'Nothing to undo'}
  >
    <Icon name="back" size={17} />
  </button>
  {#if status.progress !== undefined}<i style:width="{status.progress}%"></i>{/if}
</div>

{#if menu}
  <Menu at={menu} close={() => (menu = null)} width={menu.width}>
    <p class="numbers mute">
      <span>{number(library.tagged)} of {number(library.total)} tagged</span>
      <span>{number(library.total - library.tagged)} left</span>
    </p>
    {#each app.messages as message (message)}
      <div class="past">
        <span>{message.text}</span>
        {#if message.errors?.length}
          <button class="action" onclick={() => details(message)}>Details</button>
        {:else if message.show}
          <button class="action" onclick={() => show(message)}>Show</button>
        {/if}
        <time>{ago(message.at, menu.now)}</time>
      </div>
    {:else}
      <div class="past mute">Nothing has happened yet</div>
    {/each}
  </Menu>
{/if}

<style>
  .status {
    position: relative;
    display: flex;
    /* Always the same, so that nothing moves when the text changes. */
    width: clamp(280px, 34vw, 440px);
    height: 32px;
    overflow: hidden;
    border-radius: 8px;
    background: var(--panel);
  }
  .now {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    min-width: 0;
    padding: 0 4px 0 10px;
    white-space: nowrap;
  }
  .quiet {
    color: var(--mute);
  }
  .text,
  bdi {
    display: flex;
    min-width: 0;
  }
  .text span {
    white-space: pre;
  }
  /* Names give way first, and then the rest of the sentence. */
  bdi {
    flex: 0 1000000 auto;
  }
  bdi > :first-child,
  .words {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  bdi > :last-child {
    flex: none;
  }
  .mute {
    flex: none;
  }
  .check {
    color: var(--green);
  }
  .back {
    color: var(--mute);
  }
  .warning {
    color: var(--yellow);
  }
  .busy,
  .download {
    color: var(--blue);
  }
  .busy {
    display: grid;
    animation: turn 1s linear infinite;
  }
  @keyframes turn {
    to {
      rotate: 1turn;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .busy {
      animation: none;
    }
  }
  .action {
    flex: none;
    padding: 0 9px;
    color: var(--blue);
    font-weight: 600;
  }
  .undo {
    display: grid;
    place-items: center;
    flex: none;
    width: 34px;
    color: var(--mute);
  }
  .now:hover,
  .undo:hover:not(:disabled) {
    color: var(--text);
  }
  i {
    position: absolute;
    bottom: 0;
    left: 0;
    height: 2px;
    background: var(--blue);
  }
  p {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 10px;
  }
  .past {
    display: flex;
    align-items: baseline;
    padding: 8px 10px;
    border-top: 1px solid var(--line);
  }
  .past > :first-child {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  time {
    flex: none;
    padding-left: 6px;
    color: var(--mute);
  }
</style>
