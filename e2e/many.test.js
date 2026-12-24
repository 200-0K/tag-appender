import assert from 'node:assert/strict'
import { after, before, describe, it } from 'node:test'
import { alike, By, Key, openApp } from './app.js'
import { png } from './samples.js'

const tile = (n) => `.tile:nth-child(${n})`

describe('tagging many files in the grid', () => {
  let app
  before(async () => {
    const files = Object.fromEntries('abcdefghi'.split('').map((n) => [`${n}.png`, png()]))
    app = await openApp({
      files: { ...files, 'i.png': png(100, 400), 'a.txt': 'sea,old', 'b.txt': 'sea', 'c.txt': 'sea,red' }
    })
    await app.waitForFile('a.png')
    await app.addTags('sea, red, blue')
    await app.key('g')
    await app.until(() => app.has(tile(9)), 'the grid')
  })
  after(() => app.close())

  it('shows whole pictures, however tall they are', async () => {
    /** Whether the picture is seen at the upper end of its place, and at the left side. */
    const seen = async () => {
      const spots = await app.run(
        (picture) => {
          const { left, top, width, height } = document.querySelector(picture).getBoundingClientRect()
          return [
            [left + width / 2, top + 6],
            [left + 6, top + height / 2]
          ]
        },
        `${tile(9)} .picture`
      )
      return (await app.painted(...spots)).map((colour) => alike(colour, [80, 140, 220]))
    }
    await app.until(async () => (await seen())[0], 'the picture')
    assert.deepEqual(await seen(), [true, false], 'there is room next to it')
  })

  it('shows what the selected files have in common', async () => {
    await app.click(tile(1))
    await app.click(tile(3), { shift: true })
    await app.waitForText('3 selected')
    assert.deepEqual(await app.marks(), { sea: 'all', red: 'some', old: 'some other' })
    assert.match(await (await app.tagRow('red')).getText(), /1 of 3/)
    assert.equal(await app.text('#tag'), 'Tag 3 files')
    assert.equal(await app.text('.foot .sum span'), 'No tag changes')
  })

  it('a look at the filter field leaves them selected', async () => {
    await app.key('f')
    await app.driver.findElement(By.css('#filter')).sendKeys(Key.ENTER)
    await app.clickTag('blue', { ctrl: true })
    assert.equal(await app.text('#tag'), 'Tag 3 files')
    await app.clickTag('blue', { ctrl: true })
  })

  it('Ctrl+click adds a tag to all of them and leaves the others alone', async () => {
    await app.clickTag('blue', { ctrl: true })
    assert.deepEqual(await app.marks(), { sea: 'all', red: 'some', blue: 'new', old: 'some other' })
    await app.key(Key.ENTER)
    await app.until(() => app.read('c.txt') === 'blue,red,sea', 'the tags of c')
    assert.equal(app.read('a.txt'), 'blue,old,sea')
    assert.equal(app.read('b.txt'), 'blue,sea')
  })

  it('goes on with the file after the selection, keeping only clicked tags', async () => {
    await app.until(
      async () =>
        (await app.run(() => document.querySelector('.tile.selected')?.title ?? '')).endsWith('d.png'),
      'the file d'
    )
    await app.until(async () => (await app.text('#tag')) === 'Tag', 'one selected file')
    assert.deepEqual(await app.marks(), { blue: 'new' })
  })

  it('a plain click replaces the tags, as with a single file', async () => {
    await app.click(tile(1))
    await app.click(tile(2), { ctrl: true })
    await app.waitForText('2 selected')
    await app.clickTag('red')
    assert.equal(await app.text('.foot .sum span'), 'Adds 1 tag, removes 3')
    assert.deepEqual(await app.marks(), { sea: 'gone', red: 'new', blue: 'gone', old: 'gone' })
    await app.click('#tag')
    await app.until(() => app.read('b.txt') === 'red', 'the new tag')
    assert.equal(app.read('a.txt'), 'red')
    await app.key(Key.CONTROL, 'z')
    await app.until(
      () => app.read('a.txt') === 'blue,old,sea' && app.read('b.txt') === 'blue,sea',
      'the undo of both'
    )
  })

  it('selects everything and nothing', async () => {
    await app.key(Key.CONTROL, 'a')
    await app.waitForText('9 selected')
    await app.key(Key.ESCAPE)
    await app.until(() => app.run(() => !document.querySelector('.tile.selected')), 'no selection')
  })

  it('a double click opens the file by itself', async () => {
    await app.click(tile(5), { double: true })
    await app.waitForFile('e.png')
  })

  it('Ctrl+click in the list starts a selection', async () => {
    await app.click('.row:nth-child(7) button[role=option]', { ctrl: true })
    await app.waitForText('2 selected')
    // The grid opens for it, and its tiles come right after its header.
    const marked = () =>
      app.run(() => [...document.querySelectorAll('.tile.selected')].map((t) => t.innerText.trim()))
    await app.until(async () => (await marked()).length, 'the selected files')
    assert.deepEqual(await marked(), ['e.png', 'g.png'])
  })
})

describe('changing a tag in every file', () => {
  it('says how many files it affects, renames, and undoes', async () => {
    const app = await openApp({
      files: { 'a.png': png(), 'a.txt': 'sea,old', 'b.png': png(), 'b.txt': 'sea', 'c.png': png() }
    })
    try {
      await app.waitForFile('a.png')
      await app.clickTag('sea', { right: true })
      await app.clickText('Rename in all files')
      await app.until(() => app.has('dialog input'), 'the name dialog')
      const name = await app.driver.findElement({ css: 'dialog input' })
      await name.clear()
      await name.sendKeys('ocean', Key.ENTER)
      await app.waitForText('Rename sea to ocean in 2 files?', 'dialog')
      await app.clickText('Rename')
      await app.until(() => app.read('b.txt') === 'ocean', 'the new name')
      assert.equal(app.read('a.txt'), 'ocean,old')
      await app.clickUndo()
      await app.until(() => app.read('a.txt') === 'sea,old' && app.read('b.txt') === 'sea', 'the undo')
    } finally {
      await app.close()
    }
  })
})
