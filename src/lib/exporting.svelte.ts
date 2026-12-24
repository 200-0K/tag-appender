/** The Export panel: what it is set to, for the file on screen or for the selected ones. */

import { api, type Counted, type Format, type Place, type Seen, type Wanted } from './api'
import { app } from './app.svelte'
import { largest, type Area } from './crop'
import { longest, newName, ratio, sized, usualFormat, type Shape } from './exporting'
import { plural } from './format'
import { count, note } from './layers'
import { layers } from './layers.svelte'
import { canExport, DPI, isDocument, QUALITY } from './saving'
import { pagesName } from './pages'
import type { Paper, Printer } from './pdf'

/** What is kept for the next time. */
interface Kept {
  /** For pictures. Until one is chosen, it is what suits the file. */
  format: Format | null
  /** For pages of documents, and how many pixels an inch gets if they become pictures. */
  paper: Paper['format']
  dpi: number
  quality: number
  place: Place
  limit: number | null
}

class Exporting {
  open = $state(false)
  shape = $state<Shape>('whole')
  /** How much of the size is left. */
  share = $state(1)
  #frame = $state.raw<{ path: string; area: Area } | null>(null)
  #typed = $state.raw<{ path: string; name: string } | null>(null)
  #pages = $state.raw<{ path: string; chosen: readonly number[] } | null>(null)
  /** What of the selected files can be exported. */
  counted = $state.raw<Counted>({ pictures: 0, layered: 0, documents: 0 })

  kept: Kept = $derived({
    format: null,
    paper: 'pdf',
    dpi: DPI,
    quality: QUALITY,
    place: 'beside',
    limit: null,
    ...(app.settings.export as Partial<Kept> | undefined)
  })

  /** Nothing if the file on screen cannot be exported. */
  file = $derived(!app.grid && app.focus.file && canExport(app.focus.file) ? app.focus.file : null)
  path = $derived(this.file?.path ?? null)
  isDocument = $derived(this.file !== null && isDocument(this.file))
  size = $derived(app.measured && app.measured.path === this.path ? app.measured : null)
  format: Format = $derived(this.kept.format ?? (this.file ? usualFormat(this.file.name) : 'jpg'))

  /** What is cut out, unless it is the whole picture. */
  area: Area | null = $derived.by(() => {
    if (!this.open || !this.size || this.shape === 'whole') return null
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
    const { changed, rows, looks } = this.layers
    return [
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
    if (app.grid) return this.counted.pictures + this.counted.documents > 0
    return this.isDocument ? this.pages.length > 0 : this.size !== null && !this.isEmpty
  }

  save = async () => {
    if (!this.ready) return
    const { quality, place, limit, dpi, paper } = this.kept
    const typed = this.#typed?.path === this.path && this.#typed!.name.trim() ? this.#typed : null
    const name = typed ? { whole: typed.name } : { added: this.#added }
    const picture: Wanted = { name, format: this.format, quality, ...this.seen }
    if (!this.file) {
      const every = { ...picture, looks: null, area: null, longest: limit }
      return app.saveMany(this.counted.pictures ? every : null, this.#everyPage, place)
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
