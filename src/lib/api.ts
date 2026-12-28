/** The commands and events of the app's core. Mirrors `src-tauri/src/commands.rs`. */

import { Channel, convertFileSrc, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { Order } from './order'

export type Kind = 'image' | 'video' | 'audio' | 'document' | 'project' | 'other'
export type Viewer = 'picture' | 'player' | 'pdf' | 'text' | 'details'
/** What kind of picture it is. Drawings have no pixels, and those with layers are from Photoshop. */
export type Nature = 'plain' | 'photo' | 'drawing' | 'animation' | 'layers'

export interface Workspace {
  id: number
  name: string
  folder: string | null
  subfolders: boolean
  current: string | null
  moveTo: string | null
  moveOn: boolean
  listId: number | null
  autoTag: string
}

export interface Named {
  id: number
  name: string
}

export interface Tag extends Named {
  group: number | null
  locked: boolean
}

export interface TagList extends Named {
  groups: Named[]
  tags: Tag[]
}

export interface Row {
  id: number
  name: string
  folder: string
  path: string
  kind: Kind
  viewer: Viewer
  nature: Nature
  tagged: boolean
  moved: boolean
  bookmarked: boolean
  seen: boolean
  selected: boolean
  /** Made here and not looked at yet. */
  new: boolean
}

export interface FileInfo extends Row {
  /** Its folder, from the opened one on. */
  whereabouts: string
  size: number | null
  created: number | null
  modified: number | null
  /** Where the file was before it was moved. */
  movedFrom: string | null
}

/** A layer of a Photoshop file. */
export interface LayerRow {
  name: string
  what: 'group' | 'picture' | 'adjustment'
  visible: boolean
  /** From 0 to 255. */
  opacity: number
  clipped: boolean
  /** What cannot be drawn like Photoshop does. */
  inexact: string | null
  group: number | null
}

export interface LayerList {
  /** From the bottom to the top. A group comes after the layers in it. */
  rows: LayerRow[]
  /** Whether Photoshop saved the finished picture too. */
  finished: boolean
}

export type Size = [width: number, height: number]

export interface TagCounts {
  total: number
  tags: [string, number][]
  without_tag_file: number
}

export interface Focus {
  position: number | null
  shown: number
  selected: number
  /** Files looked at since the folder was opened. */
  seen: number
  /** It is only the first file so far, and nobody chose it. */
  provisional: boolean
  file: FileInfo | null
  tags: TagCounts | null
  near: Row[]
}

export interface Library {
  total: number
  shown: number
  tagged: number
  bookmarked: number
  order: Order
  scanning: boolean
  unreadable: string[]
}

export interface Filter {
  text: string
  /** All of them if there are none here. */
  kinds: readonly Kind[]
  tagged: boolean | null
  bookmarked: boolean
  tag: string | null
}

/** Numbers change when files come and go or are sorted, so the path goes along to be sure. */
export type Known = Pick<Row, 'id' | 'path'>
export const known = ({ id, path }: Known): Known => ({ id, path })

/** What tells a file from others in the list. Names that are not valid text can look the same, but not their numbers. */
export const keyOf = ({ id, path }: Known) => (path.includes('\uFFFD') ? id : path)

export type Target =
  | { to: 'stay' | 'current' | 'first' | 'start' | 'end' | 'next' | 'all' | 'none' }
  | { to: 'step'; by: number }
  | ({ to: 'at' | 'toggle' | 'range' } & Known)
  | { to: 'bookmark'; forward: boolean }
  | { to: 'file'; path: string }

/** One value for each kind of history. */
export type History<T> = Record<'viewed' | 'moved' | 'changes' | 'bookmarks', T>

export type Shared = 'rename' | 'share'
export type Clash = 'keepBoth' | 'replace' | 'skip'

export interface Change {
  edit: { kind: 'set'; on: string[]; keep: string[] } | null
  moveFiles: boolean
  shared?: Shared
  clash?: Clash
  /** Whether this goes on after a question. It is about the same files then, whichever are selected by now. */
  answered: boolean
}

export interface Questions {
  shared: { tag_file: string; notes: boolean; renames: [string, string][] }[]
  sharedCount: number
  clashes: { name: string; keep_both: string }[]
  clashCount: number
  replaceable: number
}

export interface Summary {
  label: string
  failed: number
  errors: string[]
  untaggable: number
  notMoved: number
  cancelled: boolean
}

export type Changed = { state: 'ask'; questions: Questions } | ({ state: 'done' } & Summary)

/** A group with its tags as they are written in a text, or the tags without a group. */
export interface Section {
  group: string | null
  tags: string[]
}

export type ListEdit =
  | { do: 'read' }
  | { do: 'rename' | 'addGroup'; name: string }
  | { do: 'addTags'; names: string[]; group: number | null }
  | { do: 'deleteTags'; ids: number[] }
  | { do: 'renameTag' | 'renameGroup'; id: number; name: string }
  | { do: 'lockTags'; ids: number[]; locked: boolean }
  | { do: 'moveTags'; ids: number[]; group: number | null; before: number | null }
  | { do: 'deleteGroup'; id: number }
  | { do: 'moveGroup'; id: number; before: number | null }
  | { do: 'rewrite'; sections: Section[] }

export interface Boot {
  version: string
  dataFile: string
  settings: Record<string, unknown>
  workspace: Workspace
  workspaces: Workspace[]
  lists: Named[]
  messages: string[]
  player: boolean
  /** Whether parts of video and sound can be saved. */
  clips: boolean
  /** Where the web view has to get video and sound from, if not from `media:`. */
  stream: string | null
  updates: boolean
  canReplace: boolean
}

export interface Workspaces {
  all: Workspace[]
  active: Workspace
}

export interface Update {
  version: string
  /** Whether the app can install it by itself. */
  installs: boolean
}

export interface Job {
  label: string
  done: number
  /** Is 0 until it is known. */
  total: number
  /** The numbers are hundredths of one file, not files. */
  percent: boolean
}

/** The part of a picture that is wanted, and its size. */
export interface Cut {
  /** What is cut out, from a picture `of` this size. */
  area: { at: Size; size: Size; of: Size } | null
  /** How many pixels the longer side gets. Only a drawing can get more than it has. */
  longest: number | null
  /** How many it gets at most, also for a drawing. */
  limit?: number | null
}

/** How a file is seen, and which part of it. */
export interface Seen extends Cut {
  /** For the layers of a Photoshop file, from 0 for hidden to 255. Without them, it is the finished picture. */
  looks: readonly number[] | null
  /** For the picture of a video at this time. */
  at?: number
  /** For a document. */
  page?: Page
}

/** A page of a document, and how many pixels an inch of it gets. */
export interface Page {
  number: number
  dpi: number
}

export type Format = 'png' | 'jpg' | 'webp'

export interface Picture extends Seen {
  format: Format
  /** For a JPG, up to 100. */
  quality: number
}

export type ClipFormat = 'mp4' | 'gif' | 'm4a' | 'mp3' | 'wav'

/** A part of a video or sound. */
export interface Clip {
  format: ClipFormat
  /** In seconds. Without them, it is all of the file. */
  start: number | null
  end: number | null
  /** How many pixels the longer side of a GIF gets at most. */
  longest: number
}

/** Is added to the name of the file, or is all of the new name. */
export type Name = { added: string } | { whole: string }

/** A new file to be made from another one. `pages` of a PDF become one of their own. */
export type Wanted = { name: Name } & (
  ({ kind: 'picture' } & Picture) | { kind: 'pages'; pages: readonly number[] } | ({ kind: 'clip' } & Clip)
)

/** What becomes of the selected files, by what they are. */
export interface Every {
  picture: Wanted | null
  video: Wanted | null
  sound: Wanted | null
  /** One picture of each page. */
  document: { format: Format; quality: number; dpi: number } | null
}

export interface Pixels {
  width: number
  /** Four bytes for each pixel. */
  pixels: Uint8Array
}

/** What of the selected files can be exported. */
export interface Counted {
  pictures: number
  /** How many of the pictures are from Photoshop. */
  layered: number
  videos: number
  sounds: number
  documents: number
}

/** Where new files go. `exports` is a folder of this name in the opened one. */
export type Place = 'beside' | 'exports' | { at: string }

export interface Saved extends Summary {
  /** The first new file. */
  path: string | null
}

export interface Bounds {
  x: number
  y: number
  width: number
  height: number
}

export interface Playing {
  path: string
  time: number
  duration: number
  paused: boolean
  ended: boolean
  /** How often it was told to pause, to play or to go somewhere. News with a lower number is older than that. */
  asked: number
  /** Nothing is open, because the file is being moved or was let go of. */
  idle: boolean
  /** Whether there is something to see, which is a video or a cover. `null` until that is known. */
  picture: boolean | null
  width: number
  height: number
  error: string | null
}

/** All but the first two stay as they are for the next file. */
export type PlayerSetting = 'pause' | 'time' | 'volume' | 'muted' | 'loop' | 'speed'

/** What the app asks for while it saves or copies. */
export type Ask = { id: number } & (
  | { kind: 'svg'; address: string; cut: Cut }
  | ({ kind: 'page'; path: string } & Page)
  | { kind: 'pages'; path: string; pages: number[] }
  | { kind: 'count'; path: string }
)

/** The answer: the picture, the file, how many pages there are, or why there is nothing. */
export type Made = Pixels | Uint8Array | { count: number } | { error: string }

export function deliver(id: number, made: Made) {
  const headers: Record<string, string> = { id: String(id) }
  if ('width' in made) headers.width = String(made.width)
  return invoke<void>('deliver', 'pixels' in made ? made.pixels : made, { headers })
}

export const api = {
  boot: () => invoke<Boot>('boot'),
  setSetting: (key: string, value: unknown) => invoke<void>('set_setting', { key, value }),

  saveWorkspace: (workspace: Workspace) => invoke<Workspaces>('save_workspace', { workspace }),
  addWorkspace: (name: string) => invoke<number>('add_workspace', { name }),
  deleteWorkspace: (id: number) => invoke<Workspaces>('delete_workspace', { id }),
  openWorkspace: (id: number) => invoke<Workspaces>('open_workspace', { id }),
  pickFolder: () => invoke<string | null>('pick_folder'),

  go: (target: Target) => invoke<Focus>('go', { target }),
  hasFile: (path: string) => invoke<boolean>('has_file', { path }),
  /** `null` if the file was selected already. */
  include: (file: Known) => invoke<Focus | null>('include', { file: known(file) }),
  selectionTags: () => invoke<TagCounts | null>('selection_tags'),
  rows: (start: number, count: number) => invoke<Row[]>('rows', { start, count }),
  /** Says which rows are there. Their thumbnails are made first, beginning with the row at `visible`. */
  rowsOnScreen: (start: number, count: number, visible: number) =>
    invoke<void>('rows_on_screen', { start, count, visible }),
  setFilter: (request: Filter) => invoke<Focus>('set_filter', { request }),
  /** Whether this workspace is still the open one. */
  sort: (workspace: number, order: Order) => invoke<boolean>('sort', { workspace, order }),
  countWithTag: (tag: string) => invoke<number>('count_with_tag', { tag }),
  setBookmark: (file: Row, on: boolean) => invoke<void>('set_bookmark', { file: known(file), on }),
  /** How much there is from the last `minutes`, or from all time. */
  history: (minutes: number | null) => invoke<History<number>>('history', { minutes }),
  clearHistory: (what: History<boolean>, minutes: number | null) =>
    invoke<void>('clear_history', { what, minutes }),
  readText: (file: Row) => invoke<[string, boolean]>('read_text', { file: known(file) }),
  layers: (file: Row, screen: Size) => invoke<LayerList>('layers', { file: known(file), screen }),
  openFile: (file: Row, inFolder: boolean) => invoke<void>('open_file', { file: known(file), inFolder }),

  save: (file: Row, wanted: Wanted[], place: Place, ask: Channel<Ask>) =>
    invoke<Saved>('save', { file: known(file), wanted, place, ask }),
  /** Saves what `every` says for the selected files. */
  saveEvery: (every: Every, place: Place, ask: Channel<Ask>, noted: () => void) =>
    invoke<Saved>('save_every', { every, place, ask, noted: new Channel(noted) }),
  countSelected: () => invoke<Counted>('count_selected'),
  copy: (file: Row, seen: Seen, ask: Channel<Ask>) => invoke<void>('copy', { file: known(file), seen, ask }),
  copyText: (text: string) => invoke<void>('copy_text', { text }),
  showInFolder: (path: string) => invoke<void>('show_in_folder', { path }),

  /** `noted` is called when other files can be selected, because from then on it is known which ones this is about. */
  apply: (change: Change, noted: () => void) =>
    invoke<Changed>('apply', { change, noted: new Channel(noted) }),
  changeTag: (tag: string, to: string | null) => invoke<Changed>('change_tag', { tag, to }),
  undoable: () => invoke<{ id: number; label: string } | null>('undoable'),
  /** Also returns the tag list that something was put back into. */
  undo: () => invoke<{ label: string; errors: string[]; part: string | null; list: number | null }>('undo'),
  returnFile: (file: Row) => invoke<Summary>('return_file', { file: known(file) }),
  autoTag: (noted: () => void) => invoke<Summary>('auto_tag', { noted: new Channel(noted) }),
  cancel: () => invoke<void>('cancel'),

  /** Returns how the list looks now, and what was done if that can be undone. */
  editList: (list: number, edit: ListEdit) =>
    invoke<{ list: TagList; label: string | null }>('edit_list', { list, edit }),
  lists: () => invoke<Named[]>('lists'),
  addList: (name: string) => invoke<number>('add_list', { name }),
  /** Returns the copy. */
  duplicateList: (list: number) => invoke<number>('duplicate_list', { list }),
  deleteList: (id: number) => invoke<void>('delete_list', { id }),
  importLists: () => invoke<number | null>('import_lists'),

  play: (file: Row) => invoke<void>('play', { file: known(file) }),
  playerBounds: (bounds: Bounds | null) => invoke<void>('player_bounds', { bounds }),
  playerSet: (name: PlayerSetting, value: number | boolean) => invoke<void>('player_set', { name, value }),
  stopPlayer: () => invoke<void>('stop_player'),
  /** Tells how loud each part is, from 0 to 255, and tells it again as more is known. */
  waves: (file: Row, duration: number, tell: (levels: number[]) => void) =>
    invoke<void>('waves', { file: known(file), duration, tell: new Channel(tell) }),
  maximizeButton: (bounds: Bounds) => invoke<void>('maximize_button', { bounds }),

  checkUpdate: () => invoke<Update | null>('check_update'),
  installUpdate: () => invoke<void>('install_update')
}

interface Events {
  library: Library
  job: Job | null
  player: Playing
  update: number
  /** What the mouse does on the maximize button, where only Windows can see it. */
  maximize: 'over' | 'out' | 'click'
}

export const on = <K extends keyof Events>(name: K, handler: (value: Events[K]) => void) =>
  listen<Events[K]>(name, (event) => handler(event.payload))

/** Where an element is in the window, in real pixels. */
export function boundsOf(node: Element): Bounds {
  const { x, y, width, height } = node.getBoundingClientRect()
  const real = (n: number) => Math.round(n * devicePixelRatio)
  return { x: real(x), y: real(y), width: real(width), height: real(height) }
}

/** The address of a file (`file`) or of a picture of it. `src-tauri/src/media.rs` answers. */
export const url = (path: string, as: 'file' | 'view' | 'quick' | 'part' | 'thumb' | 'layers' | 'layer') =>
  convertFileSrc(`${as}/${path}`, 'media')
