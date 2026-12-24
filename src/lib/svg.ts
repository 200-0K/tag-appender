/** Draws an SVG that the app cannot draw itself, such as one with CSS or with fonts that only the web view knows. */

import type { Cut, Pixels } from './api'
import { sized } from './exporting'

/** More than this does not fit on a canvas. */
const [LONGEST, MOST] = [32_767, 2 ** 28]

/** What is taken from a drawing that has this size, and the size it gets. The app calculates it in the same way. */
export function placed({ area, longest, limit }: Cut, width: number, height: number) {
  const [x, y] = area ? [width / area.of[0], height / area.of[1]] : [1, 1]
  const from = area
    ? [area.at[0] * x, area.at[1] * y, area.size[0] * x, area.size[1] * y]
    : [0, 0, width, height]
  const size = sized(from[2]!, from[3]!, longest)
  const tooLarge = limit != null && Math.max(...size) > limit
  return { from: from as [number, number, number, number], size: tooLarge ? sized(...size, limit) : size }
}

export async function drawSvg(address: string, cut: Cut): Promise<Pixels> {
  const image = new Image()
  image.src = address
  await image.decode().catch(() => {
    throw new Error('This drawing cannot be shown.')
  })
  const { from, size } = placed(cut, image.naturalWidth, image.naturalHeight)
  const [width, height] = size
  if (Math.max(width, height) > LONGEST || width * height > MOST) {
    throw new Error('This drawing would get too large. Choose a smaller size.')
  }
  const canvas = document.createElement('canvas')
  canvas.width = width
  canvas.height = height
  const context = canvas.getContext('2d')!
  context.drawImage(image, ...from, 0, 0, width, height)
  try {
    const { data } = context.getImageData(0, 0, width, height)
    return { width, pixels: new Uint8Array(data.buffer) }
  } catch {
    // Some web views do not let anyone read a drawing that has a web page in it.
    throw new Error('This drawing can only be shown, but not saved.')
  } finally {
    canvas.width = canvas.height = 0
  }
}
