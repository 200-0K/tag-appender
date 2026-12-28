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
    await app.says('Could not read 1 folder')

    await app.openFolder(path.join(app.home, 'few'))
    await app.until(() => app.has('.tile'), 'the files')
    await app.says('2 files')

    await app.type('#filter', 'nothing is called that')
    await app.waitForText('No file matches the filter', 'main')
    await app.clickText('Show all files')
    await app.until(() => app.has('.tile'), 'the files again')

    // Beside a single file, the list stays where it is.
    await app.key('g')
    await app.until(() => app.has('.row'), 'the list')
    await app.type('#filter', 'nothing is called that')
    await app.waitForText('No file matches the filter', 'main')
    await app.until(async () => !(await app.has('.row')), 'an empty list')
    await app.clickText('Show all files')
    await app.until(() => app.has('.row'), 'the list again')
  })
})

describe('a long list', () => {
  const COUNT = 4000
  let app
  before(async () => {
    const name = (i) => `${String(i).padStart(4, '0')} ${['ファイル', 'файл', 'ملف', 'été'][i % 4]}.bin`
    app = await openApp({
      files: Object.fromEntries(Array.from({ length: COUNT }, (_, i) => [name(i), 'x']))
    })
    // Whatever file was found first.
    await app.waitForText(`1 of ${COUNT.toLocaleString('en')}`, '.position')
    assert.match(await app.title(), /^0000/)
  })
  after(() => app.close())

  /** Scrolls in every frame, and tells how much of the list was empty at worst, and what is at the top in the end. */
  const scroll = (by, item) =>
    app.driver.executeAsyncScript(
      (by, item, done) => {
        const box = document.querySelector('.files')
        const top = box.getBoundingClientRect().top
        const items = () => [...box.querySelectorAll(item)].map((e) => [e, e.getBoundingClientRect()])
        let worst = 0
        let frames = 0
        const began = performance.now()
        const events = []
        const { fetch } = window
        window.fetch = (address, ...rest) => {
          const start = performance.now()
          const answer = fetch(address, ...rest)
          answer
            .finally(() => events.push([String(address).split('/').pop(), start, performance.now()]))
            .catch(() => {})
          return answer
        }
        const watch = new PerformanceObserver((list) =>
          list.getEntries().forEach((e) => events.push([e.name, e.startTime, e.startTime + e.duration]))
        )
        if (PerformanceObserver.supportedEntryTypes.includes('longtask')) watch.observe({ type: 'longtask' })
        const tick = () => {
          const places = items().map(([, place]) => place)
          const empty =
            Math.max(0, Math.min(...places.map((p) => p.top)) - top) +
            Math.max(0, top + box.clientHeight - Math.max(...places.map((p) => p.bottom)))
          worst = Math.max(worst, empty)
          if (++frames < 40) {
            box.scrollTop += by
            requestAnimationFrame(tick)
          } else {
            const stopped = performance.now()
            const look = () => {
              const [row] = items().find(([, place]) => place.bottom > top + 8)
              const first = Number(row.innerText.trim().slice(0, 4))
              const took = Math.round(performance.now() - stopped)
              // The grid has several files in a line, so this is only known for the list.
              const isRight = item !== '.row' || Math.abs(first - box.scrollTop / 44) <= 1
              if (isRight || took > 5000) {
                watch.disconnect()
                window.fetch = fetch
                const slow = events
                  .filter(([name, start, end]) => name === 'rows' || end - start > 50)
                  .map(
                    ([name, ...times]) => `${name} ${times.map((t) => Math.round(t - stopped)).join(' to ')}`
                  )
                slow.unshift(`began ${Math.round(began - stopped)}`, `${events.length} in all`)
                done({ worst, first, at: box.scrollTop, isRight, took, slow })
              } else requestAnimationFrame(look)
            }
            look()
          }
        }
        requestAnimationFrame(tick)
      },
      by,
      item
    )

  /** How far the current file is from the middle of the grid, where 1 is the edge. */
  const current = () =>
    app.run(() => {
      const [list, tile] = ['.files', '.tile.current'].map((s) =>
        document.querySelector(s)?.getBoundingClientRect()
      )
      if (!tile) return null
      const middle = (box) => box.top + box.height / 2
      return { off: Math.abs(middle(tile) - middle(list)) / ((list.height - tile.height) / 2) }
    })

  it('opens the grid where the current file is, every time', async () => {
    for (const at of [0.7, 0.2, 0.999, 0.45, 0]) {
      await app.click('[title="Grid (G)"]')
      await app.until(() => app.has('.tile'), 'the grid')
      await app.run((at) => {
        const box = document.querySelector('.files')
        box.scrollTop = at * box.scrollHeight
      }, at)
      const find = (at) => {
        const box = document.querySelector('.files')
        const { left, top, width, height } = box.getBoundingClientRect()
        const there = Math.abs(box.scrollTop - Math.min(at * box.scrollHeight, box.scrollHeight - height)) < 2
        const tile = document.elementFromPoint(left + width / 2, top + height / 2)?.closest('.tile')
        return (there && tile?.innerText.trim()) || null
      }
      // Other files are there for a moment, until those from this place are read.
      const near = (name) => name && Math.abs(Number(name.slice(0, 4)) - at * COUNT) < 60 && name
      const name = await app.until(async () => near(await app.run(find, at)), 'a file in the middle')
      const tile = () =>
        app.run(
          (name) => [...document.querySelectorAll('.tile')].find((t) => t.innerText.trim() === name),
          name
        )
      await app.clickOn(await tile())
      await app.clickOn(await tile(), { double: true })
      await app.waitForFile(name)
      for (const again of [1, 2, 3]) {
        await app.click('[title="Grid (G)"]')
        const { off } = await app.until(current, `${name} in the grid, opened ${again} times`)
        assert.ok(off <= 1.01, `${name} is out of sight, opened ${again} times: ${off}`)
        await app.click('[title="One file at a time (G)"]')
        await app.waitForFile(name)
      }
    }
  })

  it('leaving it does not swallow the next key', async () => {
    for (const [key, there] of [
      ['End', COUNT],
      ['Home', 1],
      ['ArrowRight', 2]
    ]) {
      await app.openGrid()
      await app.run((key) => {
        for (const pressed of ['g', key]) {
          document.body.dispatchEvent(new KeyboardEvent('keydown', { key: pressed, bubbles: true }))
        }
      }, key)
      await app.waitForText(`${there.toLocaleString('en')} of ${COUNT.toLocaleString('en')}`, '.position')
    }
  })

  it('is never empty while it is scrolled fast, down and up, and ends at the right files', async (test) => {
    for (const by of [300, 1500, 9000, -9000, 9000, -700]) {
      const { worst, first, at, isRight, took, slow } = await scroll(by, '.row')
      assert.ok(worst <= 8, `${worst} pixels were empty with ${by} in each frame`)
      assert.ok(isRight, `${first} is still not the file at ${at} after ${took} ms`)
      // Usually it takes a few milliseconds. A busy test machine can stand still for a moment.
      if (took > 100)
        test.diagnostic(
          `The files came ${took} ms after scrolling by ${by}. Slow answers: ${slow.join('; ')}`
        )
    }
  })

  it('measurement (temporary)', async (test) => {
    const leave = async () => {
      await app.openGrid()
      await app.key('g')
      await app.until(() => app.has('.row'), 'the list')
    }
    const top = async () => {
      await app.run(() => document.querySelector('.row button[role=option]').click())
      await app.run(() =>
        document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Home', bubbles: true }))
      )
      await app.waitForText(`1 of ${COUNT.toLocaleString('en')}`, '.position')
    }
    const pause = () => new Promise((done) => setTimeout(done, 2500))
    const ways = {
      'without the grid, after a pause': async () => (await top(), await pause()),
      'without the grid, at once': top,
      'after the grid and a pause': async () => (await top(), await leave(), await pause()),
      'after the grid, at once': async () => (await top(), await leave())
    }
    for (let round = 0; round < 2; round++) {
      for (const [way, prepare] of Object.entries(ways)) {
        await prepare()
        const { took, slow } = await scroll(300, '.row')
        test.diagnostic(`${way}: ${took} ms. ${slow.join('; ')}`)
      }
    }
  })

  it('neither is the grid', async () => {
    await app.key('g')
    await app.until(() => app.has('.tile'), 'the grid')
    for (const by of [1500, 9000, -9000]) {
      const { worst } = await scroll(by, '.tile')
      assert.ok(worst <= 8, `${worst} pixels were empty with ${by} in each frame`)
    }
  })
})
