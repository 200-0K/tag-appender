/** The part of a picture that is cut out, in whole pixels of the picture. */

export interface Area {
  x: number
  y: number
  width: number
  height: number
}

type Extent = Pick<Area, 'width' | 'height'>

/** The side or corner that is dragged, by compass, or the whole frame. */
export type Handle = 'n' | 'e' | 's' | 'w' | 'nw' | 'ne' | 'se' | 'sw' | 'move'

/** Smaller ones could not be grabbed any more. */
const SMALLEST = 8

const clamp = (value: number, low: number, high: number) => Math.max(low, Math.min(value, high))

/** The largest area with these proportions, in the middle. Without any, it is the whole picture. */
export function largest(of: Extent, ratio: number | null): Area {
  const width = ratio === null ? of.width : clamp(Math.round(of.height * ratio), 1, of.width)
  const height = ratio === null ? of.height : clamp(Math.round(width / ratio), 1, of.height)
  return { x: Math.floor((of.width - width) / 2), y: Math.floor((of.height - height) / 2), width, height }
}

/** What becomes of an area when a handle is dragged this far from where it was. */
export function drag(
  area: Area,
  handle: Handle,
  dx: number,
  dy: number,
  of: Extent,
  ratio: number | null
): Area {
  const right = area.x + area.width
  const bottom = area.y + area.height
  if (handle === 'move') {
    return {
      ...area,
      x: clamp(Math.round(area.x + dx), 0, of.width - area.width),
      y: clamp(Math.round(area.y + dy), 0, of.height - area.height)
    }
  }
  const [west, north] = [handle.includes('w'), handle.includes('n')]
  // The other side stays, and the picture ends somewhere.
  const room = { width: west ? right : of.width - area.x, height: north ? bottom : of.height - area.y }
  const least = { width: Math.min(SMALLEST, room.width), height: Math.min(SMALLEST, room.height) }
  let width = area.width + (west ? -dx : handle.includes('e') ? dx : 0)
  let height = area.height + (north ? -dy : handle.includes('s') ? dy : 0)
  if (ratio !== null) {
    const smallest = Math.max(least.width, least.height * ratio)
    width = clamp(Math.max(width, height * ratio), smallest, Math.min(room.width, room.height * ratio))
    height = width / ratio
  }
  width = clamp(Math.round(width), least.width, room.width)
  height = clamp(Math.round(height), least.height, room.height)
  return { x: west ? right - width : area.x, y: north ? bottom - height : area.y, width, height }
}

/** How a picture is shown in a place: as large as it fits, but never larger than it is. */
export function fitted(of: Extent, place: Extent, enlarged = false): Area & { scale: number } {
  const scale = Math.min(place.width / of.width, place.height / of.height, enlarged ? Infinity : 1)
  const [width, height] = [of.width * scale, of.height * scale]
  return { x: (place.width - width) / 2, y: (place.height - height) / 2, width, height, scale }
}
