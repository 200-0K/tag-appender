<!-- PDF and Illustrator files, drawn page by page as they come into view. -->
<script lang="ts">
  import type { PDFDocumentLoadingTask, PDFDocumentProxy } from 'pdfjs-dist'
  import { url, type FileInfo } from '../../lib/api'
  import { plural } from '../../lib/format'

  const { file, onproblem }: { file: FileInfo; onproblem: (path: string, text: string) => void } = $props()

  let pdf = $state.raw<PDFDocumentProxy | null>(null)
  let shape = $state({ width: 1, height: 1.4142 })
  let width = $state(0)

  $effect(() => {
    let task: PDFDocumentLoadingTask | undefined
    let closed = false
    const open = async () => {
      // Loaded on first use, because most folders have no PDF at all.
      const [lib, worker] = await Promise.all([
        import('pdfjs-dist'),
        import('pdfjs-dist/build/pdf.worker.min.mjs?url')
      ])
      if (closed) return
      lib.GlobalWorkerOptions.workerSrc = worker.default
      task = lib.getDocument({ url: url(file.path, 'file'), rangeChunkSize: 1 << 20, disableAutoFetch: true })
      const loaded = await task.promise
      const page = await loaded.getPage(1)
      shape = page.getViewport({ scale: 1 })
      pdf = loaded
    }
    open().catch((e) => {
      if (closed) return
      const ai = /\.ai$/i.test(file.name)
      onproblem(
        file.path,
        ai
          ? 'This Illustrator file was saved without a preview.'
          : e?.name === 'PasswordException'
            ? 'This PDF needs a password.'
            : 'This PDF cannot be shown.'
      )
    })
    return () => {
      closed = true
      task?.destroy()
    }
  })

  function draw(number: number) {
    return (canvas: HTMLCanvasElement) => {
      let drawing: { cancel(): void } | undefined
      const seen = new IntersectionObserver(
        async ([entry]) => {
          if (!entry?.isIntersecting || !pdf) return
          seen.disconnect()
          const page = await pdf.getPage(number)
          const scale = (canvas.clientWidth * devicePixelRatio) / page.getViewport({ scale: 1 }).width
          const viewport = page.getViewport({ scale })
          canvas.width = viewport.width
          canvas.height = viewport.height
          canvas.style.aspectRatio = `${viewport.width} / ${viewport.height}`
          const task = page.render({ canvas, viewport })
          drawing = task
          await task.promise.catch(() => {})
        },
        { rootMargin: '400px' }
      )
      seen.observe(canvas)
      return () => {
        seen.disconnect()
        drawing?.cancel()
      }
    }
  }
</script>

<div class="pdf" bind:clientWidth={width}>
  {#if pdf && width}
    {#each { length: pdf.numPages }, i}
      <canvas
        aria-label="Page {i + 1}"
        style:aspect-ratio="{shape.width} / {shape.height}"
        {@attach draw(i + 1)}
      ></canvas>
    {/each}
    <p class="mute">{plural(pdf.numPages, 'page')}</p>
  {:else}
    <p class="mute">Loading</p>
  {/if}
</div>

<style>
  .pdf {
    display: grid;
    justify-items: center;
    align-content: start;
    gap: 14px;
    overflow: auto;
    border-radius: 8px;
  }
  canvas {
    width: min(100%, 900px);
    border-radius: 3px;
    background: #fff;
  }
  p {
    padding: 6px;
  }
</style>
