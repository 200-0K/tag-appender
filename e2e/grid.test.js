import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { openApp, photograph } from './app.js'
import { png } from './samples.js'

const LONG = 'A.Very.Long.Name.2026.1080p.WEB-DL.DDP5.1.Atmos.H.264-NOBODY'
const windows = process.platform === 'win32'

describe('the grid', () => {
  let app
  const folder = (name, count, file = png(200, 400)) => {
    const at = path.join(app.home, name)
    fs.mkdirSync(at)
    for (let i = 0; i < count; i++) fs.writeFileSync(path.join(at, `${name} ${LONG} ${1000 + i}.png`), file)
    return at
  }
  const size = (width, height) => app.driver.manage().window().setRect({ width, height })
  const scroll = (to) => app.run((to) => (document.querySelector('.files').scrollTop = to), to)
  const pictures = () =>
    app.until(
      () =>
        app.run(() => {
          const all = [...document.querySelectorAll('.tile img')]
          return all.length > 0 && all.every((image) => image.complete)
        }),
      'the pictures'
    )

  before(async () => {
    const files = {}
    for (let i = 0; i < 300; i++) {
      const name = i % 3 ? `${1000 + i} ${LONG}` : `${1000 + i}`
      if (i % 2) files[`${name}.png`] = png(400, 200)
      else files[`${name}.srt`] = 'text'
    }
    app = await openApp({ files })
    await app.key('g')
    await app.until(() => app.has('.tile'), 'the grid')
  })
  after(() => app.close())

  it('keeps every file in its own place, however long its name is', async () => {
    for (const [width, height] of [
      [880, 560],
      [1110, 700],
      [1380, 860]
    ]) {
      await size(width, height)
      await app.until(() => app.run((w) => Math.abs(innerWidth - w) < 20, width), `${width} pixels`)
      await pictures()
      const wrong = await app.run(() => {
        const box = (e) => e.getBoundingClientRect()
        const inside = (a, b) =>
          a.left >= b.left - 1 && a.right <= b.right + 1 && a.top >= b.top - 1 && a.bottom <= b.bottom + 1
        const tiles = [...document.querySelectorAll('.tile')]
        const list = box(document.querySelector('.files'))
        return tiles
          .filter((tile, i) => {
            const [own, last] = [box(tile), i > 0 && box(tiles[i - 1])]
            const apart = !last || own.top >= last.bottom - 1 || own.left >= last.right - 1
            const within = [...tile.querySelectorAll('*')].every((part) => inside(box(part), own))
            return !apart || !within || own.right > list.right + 1
          })
          .map((tile) => tile.title)
      })
      assert.deepEqual(wrong, [], `${width} pixels`)
      if (windows) photograph(`grid-${width}`)
    }
  })

  const openAndWait = async (at) => {
    await app.openFolder(at)
    const there = (at) => document.querySelector('.tile')?.title.startsWith(at) ?? false
    await app.until(() => app.run(there, at + path.sep), at)
    await pictures()
  }

  it('starts the next folder at its beginning', async () => {
    await scroll(4000)
    await pictures()
    await openAndWait(folder('large', 200))
    const [name, scrolled, below] = await app.run(() => {
      const [list, tile] = ['.files', '.tile'].map((s) => document.querySelector(s))
      return [tile.title, list.scrollTop, tile.getBoundingClientRect().top - list.getBoundingClientRect().top]
    })
    assert.match(name, /1000\.png$/)
    assert.equal(scrolled, 0)
    assert.ok(below >= 0 && below < 20, `${below}`)
    if (windows) photograph('grid-next')
  })

  it('never shows a folder under the pictures of the last one', async () => {
    const folders = [folder('one', 30), folder('two', 30)]
    await openAndWait(folders[0])
    // A web view goes on showing the last picture until the next one is there, so none may change its file.
    await app.run(() => {
      window.wrong = []
      const owners = new Map()
      const look = () => {
        for (const image of document.querySelectorAll('.tile img')) {
          const now = image.closest('.tile').title
          const before = owners.get(image)
          if (before && before !== now) window.wrong.push(`${now} looks like ${before}`)
          owners.set(image, now)
        }
        window.looking = requestAnimationFrame(look)
      }
      look()
    })
    // The next folder is often there before the list was empty, but not always.
    for (let i = 1; i < 7; i++) await openAndWait(folders[i % 2])
    const wrong = await app.run(() => {
      cancelAnimationFrame(window.looking)
      return window.wrong
    })
    assert.deepEqual(wrong, [])
  })

  it('says when there is nothing to show', async () => {
    await scroll(3000)
    await app.openFolder(folder('few', 2))
    await app.until(() => app.run(() => document.querySelectorAll('.tile').length === 2), 'two files')

    await app.openFolder(folder('empty', 0))
    await app.waitForText('There are no files in this folder', 'main')

    await app.openFolder(path.join(app.home, 'missing'))
    await app.waitForText('This folder could not be read', 'main')
    await app.waitForText('1 folder could not be read', '.toast')

    await app.openFolder(path.join(app.home, 'few'))
    await app.until(() => app.has('.tile'), 'the files')
    assert.equal(await app.has('.toast'), false, 'the message was about another folder')

    await app.type('#filter', 'nothing is called that')
    await app.waitForText('No file matches the filter', 'main')
    await app.clickText('Show all files')
    await app.until(() => app.has('.tile'), 'the files again')
  })
})
