/** How loud files are over time. What was heard once is kept, because it takes a moment. */

import { api, type FileInfo } from './api'

/** How many parts of a file are told apart. */
export const PARTS = 256
const KEPT = 500
/** Whoever only passes by does not need them. */
const PATIENCE = 200

const heard = new Map<string, readonly number[]>()

/** Tells how loud each part is, and tells it again when more is known. Returns how to stop that. */
export function listen(file: FileInfo, duration: number, tell: (levels: readonly number[]) => void) {
  const key = `${file.path}|${file.size}|${file.modified}`
  const known = heard.get(key)
  if (known) {
    tell(known)
    return () => {}
  }
  let current = true
  const timer = setTimeout(async () => {
    let levels: readonly number[] = []
    // Without them, there is still a timeline.
    const all = await api
      .waves(file, duration, (more) => {
        levels = more
        if (current) tell(more)
      })
      .then(() => true)
      .catch(() => false)
    if (!all || !current) return
    heard.set(key, levels)
    if (heard.size > KEPT) heard.delete(heard.keys().next().value!)
  }, PATIENCE)
  return () => {
    current = false
    clearTimeout(timer)
  }
}
