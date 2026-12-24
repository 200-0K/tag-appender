/** The Export panel: what it is set to, for the file on screen or for the selected ones. */

import {
  api,
  type ClipFormat,
  type Counted,
  type Every,
  type Format,
  type Name,
  type Place,
  type Row,
  type Seen,
  type Wanted
} from './api'
import { app } from './app.svelte'
import { largest, type Area } from './crop'
import {
  longest,
  newName,
  ratio,
  sized,
  usualFormat,
  type Paper,
  type Shape,
  type Sound,
  type Video
} from './exporting'
import { plural } from './format'
import { count } from './layers'
import { layers } from './layers.svelte'
import { all, DPI, GIF, isDocument, isPlayed, QUALITY, seenPage } from './saving'
import { pagesName } from './pages'
import { timeName } from './time'

/** What is kept for the next time. */
interface Kept {
  /** For pictures. Until one is chosen, it is what suits the file. */
  format: Format | null
  /** For pages of documents, and how many pixels an inch gets if they become pictures. */
  paper: Paper
  dpi: number
  quality: number
  /** For videos, for sounds, and how large a GIF gets at most. */
  video: Video
  sound: Sound
  gif: number
  place: Place
  limit: number | null
}

/** What was chosen for one file. It does not count for the next one. */
interface Of<T> {
  path: string
  value: T
}

const NOTHING: Counted = { pictures: 0, layered: 0, videos: 0, sounds: 0, documents: 0 }

/** Parts of video and sound are at least this long, in seconds. */
const SHORTEST = 0.05

class Exporting {
  open = $state(false)
  shape = $state<Shape>('whole')
  /** How much of the size is left. */
  share = $state(1)
  #frame = $state.raw<Of<Area> | null>(null)
  #typed = $state.raw<Of<string> | null>(null)
  #pages = $state.raw<Of<readonly number[]> | null>(null)
  /** What of the selected files can be exported. */
  counted = $state.raw(NOTHING)
  /** What is taken from a video: a part of it, one picture, or its sound. */
  what = $state<'video' | 'still' | 'sound'>('video')
  #part = $state.raw<Of<{ start: number; end: number }> | null>(null)

  kept: Kept = $derived({
    format: null,
    paper: 'pdf',
    dpi: DPI,
    quality: QUALITY,
    video: 'mp4',
    sound: 'm4a',
    gif: GIF,
    place: 'beside',
    limit: null,
    ...(app.settings.export as Partial<Kept> | undefined)
  })

  #now<T>(chosen: Of<T> | null): T | null {
    return chosen !== null && chosen.path === this.path ? chosen.value : null
  }
  #forNow<T>(value: T): Of<T> | null {
    return this.path === null ? null : { path: this.path, value }
  }

  /** Nothing if the file on screen cannot be exported. */
  file = $derived(!app.grid && app.focus.file && app.canExport(app.focus.file) ? app.focus.file : null)
  path = $derived(this.file?.path ?? null)
  isDocument = $derived(this.file !== null && isDocument(this.file))
  /** What is taken from the file on screen, if it is a video or sound. */
  taken = $derived(
    this.file && isPlayed(this.file) ? (this.file.kind === 'audio' ? 'sound' : this.what) : null
  )
  isStill = $derived(this.taken === 'still')
  isTrimming = $derived(this.open && this.taken !== null && !this.isStill)
  /** It becomes a picture, of which one can take a part. */
  isPicture = $derived(this.file !== null && !this.isDocument && (this.taken === null || this.isStill))
  #playing = $derived(app.playing?.path === this.path ? app.playing : null)

  size = $derived(app.measured && app.measured.path === this.path ? app.measured : null)
  format: Format = $derived(this.kept.format ?? (this.file ? usualFormat(this.file.nature) : 'jpg'))

  /** What is cut out, unless it is the whole picture. */
  area: Area | null = $derived.by(() => {
    if (!this.open || !this.size || !this.isPicture || this.shape === 'whole') return null
    return this.#now(this.#frame) ?? largest(this.size, ratio(this.shape))
  })
  #cut = $derived(
    this.area && this.size && (this.area.width < this.size.width || this.area.height < this.size.height)
      ? this.area
      : null
  )

  /** The size of the new picture with this share of what is cut out. */
  sizeWith(share: number): [number, number] | null {
    const from = this.area ?? this.size
    return from && sized(from.width, from.height, longest(from.width, from.height, share))
  }

  layers = $derived(layers.view(this.path))
  isEmpty = $derived(this.layers.changed && count(this.layers.rows, this.layers.looks).seen === 0)

  /** The part that is chosen, in seconds. At first, it is all of the file. */
  part = $derived(this.#now(this.#part) ?? { start: 0, end: this.#playing?.duration ?? 0 })
  isTrimmed = $derived(this.part.start > 0 || this.part.end < (this.#playing?.duration ?? 0))

  /** Shows the picture at this time, and stays there. The controls of the player know how. */
  cut: (time: number) => void = () => {}

  /** The other end stays where it is. */
  setPart({ start, end }: { start?: number; end?: number }) {
    const [part, duration] = [this.part, this.#playing?.duration ?? 0]
    if (duration <= SHORTEST) return
    this.#part = this.#forNow({
      start: Math.max(0, Math.min(start ?? part.start, part.end - SHORTEST)),
      end: Math.min(duration, Math.max(end ?? part.end, part.start + SHORTEST))
    })
  }

  /** The format of the new video or sound. */
  clip = $derived(
    this.taken === 'sound' ? this.kept.sound : this.kept.video === 'mp3' ? 'mp4' : this.kept.video
  )

  /** The pages that are chosen, from the first to the last. At first, it is the one in view. */
  get pages(): readonly number[] {
    if (!this.isDocument || app.page?.path !== this.path) return []
    return this.#now(this.#pages) ?? [app.page!.now]
  }
  set pages(chosen: Iterable<number>) {
    this.#pages = this.#forNow([...chosen].sort((a, b) => a - b))
  }
  /** In the grid, documents always become pictures. */
  pictureOfPage = $derived(this.kept.paper === 'pdf' ? 'png' : this.kept.paper)
  /** Whether each page gets a file of its own. */
  isEach = $derived(this.isDocument && this.kept.paper !== 'pdf' && this.pages.length > 1)

  #added = $derived.by(() => {
    if (!this.file) return this.kept.limit === null ? '' : String(this.kept.limit)
    // The number is added to each.
    if (this.isEach) return 'page'
    if (this.isDocument) return this.pages.length === app.page?.count ? '' : pagesName(this.pages)
    if (this.isTrimming) return this.isTrimmed ? 'part' : ''
    const time = this.isStill && timeName(this.#playing?.time ?? 0)
    const { changed, rows, looks } = this.layers
    return [
      time,
      changed && plural(count(rows, looks).seen, 'layer'),
      this.file.nature === 'animation' && 'first picture',
      this.#cut && 'part'
    ]
      .filter(Boolean)
      .join(' - ')
  })
  /** Without the ending. */
  get name(): string {
    if (!this.file) return ''
    return this.#now(this.#typed) ?? newName(this.file.name, this.#added, this.kept.place)
  }
  set name(name: string) {
    this.#typed = this.#forNow(name)
  }
  resetName = () => (this.#typed = null)

  /** The part and the size, for saving and for copying. */
  seen: Seen = $derived.by(() => {
    const [cut, size] = [this.#cut, this.size]
    const from = cut ?? size
    return {
      looks: this.path === null ? null : layers.numbers(this.path),
      ...(this.taken !== null && { at: this.#playing?.time ?? 0 }),
      area: cut &&
        size && { at: [cut.x, cut.y], size: [cut.width, cut.height], of: [size.width, size.height] },
      longest: from && longest(from.width, from.height, this.share)
    }
  })

  /** What is copied of a file, if anything. In the panel, it can be a part of the picture. */
  seenOf(file: Row): Seen | null {
    const seen = app.seenOf(file)
    return seen && this.open && this.path === file.path && !this.isDocument ? this.seen : seen
  }

  toggle = () => {
    if (this.open || this.file || (app.grid && app.focus.selected > 0)) this.open = !this.open
  }

  keep = (change: Partial<Kept>) => app.set('export', { ...this.kept, ...change })

  setShape(shape: Shape) {
    this.shape = shape
    this.#frame = null
  }

  setArea(area: Area) {
    this.#frame = this.#forNow(area)
  }

  async choosePlace() {
    const at = await api.pickFolder()
    if (at) this.keep({ place: { at } })
  }

  get ready() {
    if (app.occupied) return false
    if (app.grid) return this.found > 0
    if (this.isDocument) return this.pages.length > 0
    if (this.isTrimming) return this.#playing !== null
    return this.size !== null && !this.isEmpty
  }

  /** How many of the selected files can be exported. */
  found = $derived(this.counted.pictures + this.counted.videos + this.counted.sounds + this.counted.documents)

  count = async () => {
    this.counted = app.grid && app.focus.file ? await api.countSelected() : NOTHING
  }

  save = async () => {
    if (!this.ready) return
    const { place } = this.kept
    if (!this.file) return app.saveEvery(this.#every, place)
    const typed = this.#typed
    await app.save(this.file, { files: this.#files, note: null }, place)
    // The next one gets a name of its own.
    if (this.#typed === typed) this.resetName()
  }

  get #files(): Wanted[] {
    const { quality, dpi, paper, gif: longest } = this.kept
    const typed = this.#now(this.#typed)?.trim()
    const name: Name = typed ? { whole: typed } : { added: this.#added }
    if (this.isDocument) {
      const { pages } = this
      if (paper === 'pdf') return [{ name, kind: 'pages', pages }]
      const numbered = (page: number) => (typed ? { whole: `${typed} ${page}` } : { added: `page ${page}` })
      return pages.map((page) => ({
        name: this.isEach ? numbered(page) : name,
        kind: 'picture',
        format: paper,
        quality,
        ...seenPage(page, dpi)
      }))
    }
    if (this.isTrimming) {
      // Without an end, it does not matter if the file is a little longer than it says.
      const isWhole = this.part.end >= (this.#playing?.duration ?? 0)
      const [start, end] = [this.part.start || null, isWhole ? null : this.part.end]
      return [{ name, kind: 'clip', format: this.clip, start, end, longest }]
    }
    return [{ name, kind: 'picture', format: this.format, quality, ...this.seen }]
  }

  /** What becomes of the selected files. */
  get #every(): Every {
    const { quality, limit, dpi, video, sound, gif: longest } = this.kept
    const { pictures, videos, sounds, documents } = this.counted
    const clip = (format: ClipFormat): Wanted => {
      return { name: { added: '' }, kind: 'clip', format, start: null, end: null, longest }
    }
    const picture: Wanted = {
      name: { added: this.#added },
      kind: 'picture',
      format: this.format,
      quality,
      ...all(null),
      limit
    }
    return {
      picture: pictures ? picture : null,
      video: videos ? clip(video) : null,
      sound: sounds ? clip(sound) : null,
      document: documents ? { format: this.pictureOfPage, quality, dpi } : null
    }
  }
}

export const exporting = new Exporting()
