/**
 * Web views cannot make an element taller than about 33 million pixels, which a list with a million rows
 * exceeds. Beyond a limit the scroll bar therefore covers a shortened version of the list. Near both ends
 * the shortened version is exact, so the first and last rows scroll like in any other list.
 */

export const LIMIT = 8_000_000
const EXACT = 1_000_000

export class Scale {
  /** The height the scrolled element gets. */
  readonly height: number
  readonly shortened: boolean
  readonly #bar: number
  readonly end: number

  constructor(full: number, viewport: number) {
    this.shortened = full > LIMIT
    this.height = this.shortened ? LIMIT : full
    this.#bar = Math.max(0, this.height - viewport)
    this.end = Math.max(0, full - viewport)
  }

  get #stretch() {
    return (this.end - 2 * EXACT) / (this.#bar - 2 * EXACT)
  }

  /** From the scroll bar's position to the position in the full list. */
  toFull(bar: number): number {
    if (!this.shortened || bar <= EXACT) return Math.min(bar, this.end)
    if (bar >= this.#bar - EXACT) return this.end - (this.#bar - bar)
    return EXACT + (bar - EXACT) * this.#stretch
  }

  toBar(full: number): number {
    if (!this.shortened || full <= EXACT) return full
    if (full >= this.end - EXACT) return this.#bar - (this.end - full)
    return EXACT + (full - EXACT) / this.#stretch
  }
}
