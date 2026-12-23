/** The reader for PDF files. It is loaded on first use, because most folders have none, and then kept. */

import type { PDFDocumentLoadingTask } from 'pdfjs-dist'
import { url } from './api'

const load = async () => {
  const [lib, script] = await Promise.all([
    import('pdfjs-dist'),
    import('pdfjs-dist/build/pdf.worker.min.mjs?url')
  ])
  lib.GlobalWorkerOptions.workerSrc = script.default

  /** Reads only the parts of the file that are needed, so its size does not matter. */
  class Parts extends lib.PDFDataRangeTransport {
    task?: PDFDocumentLoadingTask
    #address: string

    constructor(path: string, size: number) {
      super(size, null)
      this.#address = url(path, 'file')
    }

    override requestDataRange(from: number, to: number) {
      // A failure ends the document, which says so where it is shown.
      this.#read(from, to).catch(() => this.task?.destroy())
    }

    async #read(from: number, to: number) {
      const bytes = new Uint8Array(to - from)
      for (let at = from; at < to;) {
        // The app sends a few megabytes at most, whatever is asked for.
        const answer = await fetch(this.#address, { headers: { Range: `bytes=${at}-${to - 1}` } })
        const part = new Uint8Array(await answer.arrayBuffer())
        if (answer.status !== 206 || !part.length) throw new Error('The file cannot be read.')
        bytes.set(part, at - from)
        at += part.length
      }
      this.onDataRange(from, bytes)
    }
  }

  // Every document gets a worker of its own, which ends with it. Otherwise the next one would have to wait.
  return (path: string, size: number) => {
    const range = new Parts(path, size)
    range.task = lib.getDocument({
      range,
      rangeChunkSize: 1 << 20,
      disableAutoFetch: true,
      disableStream: true
    })
    return range.task
  }
}

let loading: ReturnType<typeof load> | undefined

export const pdfReader = () => (loading ??= load())
