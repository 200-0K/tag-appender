/**
 * Which tags the selected files will have after pressing Tag.
 *
 * One file and many files follow the same rules: `on` ends up on every file, `keep` stays on the files
 * that already have it, and everything else is removed.
 */

export interface Choice {
  on: ReadonlySet<string>
  /** Tags only some of the files have, left as they are. */
  keep: ReadonlySet<string>
  /** The part of `on` that was clicked rather than read from a file. */
  picked: ReadonlySet<string>
}

/** The tags the selected files have now, and on how many of them. */
export interface Known {
  total: number
  counts: ReadonlyMap<string, number>
}

export interface ListTag {
  name: string
  locked: boolean
}

export type Mark = 'off' | 'all' | 'some' | 'new' | 'gone'

export const NOTHING: Choice = { on: new Set(), keep: new Set(), picked: new Set() }
export const UNKNOWN: Known = { total: 0, counts: new Map() }

const locked = (list: readonly ListTag[]) => list.filter((t) => t.locked).map((t) => t.name)

/** The tags as they are in the files, plus locked ones. */
export const reset = (known: Known, list: readonly ListTag[]): Choice => choose([], [], known, list)

/** Whether `reset` would change nothing. */
export function isReset(choice: Choice, known: Known, list: readonly ListTag[]): boolean {
  const { on, keep } = reset(known, list)
  const same = (a: ReadonlySet<string>, b: ReadonlySet<string>) =>
    a.size === b.size && [...a].every((tag) => b.has(tag))
  return same(on, choice.on) && same(keep, choice.keep)
}

/**
 * The starting point for the next file. What was selected before stays selected if it is in the tag list.
 * In the grid that only goes for tags that were clicked, so that one batch does not colour the next.
 */
export function carry(previous: Choice, known: Known, list: readonly ListTag[], grid: boolean): Choice {
  return choose(grid ? previous.picked : previous.on, previous.picked, known, list)
}

function choose(
  carried: Iterable<string>,
  picked: Iterable<string>,
  known: Known,
  list: readonly ListTag[]
): Choice {
  const listed = new Set(list.map((t) => t.name))
  const on = new Set([...carried].filter((t) => listed.has(t)).concat(locked(list)))
  const keep = new Set<string>()
  for (const [tag, count] of known.counts) {
    if (count === known.total) on.add(tag)
    else if (!on.has(tag)) keep.add(tag)
  }
  return { on, keep, picked: new Set([...picked].filter((t) => listed.has(t))) }
}

/** A plain click selects only this tag, or nothing if it was selected. Ctrl+click changes just this tag. */
export function click(choice: Choice, tag: string, only: boolean, list: readonly ListTag[]): Choice {
  const turnOn = !choice.on.has(tag)
  const without = (set: ReadonlySet<string>) => new Set([...set].filter((t) => t !== tag))
  const on = only ? new Set(locked(list).filter((t) => t !== tag)) : without(choice.on)
  const picked = only ? new Set<string>() : without(choice.picked)
  if (turnOn) {
    on.add(tag)
    picked.add(tag)
  }
  return { on, keep: only ? new Set() : without(choice.keep), picked }
}

/** Deselects tags, except those that some of the files have already. */
export function drop(choice: Choice, tags: readonly string[], known: Known): Choice {
  const gone = new Set(tags.filter((t) => !known.counts.has(t)))
  const without = (set: ReadonlySet<string>) => new Set([...set].filter((t) => !gone.has(t)))
  return { on: without(choice.on), keep: choice.keep, picked: without(choice.picked) }
}

export function mark(tag: string, choice: Choice, known: Known): Mark {
  const count = known.counts.get(tag) ?? 0
  if (choice.on.has(tag)) return count > 0 && count === known.total ? 'all' : 'new'
  if (count === 0) return 'off'
  return choice.keep.has(tag) ? 'some' : 'gone'
}

/** How many tags would be added to and removed from at least one file. */
export function difference(choice: Choice, known: Known): { adds: number; removes: number } {
  let adds = 0
  let removes = 0
  for (const tag of choice.on) if ((known.counts.get(tag) ?? 0) < known.total) adds++
  for (const tag of known.counts.keys()) if (!choice.on.has(tag) && !choice.keep.has(tag)) removes++
  return { adds, removes }
}

/** What a search compares, as `folded` does for file names: `cafe` finds `Café`, and `テスト` finds `ﾃｽﾄ`. */
export const fold = (text: string): string =>
  text
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase()
    .replaceAll('ς', 'σ')
    .replaceAll('ı', 'i')

/**
 * Splits typed or pasted text into tags: commas, also those of Japanese, Chinese and Arabic, and line breaks
 * separate, repeats are dropped.
 */
export const split = (text: string): string[] => [
  ...new Set(
    text
      .normalize('NFC')
      .split(/[,，､、،\r\n]/)
      .map((t) => t.trim())
      .filter(Boolean)
  )
]
