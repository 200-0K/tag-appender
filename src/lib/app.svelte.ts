/** The state of the interface and what the user can do. Components read from `app` and call its methods. */

import { untrack } from 'svelte'
import {
  api,
  keyOf,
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
  type Section,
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
import type { Order } from './order'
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

const SHOWN_FOR = 5000
const REMEMBERED = 8

/** Changes something. Returns how to tell what came of it, and which file is looked at then. */
type Task = () => Promise<{ tell?: () => void; look?: Target } | void>

export type Dialog =
  | { kind: 'questions'; questions: Questions; change: Change }
  | { kind: 'settings'; page: 'general' | 'keys' | 'about' }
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
  | {
      kind: 'confirm'
      title: string
      text: string
      button: string
      /** It cannot be undone. */
      final?: boolean
      done: () => Promise<unknown>
    }
  | { kind: 'listText' }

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
    order: { by: 'name', reversed: false },
    scanning: false,
    unreadable: []
  })
  focus = $state.raw<Focus>({
    position: null,
    shown: 0,
    selected: 0,
    seen: 0,
    provisional: false,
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
  /** Files are being changed or copied. */
  #busy = $state(false)
  /** The user has cancelled it, but what is being written at this moment still has to come to an end. */
  stopping = $state(false)
  /**
   * Whether a long task with many steps is running. What is pressed while a single file is slow, or while a change to
   * files is about to end, waits its turn.
   */
  occupied = $derived((this.job?.total ?? 0) > 1 && !(this.stopping && this.#busy))
  /** What undo would take back. */
  undoable = $state.raw<{ id: number; label: string } | null>(null)

  /** What happened last, newest first. */
  messages = $state.raw<Message[]>([])
  #passing = $state.raw<Message | null>(null)
  /** Those that stay until someone has looked at them, newest first. */
  #unseen = $state.raw<Message[]>([])
  message = $derived(this.#passing ?? this.#unseen[0] ?? null)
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
  /** What came of looking for a new version, or of getting it. */
  updateAnswer = $state('')

  known: Known = $derived(
    this.counts ? { total: this.counts.total, counts: new Map(this.counts.tags) } : UNKNOWN
  )

  /**
   * True from opening a folder until the user does something. Files can arrive in any order, and until
   * then the first one is shown, whichever that is by now.
   */
  #untouched = false
  /** How often the user did something. */
  #touches = 0
  #settling = false
  #last: Promise<unknown> = Promise.resolve()
  /** When the newest task began, or sorting was asked for. */
  #began = 0
  /** The change to files that was asked for last, until it ends. */
  #change: Promise<boolean> | null = null
  /** Steps that are waiting for their turn. */
  #steps: { by: number; turn: Promise<void> } | null = null
  /** The filter that the list really has. */
  #applied = NO_FILTER
  /** The order that was asked for, until the list has it. */
  #ordering = $state.raw<Order | null>(null)
  /** Sorting, and what waits for it. */
  #sorting: Promise<unknown> = Promise.resolve()
  order: Order = $derived(this.#ordering ?? this.library.order)
  /** Goes up whenever the files were put into another order. */
  sorted = $state(0)
  /**
   * What the user asked for, one after another. Everything waits only for what was there when it was asked for,
   * because what comes later can wait for it.
   */
  #queue: Promise<unknown> = Promise.resolve()
  /** The question about the current file that is being answered. */
  #asking: Promise<unknown> = Promise.resolve()
  #timer = 0

  async start() {
    await Promise.all([
      on('library', (info) => this.#libraryChanged(info)),
      on('job', (job) => this.#jobChanged(job)),
      on('player', (playing) => {
        const now = this.playing
        if (playing.path !== now?.path || playing.asked >= now.asked) this.playing = playing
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
    this.#passing = stays ? null : message
    if (stays) {
      // The same problem again is still one problem.
      const same = this.#unseen.find((m) => m.text === text)
      if (same) message.errors = [...new Set([...(errors ?? []), ...(same.errors ?? [])])].slice(0, 20)
      this.#unseen = [message, ...this.#unseen.filter((m) => m !== same)]
    }
    this.messages = [message, ...this.messages].filter((m, i) => i < REMEMBERED || this.#unseen.includes(m))
    this.release()
  }

  /** Keeps the message while the mouse is on it. */
  hold = () => clearTimeout(this.#timer)

  release = () => {
    clearTimeout(this.#timer)
    this.#timer = setTimeout(() => (this.#passing = null), SHOWN_FOR)
  }

  /** Someone has looked at this message, or at all of them. */
  seen(message?: Message) {
    this.#passing = null
    this.#unseen = message ? this.#unseen.filter((m) => m !== message) : []
  }

  fail = (error: unknown) => this.say(String(error), { kind: 'problem' })

  async #readUndoable() {
    this.undoable = await api.undoable().catch(() => null)
  }

  /**
   * Runs tasks that change files one after another, so that quick presses are not lost, and reports
   * problems. During a long task with many steps, further ones are not taken, unless they are part of something that
   * was begun before. Returns whether there is something new to undo.
   *
   * What came of a task is told once it has ended, because what is pressed after reading it is not about this task any
   * more. Only the next task also waits until the files are shown as they are now.
   */
  #work(task: Task, begun = false): Promise<boolean> {
    if (this.occupied && !begun) return Promise.resolve(false)
    const ended = Promise.all([this.#last, this.#sorting]).then(async () => {
      const before = this.undoable?.id ?? 0
      this.#busy = true
      this.#began = Date.now()
      const outcome = await task().catch((e) => ({ tell: () => this.fail(e), look: undefined }))
      this.#jobChanged(null)
      await this.#readUndoable()
      outcome?.tell?.()
      return { look: outcome?.look, changed: (this.undoable?.id ?? 0) > before }
    })
    this.#last = ended.then(async ({ look }) => {
      if (look) await this.#look(look).catch(this.fail)
      this.#busy = false
    })
    return ended.then(({ changed }) => changed)
  }

  /** Does something that undo can take back. */
  async #changeFiles(task: Task, begun = false) {
    if (this.occupied && !begun) return
    const change = this.#work(task, begun)
    this.#change = change
    await change
    if (this.#change === change) this.#change = null
  }

  #jobChanged(job: Job | null) {
    this.job = job
    if (!job) this.stopping = false
    // What was said before it was asked for does not come back after it.
    else if (this.#passing && this.#passing.at < this.#began) this.#passing = null
  }

  cancel = () => {
    this.stopping = true
    api.cancel()
  }

  /** Once everything is done that was asked for. */
  done = () => this.#last

  #report(s: Summary) {
    const notes = [
      s.failed && `could not change ${plural(s.failed, 'file')}`,
      s.notMoved && `${plural(s.notMoved, 'file')} not moved`,
      s.untaggable && `${plural(s.untaggable, 'file')} cannot hold tags`,
      s.cancelled && !s.label && 'cancelled, nothing was changed'
    ].filter(Boolean)
    if (!s.label && !notes.length) return
    const more = notes.join(', ')
    this.say([s.label, more && more[0]!.toUpperCase() + more.slice(1)].filter(Boolean).join('. '), {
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
      this.say(`Could not read ${plural(info.unreadable.length, 'folder')}`, {
        kind: 'problem',
        errors: info.unreadable
      })
    }
    if (this.#busy) return
    if (!this.#untouched) this.go({ to: 'stay' })
    else {
      this.#settling = true
      this.go({ to: 'first' }).finally(() => (this.#settling = false))
    }
    if (!info.scanning) this.#untouched = false
  }

  touch = () => {
    this.#untouched = false
    this.#touches++
  }

  async #open(workspace: Workspace) {
    this.#untouched = workspace.current === null
    // It was about the folder before.
    this.seen()
    const opened = await api.openWorkspace(workspace.id)
    // So were the files with a tag.
    this.#applied = { ...this.#applied, tag: null }
    if (this.filter.tag !== null) this.filter = this.#applied
    return opened
  }

  /** Opens another workspace, without the filter of the one before. */
  async #enter(workspace: Workspace) {
    this.filter = NO_FILTER
    await api.setFilter(NO_FILTER)
    this.filter = this.#applied = NO_FILTER
    const opened = await this.#open(workspace)
    this.#ordering = null
    return opened
  }

  /** One question at a time, so that an older answer never comes after a newer one. */
  #ask(question: () => Promise<Focus | null | undefined>): Promise<void> {
    const answer = this.#asking.then(async () => {
      const focus = await question()
      if (focus) await this.#receive(focus)
    })
    this.#asking = answer.catch(() => {})
    return answer
  }

  /** Goes there right away. This is for what already had to wait for its turn. */
  #look = (target: Target) => this.#ask(() => api.go(target))

  go(target: Target): Promise<void> {
    if (target.to === 'step') return this.#step(target.by)
    return this.#inTurn(() => this.#look(target))
  }

  #inTurn(task: () => Promise<void>): Promise<void> {
    const turn = this.#queue.then(task).catch(this.fail)
    this.#queue = turn
    return turn
  }

  /** Steps that pile up become a single one, unless something else was asked for in between. */
  #step(by: number): Promise<void> {
    if (this.#steps && this.#steps.turn === this.#queue) {
      this.#steps.by += by
      return this.#steps.turn
    }
    const steps = { by, turn: Promise.resolve() }
    steps.turn = this.#inTurn(async () => {
      if (this.#steps === steps) this.#steps = null
      if (steps.by !== 0) await this.#look({ to: 'step', by: steps.by })
    })
    this.#steps = steps
    return steps.turn
  }

  /**
   * Changes the selected files. What was asked for before comes first, and what is asked for after it waits until it
   * is noted which files these are.
   */
  async #changeSelected(task: (noted: () => void) => ReturnType<Task>): Promise<void> {
    if (this.#ordering) return this.say('Wait until the files are sorted', { kind: 'note' })
    const before = this.#queue
    let change!: Promise<void>
    const noted = new Promise<void>((done) => {
      change = this.#changeFiles(async () => {
        await before
        return task(done)
      })
    })
    this.#queue = before.then(() => Promise.race([noted, change]))
    return change
  }

  /** Selects only this file, unless it is selected already. */
  include = (file: Row) => void this.#inTurn(() => this.#ask(() => api.include(file)))

  async #receive(focus: Focus) {
    const before = this.focus
    const key = ({ file }: Focus) => file && keyOf(file)
    const same = key(before) === key(focus) && before.selected === focus.selected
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
    const wanted = { ...this.filter, ...change }
    this.filter = wanted
    const filter = () => {
      const turn = this.#queue.then(async () => {
        if (this.filter !== wanted) return
        await this.#ask(async () => {
          const focus = await api.setFilter(wanted)
          this.#applied = wanted
          return focus
        })
      })
      const done = turn.catch((e) => {
        // Looking for the files with a tag can be cancelled. Never show another filter than the one the list has.
        if (this.filter === wanted) this.filter = this.#applied
        this.fail(e)
      })
      this.#queue = done
      return done
    }
    if (wanted.tag === null || !this.#ordering) return filter()
    // Sorting also goes through all files. Those can be looked at meanwhile, so this takes its turn only afterwards.
    this.#sorting = this.#sorting.then(filter)
    await this.#sorting
  }

  setOrder(order: Order) {
    // Files that are just being tagged come first, but during a long task there is no waiting. Sorting is one itself.
    const waits = this.#ordering !== null || !this.occupied
    this.#ordering = order
    this.#began = Date.now()
    const { id } = this.workspace
    const touches = this.#touches
    const before = [this.#queue, this.#sorting, waits ? this.#last : null]
    const sort = async () => {
      await Promise.all(before)
      // Files can be looked at meanwhile, in the order they still have.
      if (this.#ordering !== order || !(await api.sort(id, order))) return
      this.library = { ...this.library, order }
      this.sorted++
      await this.#ask(async () => {
        const focus = await api.go({ to: 'stay' })
        // The first file can still be another one, but not for someone who went on meanwhile.
        if (focus.provisional && this.library.scanning && this.#touches === touches) this.#untouched = true
        return focus
      })
    }
    this.#sorting = sort()
      .catch(this.fail)
      .then(() => {
        if (this.#ordering === order) this.#ordering = null
      })
    return this.#sorting
  }

  get filtered() {
    const { kinds, tagged, bookmarked, tag } = this.filter
    return kinds.length > 0 || tagged !== null || bookmarked || tag !== null
  }

  clearFilter = () => this.setFilter(NO_FILTER)

  showGrid(grid: boolean) {
    if (this.grid === grid) return
    this.grid = grid
    this.set('view', grid ? 'grid' : 'single')
    // Outside the grid, everything is about the one file on screen.
    if (!grid) this.go({ to: 'current' })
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
    await this.change({ subfolders: this.workspace.subfolders })
  }

  bookmark = async (file: Row) => {
    await api.setBookmark(file, !file.bookmarked).catch(this.fail)
  }

  async clearHistory(what: History<boolean>, minutes: number | null) {
    await api.clearHistory(what, minutes)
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
    this.choice = NOTHING
    return this.#switch(async () => {
      const { all } = await api.saveWorkspace($state.snapshot(this.workspace))
      return this.#enter(all.find((w) => w.id === id)!)
    })
  }

  addWorkspace = async (name: string) => this.openWorkspace(await api.addWorkspace(name))

  deleteWorkspace = async () => {
    const { active } = await api.deleteWorkspace(this.workspace.id)
    await this.#switch(() => this.#enter(active))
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
    const read = id === undefined ? null : await api.editList(id, { do: 'read' }).catch(() => null)
    this.list = read?.list ?? null
  }

  /** Shows another tag list. The selection goes back to what the files have. */
  openList = async (listId: number | null) => {
    this.lists = await api.lists()
    await this.change({ listId })
    await this.#loadList()
    this.choice = reset(this.known, this.list?.tags ?? [])
  }

  async editList(edit: ListEdit): Promise<boolean> {
    if (!this.list) return false
    const { id } = this.list
    try {
      const { list, label } = await api.editList(id, edit)
      if (this.list?.id === id) this.list = list
      if (label) {
        this.say(label)
        await this.#readUndoable()
      }
      if (edit.do === 'rename') this.lists = await api.lists()
      return true
    } catch (e) {
      this.fail(e)
      return false
    }
  }

  /** Makes the first list, for tags that need one. */
  async #haveList() {
    if (!this.list) await this.openList(await api.addList('My tags'))
  }

  async addTags(names: string[], group: number | null) {
    await this.#haveList()
    const before = this.list?.tags.length ?? 0
    if (!(await this.editList({ do: 'addTags', names, group }))) return
    const added = (this.list?.tags.length ?? 0) - before
    const known = names.length - added
    if (names.length > 1) {
      this.say(`Added ${plural(added, 'tag')}${known ? `, ${number(known)} already in the list` : ''}`)
    }
  }

  async deleteList(id: number) {
    await api.deleteList(id)
    await this.openList(null)
    // What was deleted from it cannot come back any more.
    await this.#readUndoable()
  }

  async deleteTags(tags: Tag[]) {
    if (await this.editList({ do: 'deleteTags', ids: tags.map((t) => t.id) })) this.#deselect(tags)
  }

  /** Makes the list look like a text. */
  async rewriteList(sections: Section[]): Promise<boolean> {
    await this.#haveList()
    const before = this.list?.tags ?? []
    if (!(await this.editList({ do: 'rewrite', sections }))) return false
    const kept = new Set(this.list?.tags.map((t) => t.id))
    this.#deselect(before.filter((t) => !kept.has(t.id)))
    return true
  }

  #deselect(tags: Tag[]) {
    this.choice = drop(
      this.choice,
      tags.map((t) => t.name),
      this.known
    )
  }

  /** Opens the copy, because that is the one to change. */
  async duplicateList({ id, name }: TagList) {
    try {
      await this.openList(await api.duplicateList(id))
      this.say(`Duplicated ${named(name)} as ${named(this.list!.name)}`)
    } catch (e) {
      this.fail(e)
    }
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
  tag = () => {
    const { filter } = this
    return this.#changeSelected(async (noted) => {
      // It is about the files of this filter, which can fail or change meanwhile.
      if (this.filter !== filter) {
        return { tell: () => this.say('Nothing was tagged, because the filter changed', { kind: 'note' }) }
      }
      // While settling, the file on screen is about to be another one.
      if (!this.counts || !this.focus.file || this.#settling || this.dialog) return
      const edit = { kind: 'set' as const, on: [...this.choice.on], keep: [...this.choice.keep] }
      const moveFiles = this.workspace.moveOn && this.workspace.moveTo !== null
      return this.#apply({ edit, moveFiles, answered: false }, noted)
    })
  }

  /** Goes on with a change after its questions were answered. It is known which files that is about. */
  answer = (change: Change) => this.#changeFiles(() => this.#apply(change, () => {}), true)

  async #apply(change: Change, noted: () => void): ReturnType<Task> {
    const result = await api.apply(change, noted)
    if (result.state === 'ask') {
      this.dialog = { kind: 'questions', questions: result.questions, change }
      return
    }
    const look = { to: result.failed || result.cancelled ? ('stay' as const) : ('next' as const) }
    return { tell: () => this.#report(result), look }
  }

  undo = () => {
    // While files are being changed, it is about that. If that comes to nothing, what was before it stays.
    const change = this.#change
    return this.#work(async () => {
      if (change && !(await change)) return
      if (!this.undoable) return { tell: () => this.say('Nothing to undo', { kind: 'note' }) }
      const { label, errors, part, list } = await api.undo()
      if (list !== null && list === this.list?.id) await this.editList({ do: 'read' })
      const tell = () => {
        if (errors.length) {
          const help = 'If a file is open in another program, close it and undo again.'
          this.say(`Not everything could be undone: ${label}`, { kind: 'problem', errors: [...errors, help] })
        } else if (part) this.say(`Undone in ${part}`, { kind: 'undone' })
        else this.say(`Undone: ${label}`, { kind: 'undone' })
      }
      return { tell, look: { to: 'stay' } }
    })
  }

  returnFile = (file: Row) =>
    this.#changeFiles(async () => {
      const result = await api.returnFile(file)
      return { tell: () => this.#report(result), look: { to: 'stay' } }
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
  saveEvery = (every: Every, place: Place) =>
    this.#changeSelected((noted) => this.#saved((ask) => api.saveEvery(every, place, ask, noted), null))

  #save = (task: Parameters<typeof drawing<Saved>>[0], note: string | null) =>
    this.#changeFiles(() => this.#saved(task, note))

  async #saved(task: Parameters<typeof drawing<Saved>>[0], note: string | null): ReturnType<Task> {
    const saved = await drawing(task)
    const { label, failed, errors, cancelled, path } = saved
    const missed = failed && (failed === 1 ? errors[0] : `Could not save ${plural(failed, 'file')}`)
    const text = [label, missed, label && note].filter(Boolean).map((t) => String(t).replace(/\.$/, ''))
    const tell = () => {
      if (text.length) {
        this.say(text.join('. '), {
          kind: failed ? 'problem' : 'done',
          show: path ? () => this.show(path) : undefined,
          errors: failed > 1 ? errors : undefined
        })
      } else if (cancelled) this.say('Cancelled, nothing was saved', { kind: 'note' })
    }
    return { tell, look: { to: 'stay' } }
  }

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
      return { tell: () => this.say('Copied, paste it in any app') }
    })

  /** Goes to a file, also if the filter hides it, or if it is in a folder that is not open any more. */
  show = async (path: string) => {
    if (!(await api.hasFile(path))) return api.showInFolder(path).catch(this.fail)
    await this.go({ to: 'file', path })
    if (this.focus.file?.path === path) return
    await this.clearFilter()
    await this.go({ to: 'file', path })
  }

  autoTag = async () => {
    if (!this.workspace.autoTag.trim()) {
      this.dialog = { kind: 'autoTag' }
      return
    }
    await this.#changeSelected(async (noted) => {
      const result = await api.autoTag(noted)
      return { tell: () => this.#report(result), look: { to: 'stay' } }
    })
  }

  /** Renames or removes a tag in every listed file, after saying how many that are. */
  changeTagInFiles = (tag: string, to: string | null) =>
    this.#changeFiles(async () => {
      const count = await api.countWithTag(tag)
      if (count === 0)
        return { tell: () => this.say(`No file here has the tag ${named(tag)}`, { kind: 'note' }) }
      const files = plural(count, 'file')
      this.dialog = {
        kind: 'confirm',
        title: to === null ? `Remove ${tag} from ${files}?` : `Rename ${tag} to ${to} in ${files}?`,
        text: 'This changes the tag files in this folder. You can undo it.',
        button: to === null ? 'Remove' : 'Rename',
        done: () => this.#changeFiles(() => this.#tagChanged(api.changeTag(tag, to)))
      }
    })

  async #tagChanged(change: Promise<Changed>): ReturnType<Task> {
    const result = await change
    return { tell: () => result.state === 'done' && this.#report(result), look: { to: 'stay' } }
  }

  // Updates

  checkUpdate = async () => {
    this.updateAnswer = ''
    try {
      const found = await api.checkUpdate()
      this.update = found && { ...found, progress: null }
      if (!found) this.updateAnswer = 'This is the newest version.'
    } catch (e) {
      this.updateAnswer = String(e)
    }
  }

  installUpdate = async () => {
    if (!this.update) return
    this.updateAnswer = ''
    if (this.update.installs) this.update = { ...this.update, progress: 0 }
    try {
      await api.installUpdate()
    } catch (e) {
      this.updateAnswer = String(e)
      if (this.dialog?.kind !== 'settings' || this.dialog.page !== 'about') this.fail(e)
    } finally {
      this.update = this.update && { ...this.update, progress: null }
    }
  }
}

export const app = new App()
