/** What the Export panel offers, and what the new files are called. */

import type { Format, Place } from './api'
import { extension, folderName } from './format'
import type { Paper } from './pdf'

export type Shape = 'whole' | 'free' | '1:1' | '16:9' | '4:5'

export const SHAPES: [Shape, string][] = [
  ['whole', 'Whole picture'],
  ['free', 'Any shape'],
  ['1:1', 'Square'],
  ['16:9', '16:9'],
  ['4:5', '4:5']
]

export const FORMATS: [Format, string][] = [
  ['png', 'PNG'],
  ['jpg', 'JPG'],
  ['webp', 'WebP']
]

export const PAPERS: [Paper['format'], string][] = [
  ['pdf', 'PDF'],
  ['png', 'PNG'],
  ['jpg', 'JPG']
]

/** How many pixels an inch of a page gets. */
export const DETAILS: [number, string][] = [
  [100, 'Small'],
  [200, 'Normal'],
  [300, 'Large']
]

/** How many pixels the longer side of many pictures gets at most. */
export const LIMITS: [number | null, string][] = [
  [null, 'As they are'],
  [3840, 'At most 3840 pixels'],
  [1920, 'At most 1920 pixels'],
  [1080, 'At most 1080 pixels']
]

/** Width by height, or nothing if any shape will do. */
export function ratio(shape: Shape): number | null {
  const [width, height] = shape.split(':').map(Number)
  return width && height ? width / height : null
}

const photo = /^(jpe?g|jfif|hei[cf]|avif|jp2|j2k|dng|n[er][fw]|cr[23]|arw|sr2|pef|rw2|orf|raf|srw)$/

/** Photos are far smaller as JPG. Others can have sharp edges, or areas that are transparent. */
export const usualFormat = (name: string): Format => (photo.test(extension(name)) ? 'jpg' : 'png')

/** Sizes to choose from. Drawings stay sharp when they get larger. */
export const shares = (name: string): [number, string][] =>
  extension(name) === 'svg'
    ? [1, 2, 4, 8, 16].map((by) => [by, by === 1 ? 'As it is' : `${by} times`])
    : [
        [1, 'Full'],
        [1 / 2, 'Half'],
        [1 / 4, 'Quarter']
      ]

/** The longer side when a picture gets this share of its size, or nothing if it stays as it is. */
export const longest = (width: number, height: number, share: number) =>
  share === 1 ? null : Math.max(1, Math.round(Math.max(width, height) * share))

/** The size a picture gets with this longer side. The app calculates it in the same way. */
export function sized(width: number, height: number, longest: number | null): [number, number] {
  const scale = longest === null ? 1 : longest / Math.max(width, height)
  return [width, height].map((side) => Math.max(1, Math.round(side * scale))) as [number, number]
}

/** `summer.psd` -> `summer - 6 layers`. Beside the original, a file needs a name of its own for its tags. */
export function newName(original: string, added: string, place: Place): string {
  const end = extension(original)
  const stem = end ? original.slice(0, -end.length - 1) : original
  const more = added || (place === 'beside' ? 'copy' : '')
  return more ? `${stem} - ${more}` : stem
}

export function hint(name: string, format: Format): string {
  const kind = extension(name)
  if (kind === 'gif') return 'Only the first picture, without movement.'
  if (format === 'webp') return 'Smaller than PNG, and nothing is lost.'
  if (format === 'jpg' && !photo.test(kind)) return 'Empty areas turn white in a JPG.'
  return ''
}

export const placeName = (place: Place) =>
  place === 'beside' ? 'Next to the original' : place === 'exports' ? 'Exports' : folderName(place.at)
