import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { Key, openApp, photograph } from './app.js'

const from = path.join(import.meta.dirname, 'clips')
const names = fs.readdirSync(from)

describe('short clips', { skip: process.platform !== 'win32' }, () => {
  let app
  before(async () => {
    app = await openApp({
      files: Object.fromEntries(names.map((n) => [n, fs.readFileSync(path.join(from, n))]))
    })
  })
  after(() => app.close())
  const now = () =>
    app.run(() => {
      const p = document.querySelector('[aria-label="Position"]')
      return {
        time: Number(p?.value),
        length: Number(p?.max),
        button: document.querySelector('.controls button')?.title,
        title: document.querySelector('.title').innerText.replace(/\s+/g, ' ').slice(0, 90)
      }
    })
  for (const [i, name] of names.entries()) {
    it(name, async () => {
      const start = Date.now()
      if (i) await app.key(Key.ARROW_RIGHT)
      await app.waitForFile(name)
      const s = await app.until(async () => {
        const s = await now()
        return s.length > 2.5 && s.time > 0.4 && s
      }, `${name} to play`)
      const area = await app.run(() => {
        const { x, y, width, height } = document.querySelector('.screen').getBoundingClientRect()
        return [screenX + x, screenY + y, width, height].map((n) => Math.round(n * devicePixelRatio))
      })
      const played = Date.now() - start
      const colours = await photograph(`clip-${i + 1}`, area)
      const end = await app.until(async () => {
        const s = await now()
        return s.button.startsWith('Play') && s
      }, `the end of ${name}`)
      console.log(
        'CLIP',
        name,
        played,
        'ms',
        'colours',
        colours,
        'length',
        s.length,
        'end',
        end.time,
        s.title
      )
      assert.ok(colours >= 4, `${colours} colours`)
      assert.equal(end.time, end.length)
    })
  }
})
