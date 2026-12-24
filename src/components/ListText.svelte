<!-- The whole tag list as text, to change many tags at once. -->
<script lang="ts">
  import { api, type TagList } from '../lib/api'
  import { app } from '../lib/app.svelte'
  import { number, plural } from '../lib/format'
  import { compare, linesOf, read, write } from '../lib/listText'
  import { keyName } from '../lib/keys'
  import { named } from '../lib/status'
  import Dialog from './Dialog.svelte'
  import Icon from './Icon.svelte'

  /** As it was when the dialog opened. Without a list, saving makes the first one. */
  const list: Pick<TagList, 'groups' | 'tags'> = app.list ?? { groups: [], tags: [] }
  const title = app.list ? `Edit “${app.list.name}” as text` : 'Write tags as text'

  let text = $state(write(list))
  let copied = $state('')
  let saving = $state(false)

  const known = linesOf(list)
  const sections = $derived(read(text, known))
  const changes = $derived(compare(list, sections))
  /** Only so many that there is something to see in one line. */
  const names = (all: readonly string[]) => all.slice(0, 40).map(named).join(', ')
  /** What saving does: the kind of change, how it is called, and what it is about. */
  const lines = $derived.by(() => {
    const { added, deleted, moved, into, newGroups, deletedGroups, sorted } = changes
    return [
      added.length && { kind: 'new', title: `${number(added.length)} new`, about: names(added) },
      deleted.length && { kind: 'gone', title: `${number(deleted.length)} deleted`, about: names(deleted) },
      moved.length && { kind: '', title: `${number(moved.length)} moved`, about: `into ${names(into)}` },
      newGroups.length && {
        kind: 'new',
        title: plural(newGroups.length, 'new group'),
        about: names(newGroups)
      },
      deletedGroups.length && {
        kind: 'gone',
        title: plural(deletedGroups.length, 'deleted group'),
        about: names(deletedGroups)
      },
      sorted && { kind: '', title: 'New order', about: 'of tags or groups' }
    ].filter((line) => !!line)
  })

  function start(field: HTMLTextAreaElement) {
    field.focus()
    field.setSelectionRange(0, 0)
  }

  async function save() {
    if (saving || lines.length === 0) return
    saving = true
    if (await app.rewriteList(sections)) app.dialog = null
    saving = false
  }

  async function copy() {
    try {
      await api.copyText(text)
      copied = text
    } catch (e) {
      app.fail(e)
    }
  }
</script>

<Dialog {title} wide unsaved={lines.length > 0} submit={save}>
  <p class="mute">One tag per line. A line that starts with # and a space begins a group.</p>
  <textarea
    aria-label="Tags"
    spellcheck="false"
    autocomplete="off"
    placeholder={'beach\nsea\n\n# Light\ndawn\ndusk'}
    bind:value={text}
    onkeydown={(e) => {
      if (keyName(e) !== 'Enter' || !(e.ctrlKey || e.metaKey)) return
      e.preventDefault()
      save()
    }}
    {@attach start}></textarea>
  <div class="changes" aria-live="polite">
    {#each lines as { kind, title, about } (title)}
      <b class={['numbers', kind]}>{title}</b><span class="ellipsis">{about}</span>
    {:else}
      <span class="mute wide">No changes yet</span>
    {/each}
    {#if changes.repeated.length}
      <p class="twice wide">
        <Icon name="warning" />
        {changes.repeated.length === 1
          ? `${named(changes.repeated[0]!)} is there twice. The first one counts.`
          : `${plural(changes.repeated.length, 'tag')} are there twice, such as ${named(changes.repeated[0]!)}. The first ones count.`}
      </p>
    {/if}
  </div>
  {#snippet buttons()}
    <button class="button copy" type="button" onclick={copy}>
      <Icon name={copied === text && text ? 'check' : 'copy'} />
      {copied === text && text ? 'Copied' : 'Copy all'}
    </button>
    <button class="button" type="button" onclick={() => (app.dialog = null)}>Cancel</button>
    <button
      class="button primary"
      type="submit"
      title="Save (Ctrl+Enter)"
      disabled={lines.length === 0 || saving}
    >
      Save
    </button>
  {/snippet}
</Dialog>

<style>
  textarea {
    /* What is above and below it takes 330 pixels, and the rest leaves room for more changes. */
    height: clamp(120px, 100vh - 370px, 420px);
    padding: 8px 10px;
    line-height: 1.6;
    resize: none;
    /* Every line has a direction of its own. */
    unicode-bidi: plaintext;
    text-align: left;
  }
  .changes {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    align-content: start;
    gap: 4px 14px;
    /* Room for the usual three lines, so that the text stays where it is while one types. */
    min-height: 62px;
  }
  .wide {
    grid-column: 1 / -1;
  }
  b {
    font-weight: 600;
    color: var(--mute);
  }
  .new {
    color: var(--green);
  }
  .gone {
    color: var(--red);
  }
  .twice {
    display: flex;
    gap: 8px;
    color: var(--yellow);
  }
  .copy {
    margin-right: auto;
  }
</style>
