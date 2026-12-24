<!-- Where files go, the Tag button, and what pressing it will change. -->
<script lang="ts">
  import { app } from '../lib/app.svelte'
  import { folderName, number, plural } from '../lib/format'
  import { difference, isReset } from '../lib/tags'
  import Icon from './Icon.svelte'

  const count = $derived(app.focus.selected || (app.focus.file ? 1 : 0))
  const moves = $derived(app.workspace.moveOn && app.workspace.moveTo !== null)
  const textFile = $derived(count === 1 && /\.txt$/i.test(app.focus.file?.name ?? ''))
  const step = (e: MouseEvent, by: number) => app.go({ to: 'step', by: e.ctrlKey ? by * 5 : by })

  const summary = $derived.by(() => {
    if (count === 0) return ''
    if (!app.counts) return 'Reading tags'
    if (textFile) return 'Text files cannot hold tags'
    const { adds, removes } = difference(app.choice, app.known)
    if (adds && removes) return `Adds ${plural(adds, 'tag')}, removes ${number(removes)}`
    if (adds) return `Adds ${plural(adds, 'tag')}`
    if (removes) return `Removes ${plural(removes, 'tag')}`
    return count === 1 && app.counts.without_tag_file ? 'Its .txt file holds other text' : 'No tag changes'
  })
</script>

<div class="destination">
  <button
    onclick={app.chooseDestination}
    title={app.workspace.moveTo
      ? `${app.workspace.moveTo}\nClick to choose another folder`
      : 'Choose where tagged files go'}
  >
    <Icon name="folder" />
    <span class="ellipsis">
      {app.workspace.moveTo ? `Move to ${folderName(app.workspace.moveTo)}` : 'Move tagged files'}
    </span>
  </button>
  <button
    class="switch"
    role="switch"
    aria-checked={moves}
    aria-label="Move files when tagging them"
    onclick={app.toggleMove}
  ></button>
</div>
<div class="go">
  <button
    class="button"
    title="Previous (Ctrl+click moves 5)"
    aria-label="Previous"
    disabled={!app.focus.position}
    onclick={(e) => step(e, -1)}
  >
    <Icon name="left" />
  </button>
  <button
    class="button primary"
    id="tag"
    title="Save the tags and go to the next file (Enter)"
    disabled={count === 0 || app.occupied || (textFile && !moves)}
    onclick={app.tag}
  >
    {count > 1 ? `Tag ${number(count)} files` : 'Tag'}
  </button>
  <button
    class="button"
    title="Next (Ctrl+click moves 5)"
    aria-label="Next"
    disabled={app.focus.position === null || app.focus.position + 1 >= app.focus.shown}
    onclick={(e) => step(e, 1)}
  >
    <Icon name="right" />
  </button>
</div>
<div class="sum">
  <span aria-live="polite">{summary}</span>
  {#if !textFile && !isReset(app.choice, app.known, app.list?.tags ?? [])}
    <button title="Back to the tags in the file" onclick={app.resetTags}>Reset</button>
  {/if}
</div>

<style>
  .destination {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .destination button:first-child {
    display: flex;
    align-items: center;
    flex: 1;
    gap: 8px;
    min-width: 0;
    height: 24px;
    color: var(--mute);
  }
  .destination button:first-child:hover {
    color: var(--text);
  }
  .switch {
    position: relative;
    width: 28px;
    height: 16px;
    flex: none;
    border-radius: 8px;
    background: var(--edge);
    outline-offset: 2px;
  }
  .switch::after {
    content: '';
    position: absolute;
    top: 2px;
    left: 2px;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: #fff;
    transition: translate 0.12s;
  }
  .switch[aria-checked='true'] {
    background: var(--blue);
  }
  .switch[aria-checked='true']::after {
    translate: 12px;
  }
  .sum button {
    margin-left: 4px;
    color: var(--blue);
    font-weight: 600;
  }
  .go {
    display: grid;
    grid-template-columns: 38px 1fr 38px;
    gap: 6px;
  }
  .go .button {
    height: 38px;
    padding: 0;
    outline-offset: 2px;
  }
  .go .primary {
    font-size: 14px;
  }
</style>
