/** The Export panel: what it is set to, for the file on screen or for the selected ones. */

import { api, type Format, type Place, type Seen, type Wanted } from './api'
import { app } from './app.svelte'
import { largest, type Area } from './crop'
import { longest, newName, ratio, sized, usualFormat, type Shape } from './exporting'
import { plural } from './format'
import { count, note } from './layers'
import { layers } from './layers.svelte'
import { isPicture, QUALITY } from './saving'

/** What is kept for the next time. */
interface Kept {
  format: Format | null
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
  /** How many of the selected files are pictures, and how many of those are from Photoshop. */
  pictures = $state.raw<[number, number]>([0, 0])

  kept: Kept = $derived({
    format: null,
    quality: QUALITY,
    place: 'beside',
    limit: null,
    ...(app.settings.export as Partial<Kept> | undefined)
  })

  /** Nothing if the file on screen cannot be exported. */
  file = $derived(!app.grid && app.focus.file && isPicture(app.focus.file) ? app.focus.file : null)
  path = $derived(this.file?.path ?? null)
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

  #added = $derived.by(() => {
    if (!this.file) return this.kept.limit === null ? '' : String(this.kept.limit)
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
    return !app.job && (app.grid ? this.pictures[0] > 0 : this.size !== null && !this.isEmpty)
  }

  save = async () => {
    if (!this.ready) return
    const { quality, place, limit } = this.kept
    const typed = this.#typed?.path === this.path && this.#typed!.name.trim() ? this.#typed : null
    const name = typed ? { whole: typed.name } : { added: this.#added }
    const picture: Wanted = { name, format: this.format, quality, ...this.seen }
    if (!this.file) return app.saveSelected({ ...picture, looks: null, area: null, longest: limit }, place)
    await app.save(this.file, { pictures: [picture], note: null }, place)
    // The next one gets a name of its own.
    if (this.#typed === typed) this.resetName()
  }
}

export const exporting = new Exporting()
