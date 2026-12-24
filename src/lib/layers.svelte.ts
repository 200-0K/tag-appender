/** The layers of the Photoshop file on screen, and how the user wants to see them. The file itself never changes. */

import { api, type LayerRow, type Row, type Size } from './api'
import {
  change,
  listed,
  note,
  numbers,
  only,
  pick,
  same,
  type Changed,
  type Look,
  type Picks,
  type View
} from './layers'

const NONE: Picks = new Set()

class Layers {
  /** The file they belong to. */
  path = $state.raw<string | null>(null)
  rows = $state.raw<readonly LayerRow[]>([])
  /** Whether Photoshop saved the finished picture too. */
  finished = $state.raw(true)
  problem = $state.raw<string | null>(null)
  picks = $state.raw<Picks>(NONE)
  closed = $state.raw<Picks>(NONE)
  /** What was changed since the app was started, by the path of the file. */
  #changed = $state.raw<ReadonlyMap<string, Changed>>(new Map())

  looks: readonly Look[] = $derived((this.path && this.changed(this.path)?.looks) || this.rows)
  list = $derived(listed(this.rows, this.closed))
  isChanged = $derived(this.looks !== this.rows)

  /** Nothing if the user has not changed how this file is seen. */
  changed(path: string): Changed | null {
    return this.#changed.get(path) ?? null
  }

  view(path: string | null): View {
    const changed = path === null ? null : this.changed(path)
    const known = path !== null && path === this.path
    const { rows, looks } = changed ?? (known ? this : { rows: [], looks: [] })
    const drawn = changed !== null || (known && !this.finished)
    return { known, changed: changed !== null, drawn, rows, looks, note: drawn ? note(rows, looks) : null }
  }

  /** What it takes to draw a file as the user wants to see it, or nothing if that is how it was saved. */
  numbers(path: string): readonly number[] | null {
    const changed = this.changed(path)
    return changed && numbers(changed.looks)
  }

  /** Reads the layers of the file on screen. */
  async open(file: Row, screen: Size) {
    const { path } = file
    this.#wanted = path
    // For a moment, those of the last file stay, so that nothing flickers.
    const patience = setTimeout(() => this.#wanted === path && this.#show(null, []), 250)
    try {
      const { rows, finished } = await api.layers(file, screen)
      if (this.#wanted !== path) return
      this.#show(path, rows)
      this.finished = finished
    } catch (error) {
      if (this.#wanted === path) this.#show(path, [], String(error))
    } finally {
      clearTimeout(patience)
    }
  }
  #wanted: string | null = null

  #show(path: string | null, rows: readonly LayerRow[], problem: string | null = null) {
    // Another program can have changed the file since.
    if (path && this.changed(path) && this.changed(path)!.rows.length !== rows.length) this.reset(path)
    Object.assign(this, { path, rows, problem, picks: NONE, closed: NONE })
  }

  /** The files may be others now, or have other layers. */
  forget() {
    this.#changed = new Map()
    this.path = null
  }

  reset(path = this.path) {
    const changed = new Map(this.#changed)
    if (path) changed.delete(path)
    this.#changed = changed
  }

  #set(looks: Look[]) {
    if (!this.path) return
    if (same(looks, this.rows)) return this.reset()
    this.#changed = new Map(this.#changed).set(this.path, { rows: this.rows, looks })
  }

  /** The selected layers if this is one of them, and otherwise only this one. */
  with = (at: number): Picks => (this.picks.has(at) ? this.picks : new Set([at]))

  show = (picks: Picks, visible: boolean) => this.#set(change(this.looks, picks, { visible }))
  fade = (picks: Picks, opacity: number) => this.#set(change(this.looks, picks, { opacity }))
  only = (picks: Picks) => this.#set(only(this.rows, this.looks, picks))

  pick(at: number, add = false, range = false) {
    this.picks = pick(this.picks, at, this.list, add, range)
  }

  fold(group: number) {
    this.closed = new Set(
      this.closed.has(group) ? [...this.closed].filter((g) => g !== group) : [...this.closed, group]
    )
  }
}

export const layers = new Layers()
