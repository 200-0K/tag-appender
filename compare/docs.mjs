import fs from 'node:fs'; import path from 'node:path'; import os from 'node:os'
import { openApp, Key, photograph } from '../e2e/app.js'
const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'first-'))
const names = fs.readdirSync(process.argv[2])
names.forEach((n, i) => { fs.linkSync(path.join(process.argv[2], n), path.join(folder, `${i}b ${n}`)); for (const f of ['a', 'c', 'd']) fs.writeFileSync(path.join(folder, `${i}${f}.md`), 'x') })
const app = await openApp({ folder })
await app.driver.manage().setTimeouts({ script: 60000 })
await app.until(() => app.title(), 'x')
for (const n of names) {
  await new Promise((r) => setTimeout(r, 3000))
  const r = await app.run(async (n) => {
    const t = performance.now(); let last = t, longest = 0
    document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }))
    const out = {}
    const ready = () => {
      if (!document.querySelector('.title b')?.textContent.endsWith(n)) return false
      out.name ??= Math.round(performance.now() - t)
      const v = document.querySelector('.stage video'); if (v) return v.readyState >= 2 && v.currentTime > 0
      const time = Number(document.querySelector('[aria-label="Position"]')?.value)
      if (document.querySelector('.player')) { if (/×/.test(document.querySelector('.title p')?.innerText)) out.known ??= Math.round(performance.now() - t); return time > 0 }
      const c = document.querySelector('.pdf canvas'); if (!c || c.width === 300 || !c.width) return false
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height >> 1).data; let dark = 0
      for (let i = 0; i < d.length; i += 400) if (d[i + 3] && d[i] < 200) dark++
      return dark > 20
    }
    while (performance.now() - t < 30000) { await new Promise((r) => requestAnimationFrame(r)); longest = Math.max(longest, performance.now() - last); last = performance.now(); if (ready()) break }
    return { ...out, ready: Math.round(performance.now() - t), longest: Math.round(longest) }
  }, n)
  console.log(n, JSON.stringify(r))
  if (/mp4|avi/.test(n)) photograph(n)
  for (let i = 0; i < 3; i++) await app.key(Key.ARROW_RIGHT)
}
await app.close(); fs.rmSync(folder, { recursive: true })
