<script lang="ts">
  import { api, type Clash, type History, type Shared } from '../lib/api'
  import { app, type Dialog as Kind } from '../lib/app.svelte'
  import { number, plural } from '../lib/format'
  import { keyName } from '../lib/keys'
  import Dialog from './Dialog.svelte'
  import ListText from './ListText.svelte'
  import Select from './Select.svelte'
  import Settings from './Settings.svelte'

  let shared = $state<Shared>('rename')
  let clash = $state<Clash>('keepBoth')
  let always = $state(false)
  let value = $state('')
  let error = $state('')

  const times: [number | null, string][] = [
    [60, 'Last hour'],
    [24 * 60, 'Last 24 hours'],
    [7 * 24 * 60, 'Last 7 days'],
    [28 * 24 * 60, 'Last 4 weeks'],
    [null, 'All time']
  ]
  const kinds: [keyof History<unknown>, string, (count: number) => string][] = [
    ['viewed', 'Viewed files', (n) => `${plural(n, 'file')} will count as not viewed.`],
    ['moved', 'Moved files', (n) => `It will no longer be known where ${plural(n, 'file')} came from.`],
    ['changes', 'Undo history', (n) => `${plural(n, 'change')} can no longer be undone.`],
    ['bookmarks', 'Bookmarks', (n) => `${plural(n, 'bookmark')} will be removed.`]
  ]
  let minutes = $state<number | null>(60)
  let clear = $state<History<boolean>>({ viewed: true, moved: false, changes: false, bookmarks: false })
  let found = $state.raw<History<number>>({ viewed: 0, moved: 0, changes: 0, bookmarks: 0 })

  $effect(() => {
    if (app.dialog?.kind === 'history') api.history(minutes).then((counts) => (found = counts), app.fail)
  })

  // Every dialog starts fresh.
  $effect(() => {
    const dialog = app.dialog
    always = false
    error = ''
    shared = 'rename'
    clash = 'keepBoth'
    minutes = 60
    clear = { viewed: true, moved: false, changes: false, bookmarks: false }
    value = dialog?.kind === 'name' ? dialog.value : dialog?.kind === 'autoTag' ? app.workspace.autoTag : ''
  })

  const close = () => (app.dialog = null)
  function focus(node: HTMLInputElement | HTMLTextAreaElement) {
    node.focus()
    node.select()
  }

  async function run(done: () => Promise<unknown>) {
    try {
      const before = app.dialog
      await done()
      if (app.dialog === before) close()
    } catch (e) {
      error = String(e)
    }
  }

  function confirm(done: () => Promise<unknown>) {
    close()
    run(done)
  }

  function answer(dialog: Extract<Kind, { kind: 'questions' }>) {
    const { questions, change } = dialog
    const answers = {
      shared: questions.sharedCount ? shared : undefined,
      clash: questions.clashCount ? clash : undefined
    }
    if (always) {
      if (answers.shared) app.set('shared', shared)
      if (answers.clash) app.set('clash', clash)
    }
    close()
    app.answer({ ...change, ...answers })
  }

  async function saveAutoTag(andRun: boolean) {
    await app.change({ autoTag: value.trim() })
    close()
    if (andRun) app.autoTag()
  }
</script>

{#snippet cancel(label = 'Cancel')}
  <button class="button" type="button" onclick={close}>{label}</button>
{/snippet}

{#if app.dialog?.kind === 'settings'}
  <Settings />
{:else if app.dialog?.kind === 'listText'}
  <ListText />
{:else if app.dialog?.kind === 'questions'}
  {const dialog = $derived(app.dialog)}
  {const q = $derived(dialog.questions)}
  {const notes = $derived(q.shared.every((s) => s.notes))}
  <Dialog
    title={q.sharedCount && q.clashCount
      ? 'Two questions first'
      : q.sharedCount
        ? 'These files need their own names'
        : 'This name is already taken'}
    wide
    submit={() => answer(dialog)}
  >
    {#if q.sharedCount}
      <p>
        {#if notes}
          {q.sharedCount === 1
            ? `${q.shared[0]!.tag_file} holds text of your own, so it will not be changed.`
            : `${number(q.sharedCount)} text files hold text of your own, so they will not be changed.`}
        {:else}
          Files with the same name share one tag file. Tagging one of them would also tag the others.
        {/if}
      </p>
      <div class="names">
        {#each q.shared.slice(0, 6).flatMap((s) => s.renames) as [from, to] (from)}
          <span class="ellipsis" title={from}>{from}</span><span class="mute">becomes</span><span
            class="ellipsis"
            title={to}
          >
            {to}
          </span>
        {/each}
      </div>
      {#if q.sharedCount > 6}<p class="mute">And {number(q.sharedCount - 6)} more.</p>{/if}
      <fieldset>
        <label>
          <input type="radio" bind:group={shared} value="rename" />
          <span>
            Rename {notes ? 'the files I am tagging' : 'them'}<small>
              Projects that link to a file by name will need the new name.
            </small>
          </span>
        </label>
        <label>
          <input type="radio" bind:group={shared} value="share" />
          {#if notes}<span>Leave the names<small>These files stay untagged.</small></span>{:else}<span>
              Keep sharing tags<small>All of them get the new tags.</small>
            </span>{/if}
        </label>
      </fieldset>
    {/if}
    {#if q.clashCount}
      <p>
        {#if q.clashCount === 1}
          There is already a file named like {q.clashes[0]!.name} in {app.workspace.moveTo}.
        {:else}
          {number(q.clashCount)} names are already taken in {app.workspace.moveTo}, such as {q.clashes[0]!
            .name}.
        {/if}
      </p>
      <fieldset>
        <label>
          <input type="radio" bind:group={clash} value="keepBoth" />
          <span>Keep both<small>The moved file becomes {q.clashes[0]!.keep_both}.</small></span>
        </label>
        <label class={{ off: !q.replaceable || !app.boot.canReplace }}>
          <input
            type="radio"
            bind:group={clash}
            value="replace"
            disabled={!q.replaceable || !app.boot.canReplace}
          />
          <span>
            Replace
            <small>
              {#if !app.boot.canReplace}Not available on this system.
              {:else if !q.replaceable}Not possible, because the names are not exactly the same or other files
                share them.
              {:else}The old file goes to the Recycle Bin.{q.replaceable < q.clashCount
                  ? ` Where that is not possible, both are kept (${number(q.clashCount - q.replaceable)}).`
                  : ''}{/if}
            </small>
          </span>
        </label>
        <label>
          <input type="radio" bind:group={clash} value="skip" />
          <span>Do not move<small>The tags are still saved.</small></span>
        </label>
      </fieldset>
    {/if}
    <label class="always">
      <input type="checkbox" bind:checked={always} />
      <span>Always do this. You can change it in Settings.</span>
    </label>
    {#snippet buttons()}
      {@render cancel()}
      <!-- svelte-ignore a11y_autofocus -->
      <button class="button primary" type="submit" autofocus>Continue</button>
    {/snippet}
  </Dialog>
{:else if app.dialog?.kind === 'name'}
  {const dialog = $derived(app.dialog)}
  <Dialog title={dialog.title} submit={() => value.trim() && run(() => dialog.done(value.trim()))}>
    {#if dialog.text}<p class="mute">{dialog.text}</p>{/if}
    <input type="text" aria-label="Name" bind:value spellcheck="false" autocomplete="off" {@attach focus} />
    {#if error}<p class="error">{error}</p>{/if}
    {#snippet buttons()}
      {@render cancel()}
      <button class="button primary" type="submit" disabled={!value.trim()}>{dialog.button}</button>
    {/snippet}
  </Dialog>
{:else if app.dialog?.kind === 'confirm'}
  {const dialog = $derived(app.dialog)}
  <Dialog title={dialog.title} submit={() => confirm(dialog.done)}>
    <p>{dialog.text}</p>
    {#snippet buttons()}
      {@render cancel()}
      <button class={['button', dialog.final ? 'danger' : 'primary']} type="submit">{dialog.button}</button>
    {/snippet}
  </Dialog>
{:else if app.dialog?.kind === 'history'}
  <Dialog title="Clear history" submit={() => run(() => app.clearHistory(clear, minutes))}>
    <Select label="Time" options={times} value={minutes} choose={(value) => (minutes = value)} />
    <fieldset>
      {#each kinds as [kind, name, effect] (kind)}
        <label class={{ off: !found[kind] }}>
          <input type="checkbox" bind:checked={clear[kind]} disabled={!found[kind]} />
          <span>{name}<small>{found[kind] ? effect(found[kind]) : 'Nothing from this time.'}</small></span>
        </label>
      {/each}
    </fieldset>
    <p class="mute">Your files and their tags stay as they are.</p>
    {#if error}<p class="error">{error}</p>{/if}
    {#snippet buttons()}
      {@render cancel()}
      <button class="button danger" type="submit" disabled={!kinds.some(([k]) => clear[k] && found[k])}>
        Clear
      </button>
    {/snippet}
  </Dialog>
{:else if app.dialog?.kind === 'errors'}
  {const dialog = $derived(app.dialog)}
  <Dialog title={dialog.title} wide>
    <ul>
      {#each dialog.errors as text, i (i)}<li>{text}</li>{/each}
    </ul>
    {#snippet buttons()}{@render cancel('Close')}{/snippet}
  </Dialog>
{:else if app.dialog?.kind === 'autoTag'}
  <Dialog title="Auto tagging" wide submit={() => saveAutoTag(value.trim() !== '')}>
    <p>
      The program gets the path of the file as its last argument and writes the tags itself, to the <code>
        .txt
      </code> next to it.
    </p>
    <textarea
      aria-label="Command"
      rows="3"
      spellcheck="false"
      placeholder={'python "D:\\My tools\\tagger.py" --threshold 0.4'}
      bind:value
      onkeydown={(e) => {
        if (keyName(e) !== 'Enter') return
        e.preventDefault()
        saveAutoTag(value.trim() !== '')
      }}
      {@attach focus}></textarea>
    <p class="mute">
      Put paths with spaces in quotes. To run several commands, put them in a <code>.bat</code> or
      <code>.ps1</code> file and enter that file.
    </p>
    {#snippet buttons()}
      {@render cancel()}
      <button class="button" type="button" onclick={() => saveAutoTag(false)}>Save</button>
      <button class="button primary" type="submit" disabled={!value.trim() || !app.focus.file}>
        Save and run
      </button>
    {/snippet}
  </Dialog>
{/if}

<style>
  p {
    overflow-wrap: anywhere;
  }
  .names {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    gap: 6px 12px;
    max-height: 190px;
    overflow: auto;
    padding: 10px 12px;
    border-radius: var(--round);
    background: var(--bg);
  }
  fieldset {
    display: grid;
    gap: 2px;
    padding: 0;
    border: 0;
  }
  label {
    display: flex;
    gap: 10px;
    padding: 7px 8px;
    border-radius: var(--round);
  }
  label:hover:not(.off) {
    background: var(--raise);
  }
  .off {
    opacity: 0.55;
  }
  label input {
    margin-top: 1px;
  }
  small {
    display: block;
    color: var(--mute);
    font-size: 12px;
  }
  .always {
    color: var(--mute);
  }
  .error {
    color: var(--red);
  }
  ul {
    display: grid;
    gap: 8px;
    padding-left: 18px;
    user-select: text;
    overflow-wrap: anywhere;
  }
  code,
  textarea {
    font-family: 'Cascadia Mono', Consolas, monospace;
    font-size: 12.5px;
  }
  textarea {
    resize: vertical;
  }
</style>
