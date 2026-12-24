/** What can be saved of a file with one click, and what that is called. */

import type { Clip, ClipFormat, Format, LayerRow, Row, Seen, Wanted } from './api'
import { extension, plural } from './format'
import type { Paper } from './pdf'
import { count, note, numbers, only, type Look, type Picks } from './layers'
import { timeName } from './time'

export interface Quick {
  text: string
  /** None if there is nothing to see. */
  pictures: Wanted[]
  /** The same for pages of a document. */
  papers?: Paper[]
  /** The same for parts of video and sound. */
  clips?: Clip[]
  /** What is missing in them. */
  note: string | null
}

/** For a JPG. More would only make the file larger. */
export const QUALITY = 90

/** All of what is seen, without cutting anything. */
export const all = (looks: Seen['looks']): Seen => ({ looks, area: null, longest: null })

const wanted = (added: string, format: Format, looks: Seen['looks']): Wanted => ({
  name: { added },
  format,
  quality: QUALITY,
  ...all(looks)
})

export const isPicture = (file: Row) => file.viewer === 'picture'
export const isDocument = (file: Row) => file.viewer === 'pdf'
/** Video and sound. */
export const isPlayed = (file: Row) => file.viewer === 'player'

/** The picture on screen. `changed` is there if the user has changed which layers are seen. */
export function quickView(
  file: Row,
  changed: { rows: readonly LayerRow[]; looks: readonly Look[] } | null
): Quick {
  if (changed) {
    const { rows, looks } = changed
    const { seen } = count(rows, looks)
    const view = wanted(plural(seen, 'layer'), 'png', numbers(looks))
    return { text: 'Save this view as PNG', pictures: seen ? [view] : [], note: note(rows, looks) }
  }
  const format = /\.png$/i.test(file.name) ? 'jpg' : 'png'
  const moves = /\.gif$/i.test(file.name)
  return {
    text: `Save ${moves ? 'first picture ' : ''}as ${format.toUpperCase()}`,
    pictures: [wanted(moves ? 'first picture' : '', format, null)],
    note: null
  }
}

/** What a page is made of on paper is finer than on screen. This is enough to read small print. */
export const DPI = 200

/** One page of a document, as a picture and as a document of its own. */
export function quickPage(path: string, page: number): Quick[] {
  return (['png', 'pdf'] as const).map((format) => ({
    text: `Save page ${page} as ${format.toUpperCase()}`,
    pictures: [],
    papers: [{ path, name: { added: `page ${page}` }, pages: [page], format, quality: QUALITY, dpi: DPI }],
    note: null
  }))
}

/** The picture of a video at this time. */
export const quickFrame = (time: number): Quick => ({
  text: 'Save this frame as PNG',
  pictures: [{ ...wanted(timeName(time), 'png', null), at: time }],
  note: null
})

/** How large a GIF gets at most, if nothing else is chosen. */
export const GIF = 480

/** All of a sound, in the format that most programs know. */
export function quickSound(name: string): Quick {
  const format: ClipFormat = extension(name) === 'm4a' ? 'mp3' : 'm4a'
  return {
    text: `Save as ${format.toUpperCase()}`,
    pictures: [],
    clips: [{ name: { added: '' }, format, start: null, end: null, longest: GIF }],
    note: null
  }
}

/** Layers by themselves: all in one picture, and each in its own. */
export function quickLayers(rows: readonly LayerRow[], looks: readonly Look[], picks: Picks): Quick[] {
  // The others only change what is below them.
  const own = [...picks].filter((at) => rows[at]!.what !== 'adjustment').sort((a, b) => b - a)
  const alone = (picks: Picks) => only(rows, looks, picks)
  const picture = (name: string, picks: Picks) => wanted(name, 'png', numbers(alone(picks)))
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
