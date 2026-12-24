/** What can be saved of a file with one click, and what that is called. */

import type { ClipFormat, Format, LayerRow, Row, Seen, Wanted } from './api'
import { extension, plural } from './format'
import { count, note, numbers, only, type Look, type Picks, type View } from './layers'
import { timeName } from './time'

export interface Quick {
  text: string
  /** None if there is nothing to see. */
  files: Wanted[]
  /** What is missing in them. */
  note: string | null
}

/** For a JPG. More would only make the file larger. */
export const QUALITY = 90

/** All of what is seen, without cutting anything. */
export const all = (looks: Seen['looks']): Seen => ({ looks, area: null, longest: null })

const picture = (added: string, format: Format, seen: Seen): Wanted => ({
  name: { added },
  kind: 'picture',
  format,
  quality: QUALITY,
  ...seen
})

export const isPicture = (file: Row) => file.viewer === 'picture'
export const isDocument = (file: Row) => file.viewer === 'pdf'
/** Video and sound. */
export const isPlayed = (file: Row) => file.viewer === 'player'

/** The picture on screen, with the layers that are seen if the user has changed that. */
export function quickView(file: Row, { changed, rows, looks, note }: View): Quick {
  if (changed) {
    const { seen } = count(rows, looks)
    const view = picture(plural(seen, 'layer'), 'png', all(numbers(looks)))
    return { text: 'Save this view as PNG', files: seen ? [view] : [], note }
  }
  const format = extension(file.name) === 'png' ? 'jpg' : 'png'
  const moves = file.nature === 'animation'
  return {
    text: `Save ${moves ? 'first picture ' : ''}as ${format.toUpperCase()}`,
    files: [picture(moves ? 'first picture' : '', format, all(null))],
    note
  }
}

/** What a page is made of on paper is finer than on screen. This is enough to read small print. */
export const DPI = 200

/** The page of a document as it is seen. */
export const seenPage = (number: number, dpi = DPI): Seen => ({ ...all(null), page: { number, dpi } })

/** One page of a document, as a picture and as a document of its own. */
export function quickPage(page: number): Quick[] {
  const added = `page ${page}`
  return [
    { text: `Save ${added} as PNG`, files: [picture(added, 'png', seenPage(page))], note: null },
    { text: `Save ${added} as PDF`, files: [{ name: { added }, kind: 'pages', pages: [page] }], note: null }
  ]
}

/** The picture of a video at this time. */
export const seenFrame = (at: number): Seen => ({ ...all(null), at })

export const quickFrame = (time: number): Quick => ({
  text: 'Save this frame as PNG',
  files: [picture(timeName(time), 'png', seenFrame(time))],
  note: null
})

/** How large a GIF gets at most, if nothing else is chosen. */
export const GIF = 480

/** All of a sound, in the format that most programs know. */
export function quickSound(name: string): Quick {
  const format: ClipFormat = extension(name) === 'm4a' ? 'mp3' : 'm4a'
  return {
    text: `Save as ${format.toUpperCase()}`,
    files: [{ name: { added: '' }, kind: 'clip', format, start: null, end: null, longest: GIF }],
    note: null
  }
}

/** Layers by themselves: all in one picture, and each in its own. */
export function quickLayers(rows: readonly LayerRow[], looks: readonly Look[], picks: Picks): Quick[] {
  // The others only change what is below them.
  const own = [...picks].filter((at) => rows[at]!.what !== 'adjustment').sort((a, b) => b - a)
  const alone = (picks: Picks) => only(rows, looks, picks)
  const drawn = (name: string, picks: Picks) => picture(name, 'png', all(numbers(alone(picks))))
  const missing = note(rows, alone(new Set(own)))
  if (picks.size === 1) {
    const { name } = rows[[...picks][0]!]!
    const files = own.map((at) => drawn(name || 'layer', new Set([at])))
    return [{ text: `Save “${name}” as PNG`, files, note: missing }]
  }
  const together = plural(own.length, 'layer')
  return [
    {
      text: `Save ${together} in one PNG`,
      files: own.length ? [drawn(together, new Set(own))] : [],
      note: missing
    },
    {
      text: `Save as ${plural(own.length, 'separate PNG')}`,
      files: own.map((at) => drawn(rows[at]!.name || 'layer', new Set([at]))),
      note: missing
    }
  ]
}
