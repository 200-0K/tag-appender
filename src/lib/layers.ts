/** The rules for showing and hiding the layers of a Photoshop file. A layer is known by its number in the file. */

import type { LayerRow } from './api'

export interface Look {
  readonly visible: boolean
  /** From 0 to 255. */
  readonly opacity: number
}
export type Picks = ReadonlySet<number>

/** The layers of a file and how the user wants to see them. */
export interface Changed {
  rows: readonly LayerRow[]
  looks: readonly Look[]
}

/** How a file is seen. */
export interface View extends Changed {
  /** Whether its layers have been read. */
  known: boolean
  /** Whether the user has changed which ones are seen. */
  changed: boolean
  /** Whether it is drawn here instead of showing Photoshop's own picture. */
  drawn: boolean
  /** What is missing then. */
  note: string | null
}

export const percent = (opacity: number) => Math.round((opacity / 255) * 100)
export const fromPercent = (percent: number) => Math.round((percent / 100) * 255)

/** The layer that each one is clipped to: the first below it in the same group that is not clipped itself. */
function bases(rows: readonly LayerRow[]) {
  const last = new Map<number | null, number>()
  return rows.map((row, at) => {
    if (row.clipped) return last.get(row.group) ?? null
    last.set(row.group, at)
    return null
  })
}

/** Which layers can be seen. Hidden groups hide what is in them, and hidden layers what is clipped to them. */
export function seen(rows: readonly LayerRow[], looks: readonly Look[]): boolean[] {
  const all: boolean[] = []
  const base = bases(rows)
  // What a layer depends on is a group, which comes after it, or a layer below it.
  const look = (at: number): boolean => {
    const { group } = rows[at]!
    const below = base[at] ?? null
    return (all[at] ??=
      looks[at]!.visible &&
      looks[at]!.opacity > 0 &&
      (group === null || look(group)) &&
      (below === null || look(below)))
  }
  rows.forEach((_, at) => look(at))
  return all
}

/** How many layers there are and how many can be seen. Groups do not count. */
export function count(rows: readonly LayerRow[], looks: readonly Look[]) {
  const shown = seen(rows, looks)
  const own = rows.flatMap((row, at) => (row.what === 'group' ? [] : [shown[at]]))
  return { seen: own.filter(Boolean).length, all: own.length }
}

function groupsOf(rows: readonly LayerRow[], at: number): number[] {
  const groups = []
  for (let group = rows[at]!.group; group !== null; group = rows[group]!.group) groups.push(group)
  return groups
}

/** Hides all other layers. What is in a chosen group stays as it is. */
export function only(rows: readonly LayerRow[], looks: readonly Look[], picks: Picks): Look[] {
  const base = bases(rows)
  const needed = new Set<number>()
  const need = (at: number) => {
    if (needed.has(at)) return
    needed.add(at)
    groupsOf(rows, at).forEach(need)
    // A layer that is clipped to another one cannot be seen without it.
    const below = base[at] ?? null
    if (below !== null) need(below)
  }
  picks.forEach(need)
  return looks.map((look, at) => {
    if (needed.has(at)) return { ...look, visible: true }
    return groupsOf(rows, at).some((group) => picks.has(group)) ? look : { ...look, visible: false }
  })
}

export const change = (looks: readonly Look[], picks: Picks, to: Partial<Look>): Look[] =>
  looks.map((look, at) => (picks.has(at) ? { ...look, ...to } : look))

export const same = (a: readonly Look[], b: readonly Look[]) =>
  a.length === b.length && a.every((l, at) => l.visible === b[at]!.visible && l.opacity === b[at]!.opacity)

/** What it takes to draw them. */
export const numbers = (looks: readonly Look[]) => looks.map((l) => (l.visible ? l.opacity : 0))

/** The numbers of the layers as they are listed, from the top to the bottom, without what is in closed groups. */
export const listed = (rows: readonly LayerRow[], closed: Picks): number[] =>
  rows
    .map((_, at) => at)
    .filter((at) => !groupsOf(rows, at).some((group) => closed.has(group)))
    .reverse()

export const depth = (rows: readonly LayerRow[], at: number) => groupsOf(rows, at).length

/** What a click on a layer selects, like in every list. Shift goes from the first one that was selected. */
export function pick(picks: Picks, at: number, list: readonly number[], add: boolean, range: boolean): Picks {
  const [first] = picks
  if (range && first !== undefined && list.includes(first)) {
    const [from, to] = [list.indexOf(first), list.indexOf(at)].sort((a, b) => a - b)
    return new Set([first, ...list.slice(from, to! + 1)])
  }
  if (add) return new Set(picks.has(at) ? [...picks].filter((p) => p !== at) : [...picks, at])
  return picks.size === 1 && picks.has(at) ? new Set() : new Set([at])
}

/** What is missing when a layer is drawn here, for itself and for a sentence with its name. */
export function missing(what: string): { text: string; of: (name: string) => string } {
  const part = what.toLowerCase()
  switch (what) {
    case 'Adjustment':
      return { text: 'It is not drawn', of: (name) => `The adjustment “${name}” is not drawn.` }
    case 'Artboard':
      return {
        text: 'Its background is not drawn',
        of: (name) => `The background of “${name}” is not drawn.`
      }
    case 'Effects':
      return { text: 'Its effects are not drawn', of: (name) => `The effects of “${name}” are not drawn.` }
    case 'Shadow':
    case 'Inner shadow':
    case 'Glow':
    case 'Bevel':
    case 'Satin':
    case 'Stroke':
    case 'Colour overlay':
    case 'Gradient overlay':
    case 'Pattern overlay':
    case 'Fill':
      return { text: `Its ${part} is not drawn`, of: (name) => `The ${part} of “${name}” is not drawn.` }
    default:
      return {
        text: 'It looks a little different in Photoshop',
        of: (name) => `“${name}” looks a little different in Photoshop.`
      }
  }
}

/** A sentence about what cannot be drawn of the layers that are seen. */
export function note(rows: readonly LayerRow[], looks: readonly Look[]): string | null {
  const shown = seen(rows, looks)
  const inexact = rows.filter((row, at) => row.inexact !== null && shown[at])
  if (inexact.length === 0) return null
  if (inexact.length === 1) return missing(inexact[0]!.inexact!).of(inexact[0]!.name)
  return `${inexact.length} layers look different in Photoshop.`
}
