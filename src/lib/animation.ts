import type { Row } from './api'
import { pieces } from './pieces'

const wait = (ms: number) => new Promise((done) => setTimeout(done, ms))

/** What browsers do with animations that ask for no time between pictures. */
const pause = (microseconds: number | null) =>
  microseconds && microseconds > 10_000 ? microseconds / 1000 : 100

/** The web view of Linux cannot do this yet. */
export const canPlay = async (type: string) =>
  'ImageDecoder' in window && (await ImageDecoder.isTypeSupported(type))

/** Plays an animation while the rest of it is still being read, so its size does not matter. */
export async function play(file: Row, length: number, type: string) {
  const parts = pieces(file.path, 0, length)
  const data = new ReadableStream<Uint8Array>({
    async pull(stream) {
      const { value, done } = await parts.next()
      if (done) stream.close()
      else stream.enqueue(new Uint8Array(value))
    },
    cancel: () => void parts.return()
  })
  const decoder = new ImageDecoder({ data, type })
  const decode = (at: number) => decoder.decode({ frameIndex: at }).then(({ image }) => image)
  let stopped = false
  const stop = () => {
    stopped = true
    decoder.close()
  }

  const element = document.createElement('canvas')
  const context = element.getContext('2d')!
  /** Tells when the next picture is due. */
  function draw(image: VideoFrame) {
    const next = performance.now() + pause(image.duration)
    context.clearRect(0, 0, element.width, element.height)
    context.drawImage(image, 0, 0)
    image.close()
    return next
  }

  async function run(next: number) {
    const { selectedTrack } = decoder.tracks
    let rounds = selectedTrack?.repetitionCount ?? 0
    for (let at = 1; !stopped; at++) {
      // The number of pictures is only known at the end of the file.
      const image = await decode(at).catch(() => null)
      if (stopped) return image?.close()
      if (!image) {
        if (at <= 1 || rounds-- <= 0) return
        at = -1
        continue
      }
      await wait(next - performance.now())
      // It rests while something else is on screen.
      while (!element.isConnected && !stopped) await wait(100)
      next = draw(image)
    }
  }

  try {
    const first = await decode(0)
    element.width = first.displayWidth
    element.height = first.displayHeight
    void run(draw(first))
  } catch (e) {
    stop()
    throw e
  }
  return { element, stop }
}
