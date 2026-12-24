/** Shows every pixel of a large picture. Only the parts in view are loaded, because all of it could take gigabytes. */

import type { Row, Size } from './api'
import { drop, part, type Picture } from './pictures'

const SQUARE: Size = [512, 512]
/** Every row of a layer is read as a whole, so a part that is wider is hardly more work. */
const OF_LAYERS: Size = [2048, 512]
const AT_ONCE = 3

export interface Area {
  x: number
  y: number
  width: number
  height: number
}

/** Where the parts of a picture are that are in view, and those right around it, from the middle outwards. */
export function partsOf(
  view: Area,
  picture: { width: number; height: number },
  [wide, high] = SQUARE
): [x: number, y: number][] {
  const range = (from: number, length: number, all: number, side: number) => {
    const first = Math.max(0, Math.floor(from / side) - 1)
    const last = Math.min(Math.ceil(all / side), Math.ceil((from + length) / side) + 1)
    return Array.from({ length: Math.max(0, last - first) }, (_, i) => (first + i) * side)
  }
  const across = range(view.x, view.width, picture.width, wide)
  const [x, y] = [view.x + view.width / 2, view.y + view.height / 2]
  const distance = ([left, top]: [number, number]) => Math.hypot(left + wide / 2 - x, top + high / 2 - y)
  return range(view.y, view.height, picture.height, high)
    .flatMap((top) => across.map((left): [number, number] => [left, top]))
    .sort((a, b) => distance(a) - distance(b))
}

/** Fills `layer`, which is as large as the picture, with what can be seen of it in `view`. Returns how to end it. */
export function lookClosely(
  file: Row,
  size: { width: number; height: number },
  view: HTMLElement,
  layer: HTMLElement,
  looks: readonly number[] | null
) {
  const side = looks ? OF_LAYERS : SQUARE
  /** Every part that was asked for, and its picture once it is there. */
  const parts = new Map<string, Picture | null>()
  let loading = 0
  let ended = false

  function update() {
    if (ended) return
    const [seen, all] = [view.getBoundingClientRect(), layer.getBoundingClientRect()]
    const area = { x: seen.x - all.x, y: seen.y - all.y, width: seen.width, height: seen.height }
    const wanted = partsOf(area, size, side)
    const near = new Set(wanted.map(String))
    for (const [key, found] of parts) {
      if (!found || near.has(key)) continue
      parts.delete(key)
      remove(found)
    }
    for (const at of wanted) {
      if (loading === AT_ONCE) return
      if (!parts.has(String(at))) void add(at)
    }
  }

  async function add([x, y]: [number, number]) {
    const key = String([x, y])
    parts.set(key, null)
    loading++
    // Without it, the picture below stays as sharp as it is.
    const found = await part(file, [x, y, ...side], looks ?? []).catch(() => null)
    loading--
    if (!found) return
    if (ended) return drop(found)
    parts.set(key, found)
    found.element.style.cssText = `position: absolute; left: ${x}px; top: ${y}px`
    layer.append(found.element)
    update()
  }

  function remove(found: Picture) {
    found.element.remove()
    drop(found)
  }

  const sized = new ResizeObserver(update)
  sized.observe(view)
  view.addEventListener('scroll', update, { passive: true })
  return () => {
    ended = true
    sized.disconnect()
    view.removeEventListener('scroll', update)
    for (const found of parts.values()) if (found) remove(found)
  }
}
