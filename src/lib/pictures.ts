/** Loads the pictures around the current file early, so that going to the next one shows it at once. */

import { url, type Row } from './api'

const KEPT = 10
const loaded = new Map<string, Promise<HTMLImageElement>>()

export function picture(file: Row): Promise<HTMLImageElement> {
  const known = loaded.get(file.path)
  if (known) {
    // Move it to the end, which is where the most recently used ones are.
    loaded.delete(file.path)
    loaded.set(file.path, known)
    return known
  }
  const image = new Image()
  image.alt = file.name
  image.draggable = false
  image.src = url(file.path, file.viewer === 'native' ? 'file' : 'view')
  const ready = image.decode().then(() => image)
  ready.catch(() => loaded.delete(file.path))
  loaded.set(file.path, ready)
  for (const old of loaded.keys()) {
    if (loaded.size <= KEPT) break
    loaded.delete(old)
  }
  return ready
}

/** Converting takes real work, so only the closest of those files is prepared. */
export function prepare(near: readonly Row[]) {
  const native = near.filter((f) => f.viewer === 'native' && !/\.gif$/i.test(f.name))
  const converted = near.slice(0, 2).filter((f) => f.viewer === 'converted')
  for (const file of [...native, ...converted]) picture(file).catch(() => {})
}

export const forget = () => loaded.clear()
