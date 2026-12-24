/** The Export panel: what it is set to, for the file on screen or for the selected ones. */

import { api, type Clip, type Counted, type Format, type Place, type Seen, type Wanted } from './api'
import { app } from './app.svelte'
import { largest, type Area } from './crop'
import { longest, newName, ratio, sized, usualFormat, type Shape, type Sound, type Video } from './exporting'
import { plural } from './format'
import { count, note } from './layers'
import { layers } from './layers.svelte'
import { DPI, GIF, isDocument, isPlayed, QUALITY } from './saving'
import { pagesName } from './pages'
import type { Paper, Printer } from './pdf'
import { timeName } from './time'

/** What is kept for the next time. */
interface Kept {
  /** For pictures. Until one is chosen, it is what suits the file. */
  format: Format | null
  /** For pages of documents, and how many pixels an inch gets if they become pictures. */
  paper: Paper['format']
  dpi: number
  quality: number
  /** For videos, for sounds, and how large a GIF gets at most. */
  video: Video
  sound: Sound
  gif: number
  place: Place
  limit: number | null
}

const NOTHING: Counted = { pictures: 0, layered: 0, videos: 0, sounds: 0, documents: 0 }

/** Parts of video and sound are at least this long, in seconds. */
const SHORTEST = 0.05

class Exporting {
  open = $state(false)
  shape = $state<Shape>('whole')
  /** How much of the size is left. */
  share = $state(1)
  #frame = $state.raw<{ path: string; area: Area } | null>(null)
  #typed = $state.raw<{ path: string; name: string } | null>(null)
  #pages = $state.raw<{ path: string; chosen: readonly number[] } | null>(null)
  /** What of the selected files can be exported. */
  counted = $state.raw(NOTHING)
  /** What is taken from a video: a part of it, one picture, or its sound. */
  what = $state<'video' | 'still' | 'sound'>('video')
  #part = $state.raw<{ path: string; start: number; end: number } | null>(null)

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
  format: Format = $derived(this.kept.format ?? (this.file ? usualFormat(this.file.name) : 'jpg'))

  /** What is cut out, unless it is the whole picture. */
  area: Area | null = $derived.by(() => {
    if (!this.open || !this.size || !this.isPicture || this.shape === 'whole') return null
    return this.#frame?.path === this.path ? this.#frame.area : largest(this.size, ratio(this.shape))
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

  /** The layers as they are seen, and whether that is drawn here instead of Photoshop's own picture. */
  layers = $derived.by(() => {
    const changed = this.path === null ? null : layers.changed(this.path)
    const known = layers.path === this.path
    const { rows, looks } = changed ?? (known ? layers : { rows: [], looks: [] })
    return { known, changed, drawn: changed !== null || (known && !layers.finished), rows, looks }
  })
  /** What is missing in the picture, compared to Photoshop. */
  note = $derived(this.layers.drawn ? note(this.layers.rows, this.layers.looks) : null)
  isEmpty = $derived(this.layers.changed !== null && count(this.layers.rows, this.layers.looks).seen === 0)

  /** The part that is chosen, in seconds. At first, it is all of the file. */
  part = $derived(
    this.#part?.path === this.path ? this.#part! : { start: 0, end: this.#playing?.duration ?? 0 }
  )
  isTrimmed = $derived(this.part.start > 0 || this.part.end < (this.#playing?.duration ?? 0))

  /** Shows the picture at this time, and stays there. The controls of the player know how. */
  cut: (time: number) => void = () => {}

  /** The other end stays where it is. */
  setPart({ start, end }: { start?: number; end?: number }) {
    const [part, duration] = [this.part, this.#playing?.duration ?? 0]
    if (this.path === null || duration <= SHORTEST) return
    this.#part = {
      path: this.path,
      start: Math.max(0, Math.min(start ?? part.start, part.end - SHORTEST)),
      end: Math.min(duration, Math.max(end ?? part.end, part.start + SHORTEST))
    }
  }

  /** The format of the new video or sound. */
  clip = $derived(
    this.taken === 'sound' ? this.kept.sound : this.kept.video === 'mp3' ? 'mp4' : this.kept.video
  )

  /** The pages that are chosen, from the first to the last. At first, it is the one in view. */
  get pages(): readonly number[] {
    if (!this.isDocument || app.page?.path !== this.path) return []
    return this.#pages?.path === this.path ? this.#pages!.chosen : [app.page!.now]
  }
  set pages(chosen: Iterable<number>) {
    if (this.path !== null) this.#pages = { path: this.path, chosen: [...chosen].sort((a, b) => a - b) }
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
      /\.gif$/i.test(this.file.name) && 'first picture',
      this.#cut && 'part'
    ]
      .filter(Boolean)
      .join(' - ')
  })
  /** Without the ending. */
  get name(): string {
    if (!this.file) return ''
    return this.#typed?.path === this.path
      ? this.#typed!.name
      : newName(this.file.name, this.#added, this.kept.place)
  }
  set name(name: string) {
    this.#typed = this.path === null ? null : { path: this.path, name }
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

  toggle = () => {
    if (this.open || this.file || (app.grid && app.focus.selected > 0)) this.open = !this.open
  }

  keep = (change: Partial<Kept>) => app.set('export', { ...this.kept, ...change })

  setShape(shape: Shape) {
    this.shape = shape
    this.#frame = null
  }

  setArea(area: Area) {
    if (this.path !== null) this.#frame = { path: this.path, area }
  }

  async choosePlace() {
    const at = await api.pickFolder()
    if (at) this.keep({ place: { at } })
  }

  get ready() {
    if (app.job) return false
    if (app.grid) return this.found > 0
    if (this.isDocument) return this.pages.length > 0
    if (this.isTrimming) return this.#playing !== null
    return this.size !== null && !this.isEmpty
  }

  /** How many of the selected files can be exported. */
  found = $derived(this.counted.pictures + this.counted.videos + this.counted.sounds + this.counted.documents)

  count = async () => {
    const counted = app.grid && app.focus.file ? await api.countSelected() : NOTHING
    this.counted = app.boot.clips ? counted : { ...counted, videos: 0, sounds: 0 }
  }

  save = async () => {
    if (!this.ready) return
    const { quality, place, limit, dpi, paper, video, sound, gif } = this.kept
    const typed = this.#typed?.path === this.path && this.#typed!.name.trim() ? this.#typed : null
    const name = typed ? { whole: typed.name } : { added: this.#added }
    const picture: Wanted = { name, format: this.format, quality, ...this.seen }
    if (!this.file) {
      const clip = { name: { added: '' }, start: null, end: null, longest: gif }
      const every = {
        picture: this.counted.pictures ? { ...picture, looks: null, area: null, longest: null, limit } : null,
        video: this.counted.videos ? { ...clip, format: video } : null,
        sound: this.counted.sounds ? { ...clip, format: sound } : null
      }
      return app.saveMany(every, this.#everyPage, place)
    }
    if (this.isDocument) {
      const { path, pages, isEach } = this
      const numbered = (page: number) =>
        typed ? { whole: `${typed.name.trim()} ${page}` } : { added: `page ${page}` }
      const papers = (isEach ? pages.map((page) => [page]) : [pages]).map((pages): Paper => ({
        ...{ path: path!, pages, format: paper, quality, dpi },
        name: isEach ? numbered(pages[0]!) : name
      }))
      await app.save(this.file, { pictures: [], papers, note: null }, place)
    } else if (this.isTrimming) {
      const { start, end } = this.part
      // Without an end, it does not matter if the file is a little longer than it says.
      const isWhole = end >= (this.#playing?.duration ?? 0)
      const clip: Clip = {
        name,
        format: this.clip,
        start: start || null,
        end: isWhole ? null : end,
        longest: gif
      }
      await app.save(this.file, { pictures: [], clips: [clip], note: null }, place)
    } else await app.save(this.file, { pictures: [picture], note: null }, place)
    // The next one gets a name of its own.
    if (this.#typed === typed) this.resetName()
  }

  /** One picture of each page of the selected documents. */
  #everyPage = async (printer: Printer): Promise<Paper[]> => {
    if (!this.counted.documents) return []
    const { quality, dpi } = this.kept
    const format = this.pictureOfPage
    const documents = await api.selectedDocuments()
    const papers: Paper[] = []
    for (const [at, path] of documents.entries()) {
      if (app.cancelled) break
      if (documents.length > 1) {
        app.job = { label: 'Counting pages', done: at, total: documents.length, percent: false }
      }
      // One that cannot be opened says why when its first page is asked for.
      const count = await printer.count(path).catch(() => 1)
      for (let page = 1; page <= count; page++) {
        papers.push({ path, name: { added: `page ${page}` }, pages: [page], format, quality, dpi })
      }
    }
    return papers
  }
}

export const exporting = new Exporting()
