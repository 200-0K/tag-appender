/** The reader for PDF files. It is loaded on first use, because most folders have none, and then kept. */

import type { PDFDocumentLoadingTask, PDFDocumentProxy, PDFPageProxy } from 'pdfjs-dist'
import type { Pixels } from './api'
import { scaleOf } from './pages'
import { lengthOf, pieces } from './pieces'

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

/** Why a document cannot be shown. */
export function problemOf(path: string, error: unknown): string {
  if (/\.ai$/i.test(path)) return 'This Illustrator file was saved without a preview.'
  const locked = error instanceof Error && error.name === 'PasswordException'
  return locked ? 'This PDF needs a password.' : 'This PDF cannot be shown.'
}

/** One new file, made from pages of a document. */
export interface Paper {
  /** The document. */
  path: string
  name: { added: string } | { whole: string }
  /** More than one only for a PDF. */
  pages: readonly number[]
  format: 'pdf' | 'png' | 'jpg'
  /** For a JPG, up to 100. */
  quality: number
  /** For pictures: how many pixels an inch gets. */
  dpi: number
}

/** Lets the window answer in between. It also goes on while the window is minimized. */
const channel = new MessageChannel()
const waiting: (() => void)[] = []
channel.port1.onmessage = () => waiting.shift()?.()
const later = (go: () => void) => {
  waiting.push(go)
  channel.port2.postMessage(null)
}

/** Layers can be seen on paper only, or on screen only. Here, a page always looks as on screen. */
async function layersOnScreen(pdf: PDFDocumentProxy) {
  const [screen, paper] = await Promise.all([
    pdf.getOptionalContentConfig({ intent: 'display' }),
    pdf.getOptionalContentConfig({ intent: 'print' })
  ])
  for (const [id, layer] of screen) paper.setVisibility(id, layer.visible, false)
  return paper
}

/** Notes and highlights can be for paper only, or for the screen only, like layers. */
async function notesOnScreen(pdf: PDFDocumentProxy, page: PDFPageProxy) {
  const HIDDEN = 2
  const [all, screen] = await Promise.all([
    page.getAnnotations({ intent: 'any' }),
    page.getAnnotations({ intent: 'display' })
  ])
  const seen = new Set(screen.filter((note) => !(note.annotationFlags & HIDDEN)).map((note) => note.id))
  for (const { id } of all) pdf.annotationStorage.setValue(id, { noPrint: !seen.has(id) })
}

/** Makes new files from documents, one after the other. */
export class Printer {
  /** Stays open, because the next page is usually from the same document. */
  #open: { path: string; task: PDFDocumentLoadingTask } | null = null
  #last: Promise<unknown> = Promise.resolve()

  #queue<T>(task: () => Promise<T>): Promise<T> {
    const result = this.#last.then(task)
    this.#last = result.catch(() => {})
    return result
  }

  async #document(path: string): Promise<PDFDocumentProxy> {
    if (this.#open?.path !== path) {
      this.close()
      const [read, length] = await Promise.all([pdfReader(), lengthOf(path)])
      this.#open = { path, task: read(path, length) }
    }
    try {
      return await this.#open!.task.promise
    } catch (e) {
      throw new Error(problemOf(path, e), { cause: e })
    }
  }

  close = () => {
    void this.#open?.task.destroy()
    this.#open = null
  }

  count = (path: string) => this.#queue(async () => (await this.#document(path)).numPages)

  make = ({ path, pages, format, dpi }: Paper): Promise<Uint8Array | Pixels> => {
    if (format !== 'pdf') return this.draw(path, pages[0]!, dpi)
    return this.#queue(async () => {
      const pdf = await this.#document(path)
      return pdf.extractPages([{ document: null, includePages: pages.map((page) => page - 1) }])
    })
  }

  /** Every pixel of a page. */
  draw = (path: string, number: number, dpi: number) =>
    this.#queue(async (): Promise<Pixels> => {
      const canvas = await this.#draw(path, number, dpi)
      const { width, height } = canvas
      const { data } = canvas.getContext('2d')!.getImageData(0, 0, width, height)
      canvas.width = canvas.height = 0
      return { width, pixels: new Uint8Array(data.buffer) }
    })

  async #draw(path: string, number: number, dpi: number): Promise<HTMLCanvasElement> {
    const pdf = await this.#document(path)
    const page = await pdf.getPage(number)
    const { width, height } = page.getViewport({ scale: 1 })
    const viewport = page.getViewport({ scale: scaleOf(width, height, dpi) })
    const canvas = document.createElement('canvas')
    canvas.width = Math.round(viewport.width)
    canvas.height = Math.round(viewport.height)
    const [{ AnnotationMode }] = await Promise.all([import('pdfjs-dist'), notesOnScreen(pdf, page)])
    // Drawn as for the screen, it would stop while the window is minimized.
    const drawing = page.render({
      canvas,
      viewport,
      intent: 'print',
      annotationMode: AnnotationMode.ENABLE_STORAGE,
      optionalContentConfigPromise: layersOnScreen(pdf)
    })
    drawing.onContinue = later
    await drawing.promise
    page.cleanup()
    return canvas
  }
}
