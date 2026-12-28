<script lang="ts">
  import { getCurrentWindow, type Color } from '@tauri-apps/api/window'
  import Dialogs from './components/Dialogs.svelte'
  import ExportPanel from './components/ExportPanel.svelte'
  import FileMenu from './components/FileMenu.svelte'
  import FileList from './components/FileList.svelte'
  import Grid from './components/Grid.svelte'
  import Header from './components/Header.svelte'
  import TagPanel from './components/TagPanel.svelte'
  import Viewer from './components/Viewer.svelte'
  import WindowButtons from './components/WindowButtons.svelte'
  import { app } from './lib/app.svelte'
  import { exporting } from './lib/exporting.svelte'
  import { keyName } from './lib/keys'

  /** There the system draws its own buttons over the header. */
  const mac = navigator.userAgent.includes('Mac')
  let columns = $state(1)
  let broken = $state('')

  app.start().catch((e) => (broken = String(e)))

  const dark = matchMedia('(prefers-color-scheme: dark)')
  let systemDark = $state(dark.matches)
  dark.onchange = () => (systemDark = dark.matches)

  $effect(() => {
    const theme = app.settings.theme ?? 'dark'
    const page = document.documentElement
    page.dataset.theme = theme === 'system' ? (systemDark ? 'dark' : 'light') : String(theme)
    // It is seen for a moment while the window grows, and around a video that is on its way to its place.
    getCurrentWindow().setBackgroundColor(getComputedStyle(page).getPropertyValue('--bg') as Color)
  })

  const field = (id: string) => document.getElementById(id) as HTMLInputElement | null

  function key(e: KeyboardEvent) {
    const target = e.target as HTMLElement
    if (!app.ready || app.overlays > 0 || target.matches('input:not([type=range]), textarea')) return
    const ctrl = e.ctrlKey || e.metaKey
    const step = (by: number) => app.go({ to: 'step', by })
    const clearHistory = () => e.shiftKey && (app.dialog = { kind: 'history' })
    const plain: Record<string, () => unknown> = {
      ArrowRight: () => step(ctrl ? 5 : 1),
      ArrowLeft: () => step(ctrl ? -5 : -1),
      ArrowDown: () => step(app.grid ? columns : 1),
      ArrowUp: () => step(app.grid ? -columns : -1),
      Home: () => app.go({ to: 'at', position: 0 }),
      End: () => app.go({ to: 'at', position: Math.max(0, app.library.shown - 1) }),
      Enter: () => document.getElementById(exporting.open ? 'export' : 'tag')?.click(),
      Escape: () => (exporting.open ? exporting.toggle() : app.grid && app.go({ to: 'none' })),
      F5: app.refresh,
      b: () => app.focus.file && app.bookmark(app.focus.file),
      f: () => field('filter')?.focus(),
      g: () => app.showGrid(!app.grid),
      l: app.toggleList,
      o: () => app.openFile(),
      t: () => field('tags')?.focus(),
      y: () => !app.grid && app.focus.file?.nature === 'layers' && app.toggleLayers()
    }
    const { target: file } = app
    const seen = file && exporting.seenOf(file)
    const [quick] = file ? app.quick(file) : []
    const withCtrl: Record<string, () => unknown> = {
      a: () => app.grid && app.go({ to: 'all' }),
      c: () => file && seen && app.copy(file, seen),
      Delete: clearHistory,
      // The delete key of a Mac.
      Backspace: clearHistory,
      e: exporting.toggle,
      f: () => field('filter')?.focus(),
      r: app.refresh,
      // What is seen, which in the panel can be a part of the picture.
      s: () => (exporting.open ? exporting.save() : file && quick && app.save(file, quick)),
      z: app.undo
    }
    const name = keyName(e)
    // Holding a key down moves through the files, but never changes one after another.
    if (e.repeat && !name.startsWith('Arrow')) return e.preventDefault()
    // Sliders use the other keys themselves, and a focused button uses Enter.
    if (target.matches('input') && name !== 'Escape' && (!ctrl || name.startsWith('Arrow'))) return
    if (name === 'Enter' && target.matches('button')) return
    const action = ctrl && !name.startsWith('Arrow') ? withCtrl[name] : plain[name]
    // Text that is selected is copied by the web view.
    if (ctrl && name === 'c' && !getSelection()?.isCollapsed) return
    // With Shift, the arrow keys belong to the player.
    if (!action || e.altKey || (e.shiftKey && name.startsWith('Arrow'))) return
    e.preventDefault()
    action()
  }
</script>

<!-- The web view's own menu offers things like "Reload", which make no sense here. -->
<svelte:window
  onpointerdowncapture={app.touch}
  onkeydowncapture={app.touch}
  onclick={(e) => {
    // A button clicked with the mouse does not keep the keyboard, so Enter still means Tag.
    const button = (e.target as HTMLElement).closest('button')
    if (e.detail > 0 && button === document.activeElement) button?.blur()
  }}
  onkeydown={key}
  oncontextmenu={(e) => (e.target as HTMLElement).matches('input, textarea, pre') || e.preventDefault()}
/>

{#if broken}
  <div class="bar" data-tauri-drag-region></div>
  <p class="broken">{broken}</p>
{:else if app.ready}
  <div class={['app', { mac }]}>
    <Header />
    <main class={{ wide: app.grid || !app.showList }} inert={app.dialog !== null}>
      {#if app.grid}
        <Grid bind:columns />
      {:else}
        {#if app.showList}<FileList />{/if}
        <Viewer />
      {/if}
      {#if exporting.open}<ExportPanel />{:else}<TagPanel />{/if}
    </main>
  </div>
  <Dialogs />
  {#if app.menu}<FileMenu menu={app.menu} close={() => (app.menu = null)} />{/if}
{/if}
<!-- After the header. Where both are, the last one decides whether Windows sees a button or a title bar to drag. -->
{#if !mac}<WindowButtons />{/if}

<style>
  .app {
    display: grid;
    grid-template-rows: var(--bar) minmax(0, 1fr);
    height: 100vh;
    /* Room for the buttons of the window. */
    --left: 6px;
    --right: 148px;
  }
  .mac {
    --left: 80px;
    --right: 12px;
  }
  .bar {
    height: var(--bar);
  }
  main {
    display: grid;
    grid-template: minmax(0, 1fr) / 264px minmax(0, 1fr) 288px;
    min-height: 0;
  }
  main.wide {
    grid-template-columns: minmax(0, 1fr) 288px;
  }
  .broken {
    padding: 40px;
    white-space: pre-wrap;
  }
</style>
