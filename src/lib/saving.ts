/** What can be saved of a file with one click, and what that is called. */

import type { LayerRow, Row, Wanted } from './api'
import { plural } from './format'
import { count, note, numbers, only, type Look, type Picks } from './layers'

export interface Quick {
  text: string
  /** None if there is nothing to see. */
  pictures: Wanted[]
  /** What is missing in them. */
  note: string | null
}

export const isPicture = (file: Row) => file.viewer === 'picture'

/** The picture on screen. `changed` is there if the user has changed which layers are seen. */
export function quickView(
  file: Row,
  changed: { rows: readonly LayerRow[]; looks: readonly Look[] } | null
): Quick {
  if (changed) {
    const { rows, looks } = changed
    const { seen } = count(rows, looks)
    const view: Wanted = { name: plural(seen, 'layer'), format: 'png', looks: numbers(looks) }
    return { text: 'Save this view as PNG', pictures: seen ? [view] : [], note: note(rows, looks) }
  }
  const format = /\.png$/i.test(file.name) ? 'jpg' : 'png'
  const moves = /\.gif$/i.test(file.name)
  return {
    text: `Save ${moves ? 'first picture ' : ''}as ${format.toUpperCase()}`,
    pictures: [{ name: moves ? 'first picture' : 'copy', format, looks: null }],
    note: null
  }
}

/** Layers by themselves: all in one picture, and each in its own. */
export function quickLayers(rows: readonly LayerRow[], looks: readonly Look[], picks: Picks): Quick[] {
  // The others only change what is below them.
  const own = [...picks].filter((at) => rows[at]!.what !== 'adjustment').sort((a, b) => b - a)
  const alone = (picks: Picks) => only(rows, looks, picks)
  const picture = (name: string, picks: Picks): Wanted => ({
    name,
    format: 'png',
    looks: numbers(alone(picks))
  })
  const missing = note(rows, alone(new Set(own)))
  if (picks.size === 1) {
    const { name } = rows[[...picks][0]!]!
    const pictures = own.map((at) => picture(name || 'layer', new Set([at])))
    return [{ text: `Save “${name}” as PNG`, pictures, note: missing }]
  }
  const all = plural(own.length, 'layer')
  return [
    {
      text: `Save ${all} in one PNG`,
      pictures: own.length ? [picture(all, new Set(own))] : [],
      note: missing
    },
    {
      text: `Save as ${plural(own.length, 'separate PNG')}`,
      pictures: own.map((at) => picture(rows[at]!.name || 'layer', new Set([at]))),
      note: missing
    }
  ]
}
