/** The state of the interface and what the user can do. Components read from `app` and call its methods. */

import { untrack } from 'svelte'
import {
  api,
  on,
  type Boot,
  type Change,
  type Changed,
  type Every,
  type Filter,
  type Focus,
  type History,
  type Job,
  type Library,
  type ListEdit,
  type Named,
  type Place,
  type Playing,
  type Questions,
  type Row,
  type Saved,
  type Seen,
  type Summary,
  type Tag,
  type TagCounts,
  type TagList,
  type Target,
  type Update,
  type Workspace,
  type Workspaces
} from './api'
import { drawing } from './drawing'
import { number, plural } from './format'
import type { Picks } from './layers'
import { layers } from './layers.svelte'
import type { Place as Spot } from './menu'
import { forget, prepare } from './pictures'
import {
  all,
  isDocument,
  isPicture,
  isPlayed,
  quickFrame,
  quickPage,
  quickSound,
  quickView,
  seenFrame,
  seenPage,
  type Quick
} from './saving'
import { named, type Message } from './status'
import { carry, click, drop, NOTHING, reset, UNKNOWN, type Choice, type Known } from './tags'

/** A change of a tag list that can be taken back while the app is open. */
interface ListChange {
  list: number
  text: string
  /** The last change to files before it. Later ones have to be taken back first. */
  after: number
  undo: () => Promise<boolean>
}

const SHOWN_FOR = 5000
const REMEMBERED = 8

export type Dialog =
  | { kind: 'questions'; questions: Questions; change: Change }
  | { kind: 'settings' }
  | { kind: 'history' }
  | { kind: 'autoTag' }
  | { kind: 'errors'; title: string; errors: string[] }
  | {
      kind: 'name'
      title: string
      value: string
      button: string
      text?: string
      done: (name: string) => Promise<unknown>
    }
  | { kind: 'confirm'; title: string; text: string; button: string; done: () => Promise<unknown> }

/** The menu for a file, or for some layers of the one on screen. */
export interface FileMenu {
  at: Spot
  file: Row
  picks?: Picks
}

const NO_FILTER: Filter = { text: '', kinds: [], tagged: null, bookmarked: false, tag: null }

class App {
  boot = $state.raw<Boot>()!
  ready = $state(false)
  workspace = $state.raw<Workspace>()!
  workspaces = $state.raw<Workspace[]>([])
  settings = $state<Record<string, unknown>>({})

  library = $state.raw<Library>({
    total: 0,
    shown: 0,
    tagged: 0,
    bookmarked: 0,
    scanning: false,
    unreadable: []
  })
  focus = $state.raw<Focus>({
    position: null,
    shown: 0,
    selected: 0,
    seen: 0,
    file: null,
    tags: null,
    near: []
  })
  filter = $state.raw<Filter>(NO_FILTER)
  /** Goes up whenever the visible rows have to be read again. */
  version = $state(0)
  grid = $state(false)

  lists = $state.raw<Named[]>([])
  list = $state.raw<TagList | null>(null)
  /** `null` while the tags of a large selection are being read. */
  counts = $state.raw<TagCounts | null>(null)
  choice = $state.raw<Choice>(NOTHING)

  job = $state.raw<Job | null>(null)
  #changed = $state.raw<{ id: number; label: string } | null>(null)
  #listChanges = $state.raw<ListChange[]>([])
  #listChange = $derived.by(() => {
    const last = this.#listChanges.at(-1)
    return last && last.after >= (this.#changed?.id ?? 0) ? last : null
  })
  /** What undo would take back. */
  undoable = $derived(this.#listChange?.text ?? this.#changed?.label ?? null)

  /** What happened last, newest first. */
  messages = $state.raw<Message[]>([])
  #passing = $state.raw<Message | null>(null)
  /** Stays until someone has looked at it. */
  #waiting = $state.raw<Message | null>(null)
  message = $derived(this.#passing ?? this.#waiting)
  dialog = $state.raw<Dialog | null>(null)
  menu = $state.raw<FileMenu | null>(null)
  playing = $state.raw<Playing | null>(null)
  /** The document on screen, with the page that is in view. */
  page = $state.raw<{ path: string; count: number; now: number } | null>(null)
  /** The size of the picture or video on screen. */
  measured = $state.raw<{ path: string; width: number; height: number } | null>(null)
  /** Open menus and dialogs. The keys are for them meanwhile. */
  overlays = $state(0)
  /** For the time that a menu or dialog is open. Whoever calls this must not depend on the number it changes. */
  cover = () => {
    untrack(() => this.overlays++)
    return () => void this.overlays--
  }
  update = $state.raw<(Update & { progress: number | null }) | null>(null)

  known: Known = $derived(
    this.counts ? { total: this.counts.total, counts: new Map(this.counts.tags) } : UNKNOWN
  )

  /**
   * True from opening a folder until the user does something. Files can arrive in any order, and until
   * then the first one is shown, whichever that is by now.
   */
  #untouched = false
  #settling = false
  #busy = false
  #last: Promise<void> = Promise.resolve()
  #steps = 0
  #queue: Promise<unknown> = Promise.resolve()
  #timer = 0

  async start() {
    await Promise.all([
      on('library', (info) => this.#libraryChanged(info)),
      on('job', (job) => (this.job = job)),
      on('player', (playing) => {
        const now = this.playing
        if (playing.path !== now?.path || playing.seeks >= now.seeks) this.playing = playing
      }),
      on('update', (progress) => this.update && (this.update = { ...this.update, progress }))
    ])
    const boot = await api.boot()
    this.boot = boot
    this.settings = boot.settings
    this.workspace = boot.workspace
    this.workspaces = boot.workspaces
    this.lists = boot.lists
    this.grid = boot.settings.view === 'grid'
    await this.#loadList()
    await this.#readUndoable()
    this.ready = true
    await this.#open(boot.workspace)
    for (const text of boot.messages) this.say(text, { kind: 'note', stays: true })
    if (boot.updates) this.checkUpdate()
  }

  // Messages

  say(text: string, about: Partial<Omit<Message, 'text' | 'at'>> = {}) {
    const { kind = 'done', stays = kind === 'problem', show, errors } = about
    const message = { text, kind, stays, show, errors, at: Date.now() }
    this.messages = [message, ...this.messages].slice(0, REMEMBERED)
    this.#passing = stays ? null : message
    if (stays) this.#waiting = message
    this.release()
  }

  /** Keeps the message while the mouse is on it. */
  hold = () => clearTimeout(this.#timer)

  release = () => {
    clearTimeout(this.#timer)
    this.#timer = setTimeout(() => (this.#passing = null), SHOWN_FOR)
  }

  /** Someone has looked at what was there. */
  seen = () => {
    this.#passing = null
    this.#waiting = null
  }

  fail = (error: unknown) => this.say(String(error), { kind: 'problem' })

  async #readUndoable() {
    this.#changed = await api.undoable().catch(() => null)
  }

  /**
   * Runs tasks that change files one after another, so that quick presses are not lost, and reports
   * problems. During a long task, which shows its progress, further ones are not taken.
   */
  #work(task: () => Promise<unknown>): Promise<void> {
    if (this.job) return Promise.resolve()
    this.#last = this.#last.then(async () => {
      this.#busy = true
      try {
        await task()
      } catch (e) {
        this.fail(e)
      } finally {
        this.#busy = false
        this.job = null
        await this.#readUndoable()
      }
    })
    return this.#last
  }

  /** Once everything is done that was asked for. */
  done = () => this.#last

  #report(s: Summary) {
    const notes = [
      s.failed && `${plural(s.failed, 'file')} could not be changed`,
      s.notMoved && `${plural(s.notMoved, 'file')} not moved`,
      s.untaggable && `${plural(s.untaggable, 'file')} cannot hold tags`,
      s.cancelled && !s.label && 'cancelled, nothing was changed'
    ].filter(Boolean)
    if (!s.label && !notes.length) return
    const text = [s.label, notes.join(', ')].filter(Boolean).join('. ')
    this.say(text[0]!.toUpperCase() + text.slice(1), {
      kind: s.failed ? 'problem' : s.label ? 'done' : 'note',
      errors: s.errors
    })
  }

  // The list of files

  #libraryChanged(info: Library) {
    const news = info.unreadable.length > 0 && this.library.scanning && !info.scanning
    this.library = info
    this.version++
    if (news) {
      this.say(`${plural(info.unreadable.length, 'folder')} could not be read`, {
        kind: 'problem',
        errors: info.unreadable
      })
    }
    if (this.#busy) return
    if (!this.#untouched || this.focus.position === null) this.go({ to: 'stay' })
    else {
      this.#settling = true
      this.go({ to: 'first' }).finally(() => (this.#settling = false))
    }
    if (!info.scanning) this.#untouched = false
  }

  touch = () => {
    this.#untouched = false
  }

  #open(workspace: Workspace) {
    this.#untouched = workspace.current === null
    // It was about the folder before.
    this.seen()
    return api.openWorkspace(workspace.id)
  }

  /** Requests are answered in order. Steps that pile up while one is running become a single one. */
  go(target: Target): Promise<void> {
    if (target.to === 'step') {
      const waiting = this.#steps !== 0
      this.#steps += target.by
      if (waiting) return Promise.resolve()
    }
    const next = this.#queue.then(async () => {
      if (target.to === 'step') {
        target = { to: 'step', by: this.#steps }
        this.#steps = 0
        if (target.by === 0) return
      }
      await this.#receive(await api.go(target))
    })
    this.#queue = next.catch(this.fail)
    return this.#queue as Promise<void>
  }

  /** Selects only this file, unless it is selected already. */
  include = (position: number) => {
    this.#queue = this.#queue
      .then(async () => {
        const focus = await api.include(position)
        if (focus) await this.#receive(focus)
      })
      .catch(this.fail)
  }

  async #receive(focus: Focus) {
    const before = this.focus
    const same =
      before.file?.id === focus.file?.id &&
      before.file?.path === focus.file?.path &&
      before.selected === focus.selected
    this.focus = focus
    this.version++
    prepare(focus.file, focus.near)
    if (focus.tags) return this.#tagsRead(focus.tags, same)
    this.counts = null
    const counts = await api.selectionTags()
    if (counts && this.focus === focus) this.#tagsRead(counts, false)
  }

  #tagsRead(counts: TagCounts, same: boolean) {
    const unchanged = same && this.counts !== null && JSON.stringify(this.counts) === JSON.stringify(counts)
    this.counts = counts
    if (!unchanged) this.choice = carry(this.choice, this.known, this.list?.tags ?? [], this.grid)
  }

  async setFilter(change: Partial<Filter>) {
    this.filter = { ...this.filter, ...change }
    const wanted = this.filter
    const next = this.#queue.then(async () => {
      if (this.filter === wanted) await this.#receive(await api.setFilter(wanted))
    })
    this.#queue = next.catch((e) => {
      if (change.tag) this.filter = { ...this.filter, tag: null }
      this.fail(e)
    })
    await this.#queue
  }

  get filtered() {
    const { kinds, tagged, bookmarked, tag } = this.filter
    return kinds.length > 0 || tagged !== null || bookmarked || tag !== null
  }

  clearFilter = () => this.setFilter(NO_FILTER)

  async showGrid(grid: boolean) {
    if (this.grid === grid) return
    this.grid = grid
    this.set('view', grid ? 'grid' : 'single')
    // A click just before this, as in a double click, decides which file it is.
    await this.#queue
    const { position, selected } = this.focus
    if (!grid && selected !== 1 && position !== null) this.go({ to: 'at', position })
  }

  get showList() {
    return this.settings.list !== false
  }

  toggleList = () => this.set('list', !this.showList)

  get showLayers() {
    return this.settings.layers !== false
  }

  toggleLayers = () => this.set('layers', !this.showLayers)

  /** Reads the folder again. */
  refresh = async () => {
    forget()
    layers.forget()
    this.filter = { ...this.filter, tag: null }
    await this.change({ subfolders: this.workspace.subfolders })
  }

  bookmark = async (file: Row) => {
    await api.setBookmark(file, !file.bookmarked).catch(this.fail)
  }

  async clearHistory(what: History<boolean>, minutes: number | null) {
    await api.clearHistory(what, minutes)
    if (what.changes) this.#listChanges = []
    await this.#readUndoable()
    this.say('History cleared')
  }

  openFile = (inFolder = false, file: Row | null = this.focus.file) => {
    if (file) api.openFile(file, inFolder).catch(this.fail)
  }

  /** Opens the menu of a file at the mouse. */
  openMenu = (e: MouseEvent, file: Row, picks?: Picks) => {
    e.preventDefault()
    this.menu = { at: { x: e.clientX, y: e.clientY }, file, picks }
  }

  // Workspaces and settings

  set(key: string, value: unknown) {
    this.settings[key] = value
    api.setSetting(key, $state.snapshot(value)).catch(this.fail)
  }

  async #switch(task: () => Promise<Workspaces>) {
    try {
      const { all, active } = await task()
      const other = active.id !== this.workspace.id
      const list = active.listId !== this.workspace.listId
      this.workspaces = all
      this.workspace = active
      if (other) forget()
      if (other || list) await this.#loadList()
    } catch (e) {
      this.fail(e)
    }
  }

  openWorkspace = (id: number) => {
    this.filter = NO_FILTER
    this.choice = NOTHING
    return this.#switch(async () => {
      const { all } = await api.saveWorkspace($state.snapshot(this.workspace))
      await api.setFilter(NO_FILTER)
      return this.#open(all.find((w) => w.id === id)!)
    })
  }

  addWorkspace = async (name: string) => {
    const { all, active } = await api.addWorkspace(name)
    this.workspaces = all
    await this.openWorkspace(active.id)
  }

  deleteWorkspace = async () => {
    const { active } = await api.deleteWorkspace(this.workspace.id)
    this.filter = NO_FILTER
    await this.#switch(() => this.#open(active))
  }

  /** Changes the workspace and reads its folder again if that changed. */
  async change(change: Partial<Workspace>) {
    const reopen = 'folder' in change || 'subfolders' in change
    await this.#switch(async () => {
      const saved = await api.saveWorkspace({ ...$state.snapshot(this.workspace), ...change })
      return reopen ? this.#open(saved.active) : saved
    })
  }

  chooseFolder = async () => {
    const folder = await api.pickFolder()
    if (folder) await this.change({ folder })
  }

  chooseDestination = async () => {
    const moveTo = await api.pickFolder()
    if (moveTo) await this.change({ moveTo, moveOn: true })
  }

  toggleMove = () => {
    if (this.workspace.moveTo) return this.change({ moveOn: !this.workspace.moveOn })
    return this.chooseDestination()
  }

  // Tag lists

  async #loadList() {
    const id = this.workspace.listId ?? this.lists[0]?.id
    this.list = id === undefined ? null : await api.editList(id, { do: 'read' }).catch(() => null)
  }

  /** Shows another tag list. The selection goes back to what the files have. */
  openList = async (listId: number | null) => {
    this.lists = await api.lists()
    await this.change({ listId })
    await this.#loadList()
    this.choice = reset(this.known, this.list?.tags ?? [])
  }

  async editList(edit: ListEdit, id = this.list?.id): Promise<boolean> {
    if (id === undefined) return false
    try {
      const list = await api.editList(id, edit)
      if (this.list?.id === id) this.list = list
      if (edit.do === 'rename') this.lists = await api.lists()
      return true
    } catch (e) {
      this.fail(e)
      return false
    }
  }

  /** Adds tags to the list, making one first if there is none yet. */
  async addTags(names: string[], group: number | null) {
    if (!this.list) await this.openList(await api.addList('My tags'))
    const before = this.list?.tags.length ?? 0
    if (!(await this.editList({ do: 'addTags', names, group }))) return
    const added = (this.list?.tags.length ?? 0) - before
    const known = names.length - added
    if (names.length > 1) {
      this.say(`Added ${plural(added, 'tag')}${known ? `, ${number(known)} already in the list` : ''}`)
    }
  }

  /** Says what was deleted from this list, and notes how to take it back. */
  #deleted(what: string, note: string, list: number, restore: ListEdit) {
    const text = `Deleted ${what}`
    const change = { list, text, after: this.#changed?.id ?? 0, undo: () => this.editList(restore, list) }
    this.#listChanges = [...this.#listChanges, change]
    this.say(`${text}. ${note}`)
  }

  async deleteList(id: number) {
    await api.deleteList(id)
    this.#listChanges = this.#listChanges.filter((change) => change.list !== id)
    await this.openList(null)
  }

  async deleteTags(tags: Tag[]) {
    if (!this.list) return
    const { id } = this.list
    const order = this.list.tags.map((t) => t.id)
    if (!(await this.editList({ do: 'deleteTags', ids: tags.map((t) => t.id) }))) return
    this.choice = drop(
      this.choice,
      tags.map((t) => t.name),
      this.known
    )
    const what = tags.length === 1 ? named(tags[0]!.name) : plural(tags.length, 'tag')
    this.#deleted(`${what} from the list`, 'Files keep their tags', id, { do: 'restoreTags', tags, order })
  }

  async deleteGroup(group: Named) {
    if (!this.list) return
    const { id, groups, tags } = this.list
    const before = groups[groups.findIndex((g) => g.id === group.id) + 1]?.id ?? null
    const own = tags.filter((t) => t.group === group.id).map((t) => t.id)
    if (!(await this.editList({ do: 'deleteGroup', id: group.id }))) return
    const restore = { do: 'restoreGroup', group, before, tags: own } as const
    this.#deleted(`the group ${named(group.name)}`, 'Its tags are still in the list', id, restore)
  }

  async lock(tags: Tag[], locked: boolean) {
    if (!(await this.editList({ do: 'lockTags', ids: tags.map((t) => t.id), locked }))) return
    const names = new Set(tags.map((t) => t.name))
    const { on, keep, picked } = this.choice
    const rest = (set: ReadonlySet<string>) => [...set].filter((t) => !names.has(t))
    // Locking selects a tag and unlocking deselects it.
    this.choice = {
      on: new Set(locked ? [...on, ...names] : rest(on)),
      keep: new Set(rest(keep)),
      picked: new Set(rest(picked))
    }
  }

  // Tagging

  toggleTag(name: string, only: boolean) {
    const tag = this.list?.tags.find((t) => t.name === name)
    const unlock = tag?.locked && this.choice.on.has(name)
    this.choice = click(this.choice, name, only, this.list?.tags ?? [])
    if (tag && unlock) this.editList({ do: 'lockTags', ids: [tag.id], locked: false })
  }

  resetTags = () => {
    this.choice = reset(this.known, this.list?.tags ?? [])
  }

  /** Writes the tags, moves the files if that is on, and goes to the next file. */
  tag = () =>
    this.#work(async () => {
      await this.#queue
      // While settling, the file on screen is about to be another one.
      if (!this.counts || !this.focus.file || this.#settling || this.dialog) return
      await this.#apply({
        edit: { kind: 'set', on: [...this.choice.on], keep: [...this.choice.keep] },
        moveFiles: this.workspace.moveOn && this.workspace.moveTo !== null
      })
    })

  /** Goes on with a change after its questions were answered. */
  answer = (change: Change) => this.#work(() => this.#apply(change))

  async #apply(change: Change) {
    const result = await api.apply(change)
    if (result.state === 'ask') {
      this.dialog = { kind: 'questions', questions: result.questions, change }
      return
    }
    this.#report(result)
    await this.go(result.failed || result.cancelled ? { to: 'stay' } : { to: 'next' })
  }

  undo = () =>
    this.#work(async () => {
      if (!this.undoable) return this.say('Nothing to undo', { kind: 'note' })
      const change = this.#listChange
      if (change) {
        this.#listChanges = this.#listChanges.slice(0, -1)
        if (await change.undo()) this.say(`Undone: ${change.text}`, { kind: 'undone' })
        return
      }
      const { label, errors } = await api.undo()
      if (errors.length) {
        const help = 'If a file is open in another program, close it and undo again.'
        this.say(`Not everything could be undone: ${label}`, { kind: 'problem', errors: [...errors, help] })
      } else {
        // What it made is gone again.
        this.messages = this.messages.map((m) => (m.text.startsWith(label) ? { ...m, show: undefined } : m))
        this.say(`Undone: ${label}`, { kind: 'undone' })
      }
      await this.go({ to: 'stay' })
    })

  returnFile = (file: Row) =>
    this.#work(async () => {
      this.#report(await api.returnFile(file))
      await this.go({ to: 'stay' })
    })

  // Saving and copying

  /** The file that the keyboard saves and copies. */
  get target(): Row | null {
    const { file, selected } = this.focus
    return file && this.canExport(file) && (!this.grid || selected <= 1) ? file : null
  }

  canExport = (file: Row) => isPicture(file) || isDocument(file) || (isPlayed(file) && this.boot.clips)

  /** The time in a video, if its picture is on screen. */
  frameOf(file: Row): number | null {
    if (this.grid || file.kind !== 'video' || !this.canExport(file)) return null
    return this.playing?.path === file.path && this.playing.width > 0 ? this.playing.time : null
  }

  /** What can be saved of a file with one click. The first one is what Ctrl+S does. */
  quick = (file: Row): Quick[] => {
    if (!this.canExport(file)) return []
    if (isDocument(file)) return quickPage(this.pageOf(file))
    if (isPicture(file)) return [quickView(file, layers.view(file.path))]
    const time = this.frameOf(file)
    if (time !== null) return [quickFrame(time)]
    return file.kind === 'audio' ? [quickSound(file.name)] : []
  }

  /** The page in view, or the first one if the document is not on screen. */
  pageOf = (file: Row) => (this.page?.path === file.path ? this.page.now : 1)

  /** Saves what is chosen of a file. The file on screen stays the same. */
  save = (file: Row, { files, note }: Omit<Quick, 'text'>, place: Place = 'beside') =>
    this.#save((ask) => api.save(file, files, place, ask), note)

  /** Saves what `every` says for the selected files. */
  saveEvery = (every: Every, place: Place) => this.#save((ask) => api.saveEvery(every, place, ask), null)

  #save = (task: Parameters<typeof drawing<Saved>>[0], note: string | null) =>
    this.#work(async () => {
      const saved = await drawing(task)
      const { label, failed, errors, cancelled, path, listed } = saved
      const missed = failed && (failed === 1 ? errors[0] : `${plural(failed, 'file')} could not be saved`)
      const text = [label, missed, label && note].filter(Boolean).map((t) => String(t).replace(/\.$/, ''))
      if (text.length) {
        this.say(text.join('. '), {
          kind: failed ? 'problem' : 'done',
          show: path ? () => (listed ? this.show(path) : this.showInFolder(path)) : undefined,
          errors: failed > 1 ? errors : undefined
        })
      } else if (cancelled) this.say('Cancelled, nothing was saved', { kind: 'note' })
      await this.go({ to: 'stay' })
    })

  /** What is seen of a file and can be copied. */
  seenOf(file: Row): Seen | null {
    if (isDocument(file)) return seenPage(this.pageOf(file))
    if (isPicture(file)) return all(layers.numbers(file.path))
    const time = this.frameOf(file)
    return time === null ? null : seenFrame(time)
  }

  /** Copies a picture, the picture of a video, or a page of a document. */
  copy = (file: Row, seen: Seen) =>
    this.#work(async () => {
      await drawing((ask) => api.copy(file, seen, ask))
      this.say('Copied, paste it in any app')
    })

  /** Goes to a file, also if the filter hides it, or if it is in a folder that is not open any more. */
  show = async (path: string) => {
    await this.go({ to: 'file', path })
    if (this.focus.file?.path === path) return
    await this.clearFilter()
    await this.go({ to: 'file', path })
    if (this.focus.file?.path !== path) this.showInFolder(path)
  }

  showInFolder = (path: string) => api.showInFolder(path).catch(this.fail)

  autoTag = async () => {
    if (!this.workspace.autoTag.trim()) {
      this.dialog = { kind: 'autoTag' }
      return
    }
    await this.#work(async () => {
      this.#report(await api.autoTag())
      await this.go({ to: 'stay' })
    })
  }

  /** Renames or removes a tag in every listed file, after saying how many that are. */
  changeTagInFiles = (tag: string, to: string | null) =>
    this.#work(async () => {
      const count = await api.countWithTag(tag)
      if (count === 0) return this.say(`No file here has the tag ${named(tag)}`, { kind: 'note' })
      const files = plural(count, 'file')
      this.dialog = {
        kind: 'confirm',
        title: to === null ? `Remove ${tag} from ${files}?` : `Rename ${tag} to ${to} in ${files}?`,
        text: 'This changes the tag files in this folder. You can undo it.',
        button: to === null ? 'Remove' : 'Rename',
        done: () => this.#work(() => this.#tagChanged(api.changeTag(tag, to)))
      }
    })

  async #tagChanged(change: Promise<Changed>) {
    const result = await change
    if (result.state === 'done') this.#report(result)
    await this.go({ to: 'stay' })
  }

  // Updates

  /** Returns what to say about it, which is nothing if there is a new version. */
  checkUpdate = async (): Promise<string> => {
    try {
      const found = await api.checkUpdate()
      this.update = found && { ...found, progress: null }
      return found ? '' : 'This is the newest version.'
    } catch (e) {
      return String(e)
    }
  }

  /** Returns what went wrong. */
  installUpdate = async (): Promise<string> => {
    if (!this.update) return ''
    if (this.update.installs) this.update = { ...this.update, progress: 0 }
    try {
      await api.installUpdate()
      return ''
    } catch (e) {
      this.update = this.update && { ...this.update, progress: null }
      return String(e)
    }
  }
}

export const app = new App()
