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

/** What is known of a long list: the rows from `first` on. */
export interface Part<T> {
  first: number
  rows: readonly T[]
}

/**
 * The rows to show: `amount` of them from `from` on. If those are not known yet, it is the nearest ones that are, because
 * something else for a moment is better than nothing. But there are never more than the `count` of all rows. Lines of
 * `across` rows stay complete.
 */
export function nearest<T>(
  { first, rows }: Part<T>,
  from: number,
  amount: number,
  count: number,
  across = 1
): Part<T> {
  const end = first + rows.length
  const lowest = Math.ceil(first / across) * across
  const highest = Math.floor((end >= count ? end - 1 : end - amount) / across) * across
  const start = Math.max(lowest, Math.min(from, highest))
  return { first: start, rows: rows.slice(start - first, start - first + Math.min(amount, count)) }
}

/** What to read, so that scrolling on does not have to wait. Nothing if enough is known on both sides. */
export function missing<T>(
  { first, rows }: Part<T>,
  from: number,
  amount: number,
  count: number
): [start: number, amount: number] | null {
  const spare = Math.max(200, 2 * amount)
  const [start, end] = [from - spare / 2, from + amount + spare / 2]
  if (first <= Math.max(0, start) && first + rows.length >= Math.min(count, end)) return null
  const at = Math.max(0, from - spare)
  return [at, from + amount + spare - at]
}
