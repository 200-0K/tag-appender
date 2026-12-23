/** The reader for PDF files. It is loaded on first use, because most folders have none, and then kept. */

import type { PDFDocumentLoadingTask } from 'pdfjs-dist'
import { pieces } from './pieces'

const load = async () => {
  const [lib, script] = await Promise.all([
    import('pdfjs-dist'),
    import('pdfjs-dist/build/pdf.worker.min.mjs?url')
  ])
  lib.GlobalWorkerOptions.workerSrc = script.default

  /** Reads only the parts of the file that are needed, so its size does not matter. */
  class Parts extends lib.PDFDataRangeTransport {
    task?: PDFDocumentLoadingTask
    #path: string

    constructor(path: string, size: number) {
      super(size, null)
      this.#path = path
    }

    override requestDataRange(from: number, to: number) {
      // A failure ends the document, which says so where it is shown.
      this.#read(from, to).catch(() => this.task?.destroy())
    }

    async #read(from: number, to: number) {
      const bytes = new Uint8Array(to - from)
      let at = 0
      for await (const piece of pieces(this.#path, from, to)) {
        bytes.set(new Uint8Array(piece), at)
        at += piece.byteLength
      }
      this.onDataRange(from, bytes)
    }
  }

  // See vite.config.js.
  const files = new URL(import.meta.env.DEV ? '/node_modules/pdfjs-dist/' : '/pdf/', location.href).href

  // Every document gets a worker of its own, which ends with it. Otherwise the next one would have to wait.
  return (path: string, size: number) => {
    const range = new Parts(path, size)
    range.task = lib.getDocument({
      range,
      rangeChunkSize: 1 << 20,
      disableAutoFetch: true,
      disableStream: true,
      cMapUrl: `${files}cmaps/`,
      standardFontDataUrl: `${files}standard_fonts/`,
      wasmUrl: `${files}wasm/`,
      iccUrl: `${files}iccs/`
    })
    return range.task
  }
}

let loading: ReturnType<typeof load> | undefined

export const pdfReader = () => (loading ??= load())
