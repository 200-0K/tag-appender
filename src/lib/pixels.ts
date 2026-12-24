import type { Pixels } from './api'

/** Takes every pixel from a canvas, whose memory is free again after that. */
export function pixelsOf(canvas: HTMLCanvasElement): Pixels {
  const { width, height } = canvas
  try {
    const { data } = canvas.getContext('2d')!.getImageData(0, 0, width, height)
    return { width, pixels: new Uint8Array(data.buffer) }
  } finally {
    canvas.width = canvas.height = 0
  }
}
