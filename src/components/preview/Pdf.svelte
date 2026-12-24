<!-- PDF and Illustrator files. Only the pages in view and right next to them are drawn and take up memory. -->
<script lang="ts">
  import type { PDFDocumentLoadingTask, PDFDocumentProxy, PDFPageProxy, RenderTask } from 'pdfjs-dist'
  import { untrack } from 'svelte'
  import { type FileInfo } from '../../lib/api'
  import { plural } from '../../lib/format'
  import { pdfReader, problemOf } from '../../lib/pdf'
  import { exporting } from '../../lib/exporting.svelte'
  import { app } from '../../lib/app.svelte'
  import Icon from '../Icon.svelte'

  const { file, onproblem }: { file: FileInfo; onproblem: (path: string, text: string) => void } = $props()

  let pdf = $state.raw<PDFDocumentProxy | null>(null)
  let shape = $state({ width: 1, height: 1.4142 })
  let width = $state(0)
  let view = $state<HTMLElement>()

  /** While something is exported, one chooses pages here. */
  const picking = $derived(exporting.open)
  const chosen = $derived(new Set(exporting.pages))
  /** Where a Shift+click starts. */
  let from = 1

  function pick(page: number, all: boolean) {
    const pages = new Set(chosen)
    if (all) {
      for (let at = Math.min(from, page); at <= Math.max(from, page); at++) pages.add(at)
    } else if (!pages.delete(page)) pages.add(page)
    from = page
    exporting.pages = pages
  }

  /** How far one has read, as a part of the whole height. */
  let place = 0

  $effect(() => {
    if (!pdf || !view) return
    const now = untrack(() => app.page?.now ?? 1)
    if (picking) view.querySelector(`[data-page="${now}"]`)?.scrollIntoView({ block: 'nearest' })
    else view.scrollTop = place * view.scrollHeight
  })

  /**
   * Notes which page is in view. It is the one that crosses a line, which moves from the upper to the lower edge on the
   * way through the document. So the first and the last page get their turn as well, however small they are.
   */
  function note() {
    if (picking || !view || !app.page) return
    const { scrollTop, scrollHeight, clientHeight } = view
    place = scrollTop / scrollHeight
    const line = (scrollHeight * scrollTop) / Math.max(scrollHeight - clientHeight, 1)
    const top = (at: number) => (view!.children[at] as HTMLElement).offsetTop
    let [first, last] = [0, app.page.count - 1]
    while (first < last) {
      const middle = Math.ceil((first + last) / 2)
      if (top(middle) - top(0) <= line) first = middle
      else last = middle - 1
    }
    if (app.page.now !== first + 1) app.page = { ...app.page, now: first + 1 }
  }

  $effect(() => {
    let task: PDFDocumentLoadingTask | undefined
    let closed = false
    const open = async () => {
      const read = await pdfReader()
      if (closed) return
      task = read(file.path, file.size ?? 0)
      const loaded = await task.promise
      const page = await loaded.getPage(1)
      shape = page.getViewport({ scale: 1 })
      if (closed) return
      app.page = { path: file.path, count: loaded.numPages, now: 1 }
      pdf = loaded
    }
    open().catch((e) => closed || onproblem(file.path, problemOf(file.path, e)))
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
        { root: view, rootMargin: '600px' }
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

<div class={['pdf', { picking }]} bind:clientWidth={width} bind:this={view} onscroll={note}>
  {#if pdf && width}
    <!-- In the other size, the pages are drawn again. -->
    {#key picking}
      {#each { length: pdf.numPages }, i}
        {const page = i + 1}
        {#if picking}
          <div
            class="page"
            role="checkbox"
            aria-label="Page {page}"
            aria-checked={chosen.has(page)}
            tabindex="0"
            data-page={page}
            onclick={(e) => pick(page, e.shiftKey)}
            onkeydown={(e) => {
              if (e.key !== ' ') return
              e.preventDefault()
              pick(page, e.shiftKey)
            }}
          >
            <canvas style:aspect-ratio="{shape.width} / {shape.height}" {@attach draw(page)}></canvas>
            {#if chosen.has(page)}<span class="chosen"><Icon name="check" size={13} weight={3} /></span>{/if}
            {page}
          </div>
        {:else}
          <canvas
            aria-label="Page {page}"
            data-page={page}
            style:aspect-ratio="{shape.width} / {shape.height}"
            {@attach draw(page)}
          ></canvas>
        {/if}
      {/each}
    {/key}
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
    border-radius: var(--round);
  }
  .picking {
    grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
    /* The rings around the pages need some room. */
    padding: 4px;
  }
  canvas {
    width: min(100%, 900px);
    border-radius: 3px;
    background: #fff;
  }
  .page {
    position: relative;
    display: grid;
    justify-items: center;
    align-content: end;
    gap: 5px;
    width: 100%;
    color: var(--mute);
    font-size: 12px;
    cursor: pointer;
  }
  .page canvas {
    outline: 2px solid transparent;
    outline-offset: 2px;
  }
  .page:hover canvas {
    outline-color: var(--line);
  }
  .page[aria-checked='true'] {
    color: var(--text);
  }
  .page[aria-checked='true'] canvas {
    outline-color: var(--blue);
  }
  .chosen {
    position: absolute;
    top: 6px;
    right: 6px;
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: var(--blue);
    color: var(--blue-text);
  }
  p {
    grid-column: 1 / -1;
    padding: 6px;
  }
</style>
