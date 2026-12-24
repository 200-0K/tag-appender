/** Shows every pixel of a large picture. Only the squares in view are loaded, because all of it could take gigabytes. */

import type { Row } from './api'
import { drop, part, type Picture } from './pictures'

const SIDE = 512
const AT_ONCE = 3

export interface Area {
  x: number
  y: number
  width: number
  height: number
}

/** The squares of a picture that are in view and those right around it, from the middle outwards. */
export function squares(view: Area, picture: { width: number; height: number }): [x: number, y: number][] {
  const range = (from: number, length: number, all: number) => {
    const first = Math.max(0, Math.floor(from / SIDE) - 1)
    const last = Math.min(Math.ceil(all / SIDE), Math.ceil((from + length) / SIDE) + 1)
    return Array.from({ length: Math.max(0, last - first) }, (_, i) => (first + i) * SIDE)
  }
  const across = range(view.x, view.width, picture.width)
  const [x, y] = [view.x + view.width / 2, view.y + view.height / 2]
  const distance = ([left, top]: [number, number]) => Math.hypot(left + SIDE / 2 - x, top + SIDE / 2 - y)
  return range(view.y, view.height, picture.height)
    .flatMap((top) => across.map((left): [number, number] => [left, top]))
    .sort((a, b) => distance(a) - distance(b))
}

/** Fills `layer`, which is as large as the picture, with what can be seen of it in `view`. Returns how to end it. */
export function lookClosely(
  file: Row,
  size: { width: number; height: number },
  view: HTMLElement,
  layer: HTMLElement,
  looks?: readonly number[]
) {
  /** Every square that was asked for, and its picture once it is there. */
  const parts = new Map<string, Picture | null>()
  let loading = 0
  let ended = false

  function update() {
    if (ended) return
    const [seen, all] = [view.getBoundingClientRect(), layer.getBoundingClientRect()]
    const area = { x: seen.x - all.x, y: seen.y - all.y, width: seen.width, height: seen.height }
    const wanted = squares(area, size)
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
    const found = await part(file, [x, y, SIDE, SIDE], looks).catch(() => null)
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
