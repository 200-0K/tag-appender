/** Gets pictures from the app and loads those around the current file early, so that they show at once. */

import { canPlay, play } from './animation'
import { url, type Row, type Size } from './api'
import { pdfReader } from './pdf'
import { pieces } from './pieces'

/** A picture that can be put on screen right away. */
export interface Picture {
  element: HTMLImageElement | HTMLCanvasElement
  /** The size of the full picture. The element may hold a smaller version of it. */
  width: number
  height: number
  /** Ends an animation. */
  stop?: () => void
}

const loaded = new Map<string, Promise<Picture | null>>()
/** Pictures that are no longer needed, but may still be on screen until the next one is ready. */
const old = new Set<Picture>()

const screenSize = () =>
  [screen.width, screen.height].map((side) => Math.round(side * devicePixelRatio)).join(',')

function describe(element: HTMLCanvasElement, file: Row) {
  element.role = 'img'
  element.ariaLabel = file.name
}

/** Gives nothing if there is no such picture or it is no longer needed. */
async function load(file: Row, address: string, needed = () => true): Promise<Picture | null> {
  const answer = await fetch(address)
  if (answer.status === 204 || answer.status === 410) return null
  if (!answer.ok) throw new Error(await answer.text())
  const numbers = (name: string) => answer.headers.get(name)?.split(',').map(Number)
  const size = numbers('X-Size')
  if (size) {
    const pixels = new ImageData(new Uint8ClampedArray(await answer.arrayBuffer()), size[0]!, size[1]!)
    const element = document.createElement('canvas')
    element.width = pixels.width
    element.height = pixels.height
    // Its pixels stay in the main memory, where they are anyway. The web view of Linux would forget to paint those that
    // it keeps elsewhere as soon as the picture was off the screen once.
    element.getContext('2d', { willReadFrequently: true })!.putImageData(pixels, 0, 0)
    describe(element, file)
    const [width, height] = numbers('X-Whole')!
    return { element, width: width!, height: height! }
  }
  const type = answer.headers.get('Content-Type') ?? ''
  const [length] = numbers('X-Moving') ?? []
  if (length !== undefined && (await canPlay(type))) {
    const { element, stop } = await play(file, length, type)
    describe(element, file)
    return { element, stop, width: element.width, height: element.height }
  }
  // In one answer, a large animation would hold up everything else.
  const data: Blob[] = []
  if (length === undefined) data.push(await answer.blob())
  else {
    for await (const piece of pieces(file.path, 0, length)) {
      if (!needed()) return null
      data.push(new Blob([piece]))
    }
  }
  const element = new Image()
  element.alt = file.name
  element.draggable = false
  element.src = URL.createObjectURL(new Blob(data, { type }))
  await element.decode()
  return { element, width: element.naturalWidth, height: element.naturalHeight }
}

/** The picture in the size of the screen, or the full one if it is not much larger. */
export function picture(file: Row): Promise<Picture | null> {
  const size = screenSize()
  const key = `${size}/${file.path}`
  const known = loaded.get(key)
  if (known) return known
  const needed = () => loaded.get(key) === loading
  const loading: Promise<Picture | null> = load(file, `${url(file.path, 'view')}?screen=${size}`, needed)
  loaded.set(key, loading)
  const failed = () => needed() && loaded.delete(key)
  loading.then((found) => found ?? failed(), failed)
  return loading
}

/** Something to look at while the picture of a large file is being made, if there is anything. */
export const quickPicture = (file: Row) =>
  load(file, `${url(file.path, 'quick')}?screen=${screenSize()}`).catch(() => null)

/** Every pixel of a part. `looks` are for the layers, if they were changed. */
export const part = (
  file: Row,
  area: [x: number, y: number, width: number, height: number],
  looks: readonly number[]
) => load(file, `${url(file.path, 'part')}?area=${[...area, ...looks]}`)

let drawing: Promise<unknown> = Promise.resolve()
let latest = 0

/**
 * The picture drawn from its layers. There is a number from 0, for hidden, to 255 for each layer. One is drawn at a
 * time, and those that were overtaken meanwhile give nothing.
 */
export async function drawn(file: Row, screen: Size, looks: readonly number[]): Promise<Picture | null> {
  const turn = ++latest
  await drawing
  if (turn !== latest) return null
  const loading = load(file, `${url(file.path, 'layers')}?looks=${[...screen, ...looks]}`)
  drawing = loading.catch(() => {})
  return loading
}

/** A little picture of one layer, if it has one. */
export const layerPicture = (file: Row, screen: Size, layer: number, side: number) =>
  load(file, `${url(file.path, 'layer')}?at=${[...screen, layer, side]}`).catch(() => null)

/** Prepares the files around the current one and lets go of all others. */
export function prepare(current: Row | null, near: readonly Row[]) {
  const wanted = near.filter((f) => f.viewer === 'picture' && f.nature !== 'animation')
  forget([current, ...wanted])
  for (const file of wanted) picture(file).catch(() => {})
  if (near.some((f) => f.viewer === 'pdf')) pdfReader()
}

/** Lets go of all pictures except those of these files. */
export function forget(except: readonly (Row | null)[] = []) {
  const keep = new Set(except.map((f) => f && `${screenSize()}/${f.path}`))
  for (const [key, loading] of loaded) {
    if (keep.has(key)) continue
    loaded.delete(key)
    loading.then(
      (found) => found && drop(found),
      () => {}
    )
  }
  release()
}

/** Lets go of a picture as soon as it is off the screen. */
export function drop(picture: Picture) {
  old.add(picture)
  release()
}

/** Frees the memory of old pictures now. The web view would only do so some time later. */
export function release() {
  for (const picture of old) {
    const { element, stop } = picture
    if (element.isConnected) continue
    old.delete(picture)
    stop?.()
    if (element instanceof HTMLImageElement) {
      URL.revokeObjectURL(element.src)
      element.removeAttribute('src')
    } else element.width = element.height = 0
  }
}
