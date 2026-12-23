// Compares ways of giving a big GIF to the web view: node compare/gifs.mjs <folder>
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { openApp } from '../e2e/app.js'
const from = process.argv[2]
const names = fs.readdirSync(from).filter((n) => n.endsWith('.gif')).sort()
for (const name of names) for (const way of ['blob', 'direct', 'stream', 'parts', 'decoder']) {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'g-'))
  fs.linkSync(path.join(from, name), path.join(folder, 'b.gif'))
  fs.writeFileSync(path.join(folder, 'a.md'), 'x')
  const app = await openApp({ folder })
  try {
    await app.driver.manage().setTimeouts({ script: 45000 })
    await app.waitForFile('a.md')
    const file = await app.run(() => document.querySelector('header').innerText.includes(':') )
    const r = await app.run(async (way, file, size) => {
      const { stream } = await window.__TAURI_INTERNALS__.invoke('boot')
      const media = window.__TAURI_INTERNALS__.convertFileSrc('file/', 'media').replace(/%2F$/, '/') + encodeURIComponent(file)
      let last = performance.now(), longest = 0, on = true
      const tick = () => { const n = performance.now(); longest = Math.max(longest, n - last); last = n; on && setTimeout(tick, 0) }
      tick()
      const t = performance.now(), since = () => Math.round(performance.now() - t)
      const out = { way }
      const parts = async function* () { for (let at = 0; at < size; at += 4 << 20) { const a = await fetch(media, { headers: { Range: `bytes=${at}-${Math.min(size, at + (4 << 20)) - 1}` } }); out.first_part ??= since(); yield await a.arrayBuffer() } }
      const playing = async () => { out.still_until_loaded = Math.round(longest); longest = 0; await new Promise((d) => setTimeout(d, 2500)); out.still_while_playing = Math.round(longest); on = false }
      if (way === 'decoder') {
        const all = parts()
        const data = new ReadableStream({ async pull(c) { const { value, done } = await all.next(); done ? c.close() : c.enqueue(new Uint8Array(value)) } })
        const decoder = new ImageDecoder({ data, type: 'image/gif' })
        const canvas = document.createElement('canvas'); canvas.style.cssText = 'position:fixed;inset:0;width:960px;z-index:9'; document.body.append(canvas)
        const show = async (i) => { const { image } = await decoder.decode({ frameIndex: i }); if (!i) { canvas.width = image.displayWidth; canvas.height = image.displayHeight } canvas.getContext('2d').drawImage(image, 0, 0); image.close() }
        await show(0); out.known = since()
        const s = performance.now(); let n = 1; while (performance.now() - s < 2000) await show(n++); out.frames_per_second = Math.round(n / 2)
        await decoder.completed; out.loaded = since(); await playing(); return out
      }
      const img = new Image(); img.style.cssText = 'position:fixed;inset:0;width:960px;z-index:9'
      if (way === 'blob') img.src = URL.createObjectURL(await (await fetch(media)).blob())
      else if (way === 'parts') { const all = []; for await (const p of parts()) all.push(new Blob([p])); img.src = URL.createObjectURL(new Blob(all, { type: 'image/gif' })) }
      else img.src = way === 'direct' ? media : stream + encodeURIComponent(file)
      document.body.append(img)
      const known = setInterval(() => { if (img.naturalWidth && !out.known) { out.known = since(); clearInterval(known) } }, 1)
      await new Promise((d, f) => { img.onload = d; img.onerror = () => f(new Error('the picture failed')); if (img.complete && img.naturalWidth) d() })
      out.loaded = since(); await playing(); return out
    }, way, path.join(app.root, 'b.gif').replaceAll('/', path.sep), fs.statSync(path.join(from, name)).size)
    console.log(name, JSON.stringify(r))
  } catch (e) { console.log(name, way, String(e).slice(0, 200).replace(/\n/g, ' ')) } finally { await app.close().catch(() => {}) }
}
