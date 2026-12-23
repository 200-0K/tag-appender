/** Loads the pictures around the current file early, so that going to the next one shows it at once. */

import { url, type Row } from './api'

const loaded = new Map<string, { image: HTMLImageElement; ready: Promise<HTMLImageElement> }>()
/** Pictures that are no longer needed, but may still be on screen until the next one is ready. */
const old = new Set<HTMLImageElement>()

export function picture(file: Row): Promise<HTMLImageElement> {
  const known = loaded.get(file.path)
  if (known) return known.ready
  const image = new Image()
  image.alt = file.name
  image.draggable = false
  image.src = url(file.path, file.viewer === 'native' ? 'file' : 'view')
  const ready = image.decode().then(() => image)
  ready.catch(() => loaded.get(file.path)?.image === image && loaded.delete(file.path))
  loaded.set(file.path, { image, ready })
  return ready
}

/**
 * Prepares the files on either side and lets go of all others. A photo takes around 50 MB once it is decoded,
 * and more than one in each direction was measured to save no time that anyone would notice.
 */
export function prepare(current: Row | null, near: readonly Row[]) {
  const wanted = near.filter(
    (f) => f.viewer === 'converted' || (f.viewer === 'native' && !/\.gif$/i.test(f.name))
  )
  forget(new Set([current, ...wanted].map((f) => f?.path)))
  for (const file of wanted) picture(file).catch(() => {})
}

/** Lets go of all pictures except these. */
export function forget(except: ReadonlySet<string | undefined> = new Set()) {
  for (const [path, { image }] of loaded) {
    if (except.has(path)) continue
    loaded.delete(path)
    old.add(image)
  }
  release()
}

/** Frees the memory of old pictures now. The web view would only do so some time later. */
export function release() {
  for (const image of old) {
    if (image.isConnected) continue
    image.removeAttribute('src')
    old.delete(image)
  }
}
