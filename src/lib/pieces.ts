import { url } from './api'

/** Reads a part of a file a few megabytes at a time, so that its size does not matter. */
export async function* pieces(path: string, from: number, to: number) {
  for (let at = from; at < to;) {
    // The app decides how much it sends at once.
    const answer = await fetch(url(path, 'file'), { headers: { Range: `bytes=${at}-${to - 1}` } })
    const piece = await answer.arrayBuffer()
    if (answer.status !== 206 || !piece.byteLength) throw new Error('The file cannot be read.')
    yield piece
    at += piece.byteLength
  }
}
