/** The commands and events of the app's core. Mirrors `src-tauri/src/commands.rs`. */

import { Channel, convertFileSrc, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { drawSvg } from './svg'

export type Kind = 'image' | 'video' | 'audio' | 'document' | 'project' | 'other'
export type Viewer = 'picture' | 'player' | 'pdf' | 'text' | 'details'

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
  tagged: boolean
  moved: boolean
  bookmarked: boolean
  seen: boolean
  selected: boolean
  /** Made here and not looked at yet. */
  new: boolean
}

export interface FileInfo extends Row {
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
  file: FileInfo | null
  tags: TagCounts | null
  near: Row[]
}

export interface Library {
  total: number
  shown: number
  tagged: number
  bookmarked: number
  scanning: boolean
  unreadable: string[]
}

export interface Filter {
  text: string
  kind: Kind | null
  tagged: boolean | null
  bookmarked: boolean
  tag: string | null
}

export type Target =
  | { to: 'stay' | 'first' | 'next' | 'all' | 'none' }
  | { to: 'step'; by: number }
  | { to: 'at' | 'toggle' | 'range'; position: number }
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
  canUndo: boolean
  failed: number
  errors: string[]
  untaggable: number
  notMoved: number
  cancelled: boolean
}

export type Changed = { state: 'ask'; questions: Questions } | ({ state: 'done' } & Summary)

export type ListEdit =
  | { do: 'read' }
  | { do: 'rename' | 'addGroup'; name: string }
  | { do: 'addTags'; names: string[]; group: number | null }
  | { do: 'deleteTags'; ids: number[] }
  | { do: 'restoreTags'; tags: Tag[]; order: number[] }
  | { do: 'renameTag' | 'renameGroup'; id: number; name: string }
  | { do: 'lockTags'; ids: number[]; locked: boolean }
  | { do: 'moveTags'; ids: number[]; group: number | null; before: number | null }
  | { do: 'deleteGroup'; id: number }
  | { do: 'restoreGroup'; group: Named; before: number | null; tags: number[] }
  | { do: 'moveGroup'; id: number; before: number | null }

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
}

export type Format = 'png' | 'jpg' | 'webp'

/** A picture to be made from a file. */
export interface Wanted extends Seen {
  /** Is added to the name of the file, or is all of the new name. */
  name: { added: string } | { whole: string }
  format: Format
  /** For a JPG, up to 100. */
  quality: number
}

export type ClipFormat = 'mp4' | 'gif' | 'm4a' | 'mp3' | 'wav'

/** A part of a video or sound to be made from a file. */
export interface Clip {
  name: Wanted['name']
  format: ClipFormat
  /** In seconds. Without them, it is all of the file. */
  start: number | null
  end: number | null
  /** How many pixels the longer side of a GIF gets at most. */
  longest: number
}

/** What becomes of the selected files, by what they are. */
export interface Every {
  picture: Wanted | null
  video: Clip | null
  sound: Clip | null
}

/** A file that is drawn here, and only written by the app. */
export interface Drawn {
  /** What it is made from. */
  path: string
  name: Wanted['name']
  /** For a picture. Otherwise, a whole PDF is made here. */
  format: Format | null
  /** For a JPG, up to 100. */
  quality: number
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
  /** Whether it is in the list. */
  listed: boolean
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
  /** How often it was told to go somewhere. News with a lower number is older than that. */
  seeks: number
  /** Nothing is open, because the file is being moved or was let go of. */
  idle: boolean
  width: number
  height: number
  error: string | null
}

/** All but the first two stay as they are for the next file. */
export type PlayerSetting = 'pause' | 'time' | 'volume' | 'muted' | 'loop' | 'speed'

/** Numbers change when files come and go, so the path goes along to be sure. */
const known = ({ id, path }: Row) => ({ id, path })

type Ask = { id: number } & ({ kind: 'offered'; nth: number } | { kind: 'svg'; address: string; cut: Cut })

/** Answers when the app asks for what only the web view can draw. `draw` makes what was offered. */
function asking(draw?: (nth: number) => Promise<Uint8Array | Pixels>) {
  const answer = async (ask: Ask) => (ask.kind === 'svg' ? drawSvg(ask.address, ask.cut) : draw!(ask.nth))
  return new Channel<Ask>(async (ask) => {
    const headers: Record<string, string> = { id: String(ask.id) }
    const made = await answer(ask).catch((e) => ({ error: e instanceof Error ? e.message : String(e) }))
    if ('width' in made) headers.width = String(made.width)
    await invoke('deliver', 'pixels' in made ? made.pixels : made, { headers })
  })
}

export const api = {
  boot: () => invoke<Boot>('boot'),
  setSetting: (key: string, value: unknown) => invoke<void>('set_setting', { key, value }),

  saveWorkspace: (workspace: Workspace) => invoke<Workspaces>('save_workspace', { workspace }),
  addWorkspace: (name: string) => invoke<Workspaces>('add_workspace', { name }),
  deleteWorkspace: (id: number) => invoke<Workspaces>('delete_workspace', { id }),
  openWorkspace: (id: number) => invoke<Workspaces>('open_workspace', { id }),
  pickFolder: () => invoke<string | null>('pick_folder'),

  go: (target: Target) => invoke<Focus>('go', { target }),
  selectionTags: () => invoke<TagCounts | null>('selection_tags'),
  /** Pictures are made from the row at `visible` on. */
  rows: (start: number, count: number, visible: number) => invoke<Row[]>('rows', { start, count, visible }),
  setFilter: (request: Filter) => invoke<Focus>('set_filter', { request }),
  countWithTag: (tag: string) => invoke<number>('count_with_tag', { tag }),
  setBookmark: (file: Row, on: boolean) => invoke<void>('set_bookmark', { file: known(file), on }),
  /** How much there is from the last `minutes`, or from all time. */
  history: (minutes: number | null) => invoke<History<number>>('history', { minutes }),
  clearHistory: (what: History<boolean>, minutes: number | null) =>
    invoke<void>('clear_history', { what, minutes }),
  readText: (file: Row) => invoke<[string, boolean]>('read_text', { file: known(file) }),
  layers: (file: Row, screen: Size) => invoke<LayerList>('layers', { file: known(file), screen }),
  openFile: (file: Row, inFolder: boolean) => invoke<void>('open_file', { file: known(file), inFolder }),

  save: (file: Row, pictures: Wanted[], clips: Clip[], place: Place) =>
    invoke<Saved>('save', { file: known(file), pictures, clips, place, ask: asking() }),
  /** Saves what `every` says for the selected files, and what `draw` makes. */
  saveMany(
    every: Every,
    drawn: Drawn[],
    place: Place,
    draw: (nth: number) => Promise<Uint8Array | Pixels>
  ): Promise<Saved> {
    return invoke<Saved>('save_many', { every, drawn, place, ask: asking(draw) })
  },
  countSelected: () => invoke<Counted>('count_selected'),
  selectedDocuments: () => invoke<string[]>('selected_documents'),
  /** For what is drawn here, with four bytes for each pixel. */
  copyDrawing: ({ width, pixels }: Pixels) =>
    invoke<void>('copy_drawing', pixels, { headers: { width: String(width) } }),
  copy: (file: Row, seen: Seen) => invoke<void>('copy', { file: known(file), seen, ask: asking() }),
  showInFolder: (path: string) => invoke<void>('show_in_folder', { path }),

  apply: (change: Change) => invoke<Changed>('apply', { change }),
  changeTag: (tag: string, to: string | null) => invoke<Changed>('change_tag', { tag, to }),
  undoable: () => invoke<string | null>('undoable'),
  undo: () => invoke<{ label: string; errors: string[] }>('undo'),
  returnFile: (file: Row) => invoke<Summary>('return_file', { file: known(file) }),
  autoTag: () => invoke<Summary>('auto_tag'),
  cancel: () => invoke<void>('cancel'),

  editList: (list: number, edit: ListEdit) => invoke<TagList>('edit_list', { list, edit }),
  lists: () => invoke<Named[]>('lists'),
  addList: (name: string) => invoke<number>('add_list', { name }),
  deleteList: (id: number) => invoke<void>('delete_list', { id }),
  importLists: () => invoke<number | null>('import_lists'),

  play: (file: Row) => invoke<void>('play', { file: known(file) }),
  playerBounds: (bounds: Bounds | null) => invoke<void>('player_bounds', { bounds }),
  playerSet: (name: PlayerSetting, value: number | boolean) => invoke<void>('player_set', { name, value }),
  /** The video as it is seen, or `alone` without the area around it. */
  playerView: (alone: boolean) => invoke<ArrayBuffer>('player_view', { alone }),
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
  /** A click on the video, which is a window of its own above the interface. */
  tap: null
  /** A right click on it, in real pixels from its corner. */
  menu: Size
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
