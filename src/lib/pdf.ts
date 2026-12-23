/** The reader for PDF files. It is loaded on first use, because most folders have none, and then kept. */

const load = async () => {
  const [lib, script] = await Promise.all([
    import('pdfjs-dist'),
    import('pdfjs-dist/build/pdf.worker.min.mjs?url')
  ])
  lib.GlobalWorkerOptions.workerSrc = script.default
  // Every document gets a worker of its own, which ends with it. Otherwise the next one would have to wait.
  return (url: string) => lib.getDocument({ url, rangeChunkSize: 1 << 20, disableAutoFetch: true })
}

let loading: ReturnType<typeof load> | undefined

export const pdfReader = () => (loading ??= load())
