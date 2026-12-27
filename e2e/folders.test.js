/** One sees at a glance which folder a file is in, without pointing at anything. */

import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { describe, it } from 'node:test'
import { Key, openApp, photograph } from './app.js'
import { png, psd } from './samples.js'

/** To look at it on Windows, where it matters most. */
const look = (name) => process.platform === 'win32' && photograph(name)

const DEEP = [
  'Archive',
  'Summer in the mountains with all of the grandparents',
  'Second week at the lake',
  'Evening walks'
]
const files = {
  'a.png': png(),
  'Japan 2024/京都/b.png': png(),
  'صور العائلة/العيد/c.png': png(),
  [`${DEEP.join('/')}/d.png`]: png()
}

/** The folder shown in a place, and whether its own name can be read in full. */
const folder = (app, place) =>
  app.run((place) => {
    const at = document.querySelector(place)?.querySelector('.folder')
    if (!at) return null
    const [above, own] = at.children
    const [outer, inner] = [at.parentElement, own].map((e) => e.getBoundingClientRect())
    const names = [...above.querySelectorAll('bdi')].map((name) => name.getBoundingClientRect().left)
    return {
      text: above.textContent + own.textContent,
      own: own.textContent.slice(1),
      whole: own.scrollWidth <= own.clientWidth && inner.right <= outer.right + 1 && inner.width > 0,
      // From left to right in every language.
      ordered: names.every((left, i) => (i === 0 ? left < inner.left : left > names[i - 1]))
    }
  }, place)

const withSubfolders = async (app) => {
  await app.click('[title="Show only some files"]')
  await app.choose('Include subfolders')
  await app.key(Key.ESCAPE)
}

/** Moves the first of the files to a folder of this name by tagging it, and goes back to it. */
const moveFirst = async (app, first, name) => {
  const to = path.join(app.home, name)
  fs.mkdirSync(to)
  await app.moveTo(to)
  await app.waitForFile(first)
  await app.addTags('sea')
  await app.clickTag('sea')
  await app.next('b.png', Key.ENTER)
  await app.next(first, Key.LEFT)
  return to
}

describe('the folder of a file', () => {
  it('is under its name, in the list and in the grid', async () => {
    const app = await openApp({ files })
    const local = (text) => text.replaceAll('/', path.sep)
    try {
      await app.waitForFile('a.png')
      assert.equal((await folder(app, '.title .where')).text, 'files')
      assert.equal((await folder(app, 'header .path')).own, 'files')
      assert.equal((await folder(app, 'header .path')).whole, true)

      await withSubfolders(app)
      for (const name of ['Japan 2024/京都/b.png', 'صور العائلة/العيد/c.png', `${DEEP.join('/')}/d.png`]) {
        await app.clickText(path.posix.basename(name), '.row .ellipsis')
        await app.waitForFile(path.posix.basename(name))
        const at = local(path.posix.dirname(name))
        const [title, row] = [await folder(app, '.title .where'), await folder(app, '.row.current')]
        assert.equal(title.text, local(`files/${path.posix.dirname(name)}`))
        assert.equal(row.text, at)
        for (const shown of [title, row]) {
          assert.equal(shown.own, path.posix.basename(path.posix.dirname(name)))
          assert.deepEqual([shown.whole, shown.ordered], [true, true], `${at} can be read`)
        }
      }

      look('folder-one')
      await app.key('g')
      await app.until(() => app.has('.tile.current'), 'the grid')
      look('folder-grid')
      const tile = await folder(app, '.tile.current')
      assert.deepEqual([tile.own, tile.whole], ['Evening walks', true])

      await withSubfolders(app)
      await app.until(() => app.run(() => document.querySelectorAll('.tile').length === 1), 'one file')
      assert.equal(await folder(app, '.tile'), null, 'all files are in the same folder')
    } finally {
      await app.close()
    }
  })

  it('is seen in the smallest window too, also when the file was moved there', async () => {
    const app = await openApp({ files: { 'a.png': png(), 'b.png': png() } })
    try {
      const to = await moveFirst(app, 'a.png', 'done 完了')
      assert.equal((await folder(app, '.title .where')).text, to)
      await app.key('g')
      const tiles = () =>
        app.run(() =>
          [...document.querySelectorAll('.tile')].map((t) => t.innerText.trim().split(/\s*\n\s*/))
        )
      await app.until(async () => (await tiles()).length === 2, 'the grid')
      assert.deepEqual(await tiles(), [['a.png', 'done 完了'], ['b.png']])
      await app.next('a.png', 'g')

      for (const width of [1200, 1100, 1000, 880]) {
        await app.driver.manage().window().setRect({ width, height: 560 })
        await app.until(() => app.run((width) => innerWidth <= width, width), `a window of ${width}`)
        const { own, whole } = await folder(app, '.title .where')
        assert.deepEqual([own, whole], ['done 完了', true], `the folder in a window of ${width}`)
        const [needs, has] = await app.run(() =>
          ['scrollWidth', 'clientWidth'].map((w) => document.querySelector('.title b')[w])
        )
        assert.ok(needs <= has, `the name in a window of ${width}`)
      }
      look('folder-small')
      await app.click('.title [title="Undo move"]')
      await app.until(
        async () => (await folder(app, '.title .where')).text === 'files',
        'the folder it is from'
      )
    } finally {
      await app.close()
    }
  })
})

it('the grid names another folder and leaves room for the file, also for a copy that was saved there', async () => {
  const long = 'a picture with a long name of its own.psd'
  const app = await openApp({ files: { [long]: psd(), 'b.png': png() } })
  const tiles = () =>
    app.run(() =>
      [...document.querySelectorAll('.tile .caption')].map((caption) => ({
        text: caption.innerText.trim().split(/\s*\n\s*/),
        room: caption.firstElementChild.clientWidth / caption.clientWidth,
        inside: caption.scrollWidth <= caption.clientWidth,
        dot: caption.querySelector('.new')?.clientWidth ?? 7
      }))
    )
  try {
    const to = await moveFirst(app, long, 'Finished holiday pictures of the whole family')
    await app.click('.stage .picture', { right: true })
    await app.choose('Save as PNG')
    await app.says('Saved')
    await app.key('g')
    await app.until(async () => (await tiles()).length === 3, 'the copy')
    const found = await tiles()
    const elsewhere = found.filter(({ text }) => text[1] === path.basename(to))
    assert.deepEqual([elsewhere.length, found.find(({ text }) => text[0] === 'b.png').text.length], [2, 1])
    for (const { text, room, inside, dot } of found) {
      assert.ok(room > 0.4 && inside, `${text}: ${room}`)
      assert.equal(dot, 7, `the mark of a new file at ${text}`)
    }
    assert.ok(await app.has('.tile .new'), 'the copy is marked as new')
    look('folder-elsewhere')
  } finally {
    await app.close()
  }
})

it('the grid stays where it is when the folder is read again', async () => {
  const many = { 'sub/z.png': png() }
  for (let i = 0; i < 400; i++) many[`${1000 + i}.png`] = png()
  const app = await openApp({ files: many })
  const inSight = () =>
    app.run(() => {
      const [list, tile] = ['.files', '.tile.current'].map((s) =>
        document.querySelector(s)?.getBoundingClientRect()
      )
      return !!tile && tile.top >= list.top - 1 && tile.bottom <= list.bottom + 1
    })
  /** Until everything has been drawn. For a moment, the nearest files that are known take the place of others. */
  const rest = () => new Promise((done) => setTimeout(done, 500))
  const counts = (text) => app.until(async () => (await app.status()) === text, text)
  try {
    await app.waitForFile('1000.png')
    await app.type('#filter', '1300')
    await app.waitForFile('1300.png')
    await app.key(Key.CONTROL, 'a')
    await app.key(Key.BACK_SPACE)
    await counts('400 files')
    await app.key(Key.ESCAPE)
    await app.key('g')
    await app.until(inSight, 'the file')
    for (const text of ['401 files', '400 files']) {
      await withSubfolders(app)
      await counts(text)
      await app.until(inSight, `the file among ${text}`)
      // It has to stay there.
      await rest()
      assert.ok(await inSight(), `the file among ${text}`)
    }

    // Smaller than now, as far as the app allows it.
    const { width, height } = await app.driver.manage().window().getRect()
    const shrink = async (narrower, lower) => {
      const to = { width: Math.max(880, width - narrower), height: Math.max(560, height - lower) }
      await app.driver.manage().window().setRect(to)
      await app.until(
        () =>
          app.run((to) => Math.abs(innerWidth - to.width) < 30 && Math.abs(innerHeight - to.height) < 30, to),
        `a window of ${to.width} × ${to.height}`
      )
      await rest()
    }

    // Also at the lower edge of a window that gets narrower and lower at once.
    await app.key(Key.DOWN)
    await app.key(Key.DOWN)
    await app.until(inSight, 'the file two rows below')
    await shrink(300, 250)
    assert.ok(await inSight(), 'the file in the smaller window')
    await shrink(0, 0)

    // Elsewhere in the list, a window of another size shows the same files too.
    const middle = () =>
      app.run(() => {
        const { left, top, width, height } = document.querySelector('.files').getBoundingClientRect()
        const tile = document.elementFromPoint(left + width / 2, top + height / 2)?.closest('.tile')
        return Number.parseInt(tile?.title.split(/[\\/]/).at(-1))
      })
    const columns = () =>
      app.run(() => getComputedStyle(document.querySelector('.window')).gridTemplateColumns.split(' ').length)
    await app.run(() => (document.querySelector('.files').scrollTop = 1500))
    await rest()
    const [before, usual] = [await middle(), await columns()]
    assert.ok(before < 1100, `${before} is far from the current file`)
    for (const less of [60, 300, 0]) {
      await shrink(less, 0)
      assert.equal((await columns()) < usual, less > 0, `other columns with ${less} pixels less`)
      const now = await middle()
      assert.ok(
        Math.abs(now - before) < 20,
        `${before} was in the middle, and ${now} with ${less} pixels less`
      )
    }
  } finally {
    await app.close()
  }
})
