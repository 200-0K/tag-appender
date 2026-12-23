<!-- PDF and Illustrator files. Only the pages in view and right next to them are drawn and take up memory. -->
<script lang="ts">
  import type { PDFDocumentLoadingTask, PDFDocumentProxy, PDFPageProxy, RenderTask } from 'pdfjs-dist'
  import { url, type FileInfo } from '../../lib/api'
  import { plural } from '../../lib/format'
  import { pdfReader } from '../../lib/pdf'

  const { file, onproblem }: { file: FileInfo; onproblem: (path: string, text: string) => void } = $props()

  let pdf = $state.raw<PDFDocumentProxy | null>(null)
  let shape = $state({ width: 1, height: 1.4142 })
  let width = $state(0)

  $effect(() => {
    let task: PDFDocumentLoadingTask | undefined
    let closed = false
    const open = async () => {
      const read = await pdfReader()
      if (closed) return
      task = read(url(file.path, 'file'))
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
      let page: PDFPageProxy | undefined
      let drawing: RenderTask | undefined
      let near = false
      function clear() {
        drawing?.cancel()
        page?.cleanup()
        page = undefined
        canvas.width = canvas.height = 0
      }
      async function show() {
        const found = await pdf!.getPage(number)
        // It may have left the view meanwhile, or even come back.
        if (!near || page) return
        page = found
        const scale = (canvas.clientWidth * devicePixelRatio) / page.getViewport({ scale: 1 }).width
        const viewport = page.getViewport({ scale })
        canvas.width = viewport.width
        canvas.height = viewport.height
        canvas.style.aspectRatio = `${viewport.width} / ${viewport.height}`
        drawing = page.render({ canvas, viewport })
        await drawing.promise
      }
      const seen = new IntersectionObserver(
        (changes) => {
          const before = near
          near = changes.at(-1)!.isIntersecting
          if (before && !near) clear()
          // Fails when the page leaves the view before it is finished.
          if (!before && near) show().catch(() => {})
        },
        { root: canvas.parentElement, rootMargin: '600px' }
      )
      seen.observe(canvas)
      return () => {
        seen.disconnect()
        near = false
        clear()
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
