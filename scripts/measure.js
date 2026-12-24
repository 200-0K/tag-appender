/**
 * Measures the real app with a folder: node scripts/measure.js <folder> [more folders]
 * Set APP to a release build. Prints one line of JSON per folder. The first 13 files must be photos.
 */

import path from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { openApp } from '../e2e/app.js'
import { memory } from './memory.js'

const middle = (numbers) => numbers.sort((a, b) => a - b)[numbers.length >> 1]
const number = (text) => Number(text.replaceAll(',', ''))

for (const folder of process.argv.slice(2)) {
  const tags = Array.from({ length: 40 }, (_, i) => ({ name: `tag${i}` }))
  const workspaces = [{ id: 'default', name: 'Default', dir: path.resolve(folder), currentProfile: null }]
  const started = Date.now()
  const app = await openApp({
    folder,
    args: [],
    data: {
      'tags.ta': JSON.stringify({ tags, groups: [], version: 2 }),
      'config.json': JSON.stringify({ workspaces, activeWorkspaceId: 'default' })
    }
  })
  const result = { folder: path.basename(folder), window_ms: Date.now() - started }
  try {
    await app.until(() => app.title(), 'the first file', 60000)
    result.usable_ms = Date.now() - started
    await app.until(() => app.has('.status[aria-busy=false]'), 'the whole folder', 60000)
    result.all_ms = Date.now() - started
    await app.click('.status .now')
    result.files = number((await app.text('.menu p')).match(/of ([\d,]+) tagged/)[1])
    await app.click('.status .now')

    await sleep(1500)
    const next = []
    for (let i = 0; i < 12; i++) {
      next.push(
        await app.run(
          () =>
            new Promise((done) => {
              const name = () => document.querySelector('.title b').textContent
              const before = name()
              const start = performance.now()
              document.querySelector('[aria-label="Next"]').click()
              // Until the next photo is there, not only its name.
              const photo = () => document.querySelector('.stage .picture')?.dataset.path ?? ''
              const look = () =>
                name() !== before && photo().endsWith(name())
                  ? done(performance.now() - start)
                  : requestAnimationFrame(look)
              requestAnimationFrame(look)
            })
        )
      )
      await sleep(80)
    }
    result.next_ms = { median: Math.round(middle(next)), max: Math.round(Math.max(...next)) }

    // From one end of the list to the other, until the rows are on the screen.
    result.jump_ms = Math.round(
      await app.run(
        () =>
          new Promise((done) => {
            const list = document.querySelector('.files')
            const start = performance.now()
            const first = document.querySelector('.row')?.textContent
            list.scrollTop = list.scrollHeight
            const look = () =>
              document.querySelector('.row')?.textContent !== first
                ? done(performance.now() - start)
                : requestAnimationFrame(look)
            requestAnimationFrame(look)
          })
      )
    )
    await sleep(400)
    result.last = await app.run(() => [...document.querySelectorAll('.row .text')].at(-1).innerText.trim())
    result.memory_mb = memory(path.basename(process.env.APP))
  } finally {
    await app.close()
  }
  console.log(JSON.stringify(result))
}
