/**
 * Measures how long files take to appear: node scripts/measure-media.js <folder with media>
 * Set APP to a release build. Goes to every file directly, with nothing prepared. Prints one line per file:
 * the time until something is shown, until the sharp picture is shown, and the longest the interface stood still.
 */

import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { openApp } from '../e2e/app.js'

const source = path.resolve(process.argv[2])
const names = fs.readdirSync(source).sort()
const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'measure-'))
// Ctrl+arrow moves five files, and only direct neighbours are prepared.
fs.writeFileSync(path.join(folder, '000-0.md'), '')
names.forEach((name, i) => {
  const start = String(i).padStart(3, '0')
  fs.linkSync(path.join(source, name), path.join(folder, `${start}-5-${name}`))
  for (let n = 1; n < 5; n++) fs.writeFileSync(path.join(folder, `${start}-${n}.md`), '')
})

const app = await openApp({ folder })
try {
  await app.driver.manage().setTimeouts({ script: 60000 })
  await app.until(() => app.title(), 'the first file')
  for (const name of names) {
    const result = await app.run(async (name) => {
      const wait = () => new Promise((r) => requestAnimationFrame(r))
      const started = performance.now()
      const since = () => Math.round(performance.now() - started)
      document.body.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'ArrowRight', ctrlKey: true, bubbles: true })
      )
      const result = { name }
      let last = started
      let longest = 0
      while (performance.now() - started < 30000) {
        await wait()
        longest = Math.max(longest, performance.now() - last)
        last = performance.now()
        const stage = document.querySelector('.stage')
        const here = document.querySelector('.title b')?.textContent.endsWith(name)
        if (!here || !stage) continue
        result.name_ms ??= since()
        const picture = stage.querySelector('.picture')
        const image = picture?.dataset.path?.endsWith(name)
        const other = stage.querySelector('video, .details, .pdf canvas, pre')
        if (image || other) result.shown_ms ??= since()
        if (picture?.dataset.quick === undefined && (image || other)) {
          result.sharp_ms = since()
          break
        }
      }
      result.still_ms = Math.round(longest)
      return result
    }, name)
    console.log(JSON.stringify(result))
  }
} finally {
  await app.close()
  fs.rmSync(folder, { recursive: true })
}
