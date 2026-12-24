import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { Key, openApp } from './app.js'
import { gif, layeredPsd, png, psd, readPng, wav } from './samples.js'

const SKY = [40, 90, 200, 255]
const SUN = [250, 200, 40, 255]
const GREY = [90, 90, 90]
const NOTHING = [0, 0, 0, 0]
const poster = layeredPsd(
  80,
  40,
  [
    { name: '空', area: [0, 0, 80, 40], colour: SKY.slice(0, 3) },
    { name: 'Солнце / "1"', area: [0, 0, 40, 40], colour: SUN.slice(0, 3), effect: 'DrSh' },
    { name: 'Notes', area: [0, 0, 80, 40], colour: [0, 0, 0], hidden: true }
  ],
  // Unlike the layers, to tell the two apart.
  GREY
)
const files = {
  '1 ملصق 夏.psd': poster,
  '1 ملصق 夏.txt': 'море, 海',
  '2 photo.png': png(60, 30),
  '3 moving.gif': gif(8, 8, [
    [200, 30, 30],
    [30, 30, 200]
  ]),
  '4 sound.wav': wav(),
  '5 broken.jpg': 'not a picture',
  '6 other.psd': psd()
}
const start = Object.keys(files).sort()

describe('saving', () => {
  let app
  before(async () => {
    app = await openApp({ files })
    await app.waitForFile('1 ملصق 夏.psd')
    await app.waitForText('of 3', '[aria-label="Layers"]')
  })
  after(() => app.close())

  const menu = () =>
    app.run(() =>
      [...document.querySelectorAll('.menu .item')].map((e) => e.innerText.replace(/\s+/g, ' ').trim())
    )
  const layer = (name) =>
    app.run(
      (name) => [...document.querySelectorAll('.layer .name')].find((e) => e.innerText.trim() === name),
      name
    )
  /** Chooses from the menu, whose entries may name a key too. */
  const choose = async (text) => {
    const entry = (text) =>
      [...document.querySelectorAll('.menu .item')].find((e) => e.innerText.trim().startsWith(text)) ?? null
    await app.clickOn(await app.until(() => app.run(entry, text), text))
  }
  const added = () => app.files().filter((name) => !start.includes(name))
  const saved = async (text) => {
    await app.waitForText(text, '.toast')
    return added()
  }
  const undo = async () => {
    await app.clickText('Undo', '.toast button')
    await app.waitForText('Undone', '.toast')
    assert.deepEqual(app.files(), start)
  }
  const rows = () =>
    app.run(() =>
      [...document.querySelectorAll('aside .row')].map(
        (row) => row.querySelector('.text .ellipsis').textContent + (row.querySelector('.new') ? ' *' : '')
      )
    )
  const next = async (name) => {
    await app.key(Key.ARROW_RIGHT)
    await app.waitForFile(name)
  }

  it('offers what fits the file on a right click', async () => {
    await app.click('.stage .picture', { right: true })
    assert.deepEqual(await menu(), [
      'Save as PNG Ctrl+S',
      'Copy picture Ctrl+C',
      'Export… Ctrl+E',
      'Open in its own app O',
      'Show in folder',
      'Bookmark B'
    ])
    await app.key(Key.ESCAPE)
    assert.deepEqual(await menu(), [])
  })

  it('saves the picture that Photoshop made, beside the original and with its tags', async () => {
    await app.key(Key.CONTROL, 's')
    assert.deepEqual(await saved('Saved 1 ملصق 夏 - copy.png'), [
      '1 ملصق 夏 - copy.png',
      '1 ملصق 夏 - copy.txt'
    ])
    assert.deepEqual(app.read('1 ملصق 夏 - copy.txt'), 'море, 海')
    const picture = readPng(fs.readFileSync(path.join(app.root, '1 ملصق 夏 - copy.png')))
    assert.deepEqual([picture.width, picture.height, picture.at(0.2, 0.5)], [80, 40, GREY])
    assert.equal(await app.title(), '1 ملصق 夏.psd', 'one stays where one is')
    await app.until(
      async () => (await rows())[1] === '1 ملصق 夏 - copy.png *',
      'the new file after the original'
    )
    await app.waitForText('1 of 7', '.title')
    await undo()
    await app.until(async () => (await rows())[1] === '2 photo.png', 'the list as before')
  })

  it('saves the layers that are seen, and says what is missing', async () => {
    await app.click('[aria-label="Hide 空"]')
    await app.click('.stage .picture', { right: true })
    await choose('Save this view as PNG')
    await saved('Saved 1 ملصق 夏 - 1 layer.png. The shadow of “Солнце / "1"” is not drawn')
    const picture = readPng(fs.readFileSync(path.join(app.root, '1 ملصق 夏 - 1 layer.png')))
    assert.deepEqual([picture.at(0.2, 0.5), picture.at(0.8, 0.5)], [SUN, NOTHING])
    await undo()
    await app.clickText('Reset')
  })

  it('saves one layer, also a hidden one', async () => {
    await app.clickOn(await layer('Notes'), { right: true })
    assert.deepEqual(await menu(), ['Save “Notes” as PNG', 'Copy layer', 'Show only this'])
    await choose('Save “Notes” as PNG')
    await saved('Saved 1 ملصق 夏 - Notes.png')
    const picture = readPng(fs.readFileSync(path.join(app.root, '1 ملصق 夏 - Notes.png')))
    assert.deepEqual(picture.at(0.5, 0.5), [0, 0, 0, 255])
    await undo()
  })

  it('saves several layers in one picture or in one for each', async () => {
    await app.clickOn(await layer('空'))
    await app.clickOn(await layer('Солнце / "1"'), { ctrl: true })
    await app.clickOn(await layer('空'), { right: true })
    assert.deepEqual(await menu(), [
      'Save 2 layers in one PNG',
      'Save as 2 separate PNGs',
      'Copy layers',
      'Show only these'
    ])
    await choose('Save 2 layers in one PNG')
    await saved('Saved 1 ملصق 夏 - 2 layers.png')
    const both = readPng(fs.readFileSync(path.join(app.root, '1 ملصق 夏 - 2 layers.png')))
    assert.deepEqual([both.at(0.2, 0.5), both.at(0.8, 0.5)], [SUN, SKY])
    await undo()

    await app.clickOn(await layer('空'), { right: true })
    await choose('Save as 2 separate PNGs')
    const [sun, , sky] = await saved('Saved 2 files')
    assert.deepEqual([sun, sky], ['1 ملصق 夏 - Солнце - 1.png', '1 ملصق 夏 - 空.png'])
    const colours = [sun, sky].map((name) => readPng(fs.readFileSync(path.join(app.root, name))).at(0.8, 0.5))
    assert.deepEqual(colours, [NOTHING, SKY])
    // Both at once.
    await undo()
  })

  it('shows the new file, also if the filter hides it', async () => {
    await app.type('#filter', 'psd')
    await app.waitForText('1 of 2', '.title')
    await app.run(() => document.activeElement.blur())
    await app.key(Key.CONTROL, 's')
    await saved('Saved 1 ملصق 夏 - copy.png')
    await app.waitForText('1 of 2', '.title')
    await app.clickText('Show', '.toast button')
    await app.waitForFile('1 ملصق 夏 - copy.png')
    await app.until(async () => (await rows())[1] === '1 ملصق 夏 - copy.png', 'the file without the dot')
    // Without the file on screen, the one it was made from is there again.
    await app.key(Key.CONTROL, 'z')
    await app.waitForFile('1 ملصق 夏.psd')
    assert.deepEqual(app.files(), start)
  })

  it('saves a PNG as JPG, and never takes a name twice', async () => {
    await next('2 photo.png')
    for (const name of ['2 photo - copy.jpg', '2 photo - copy (2).jpg']) {
      await app.click('.stage .picture', { right: true })
      await choose('Save as JPG')
      await saved(`Saved ${name}`)
      assert.equal(fs.readFileSync(path.join(app.root, name)).readUInt16BE(0), 0xffd8)
    }
    assert.deepEqual((await rows()).slice(1, 5), [
      '2 photo.png',
      '2 photo - copy (2).jpg *',
      '2 photo - copy.jpg *',
      '3 moving.gif'
    ])
    await app.clickText('Undo', '.toast button')
    await app.waitForText('Undone: Saved 2 photo - copy (2).jpg', '.toast')
    await app.key(Key.CONTROL, 'z')
    await app.waitForText('Undone: Saved 2 photo - copy.jpg', '.toast')
    assert.deepEqual(app.files(), start)
  })

  it('saves a file from the list without going to it', async () => {
    const row = (name) =>
      app.run((n) => [...document.querySelectorAll('aside .row')].find((r) => r.innerText.includes(n)), name)
    await app.clickOn(await row('3 moving.gif'), { right: true })
    await choose('Save first picture as PNG')
    await saved('Saved 3 moving - first picture.png')
    const picture = readPng(fs.readFileSync(path.join(app.root, '3 moving - first picture.png')))
    assert.deepEqual(picture.at(0.5, 0.5), [200, 30, 30])
    assert.equal(await app.title(), '2 photo.png')
    await undo()

    await app.clickOn(await row('4 sound.wav'), { right: true })
    assert.deepEqual(
      await menu(),
      ['Open in its own app', 'Show in folder', 'Bookmark'],
      'keys are for the file on screen'
    )
    await choose('Bookmark')
    await app.until(() => app.run(() => !!document.querySelector('aside [title=Bookmarked]')), 'the bookmark')
  })

  it('says why something cannot be saved, and leaves nothing behind', async () => {
    const row = await app.run(() =>
      [...document.querySelectorAll('aside .row')].find((r) => r.innerText.includes('5 broken.jpg'))
    )
    await app.clickOn(row, { right: true })
    await choose('Save as PNG')
    await app.waitForText('Could not save 5 broken - copy.png', '.toast')
    assert.deepEqual(app.files(), start)
    assert.doesNotMatch(await app.text('.toast'), /Undo|Show/)
  })

  it('works in the grid too', async () => {
    await app.key('g')
    await app.until(() => app.has('.tile'), 'the grid')
    const tile = () => app.run(() => document.querySelectorAll('.tile')[5])
    await app.clickOn(await tile(), { right: true })
    await choose('Save as PNG')
    await saved('Saved 6 other - copy.png')
    await app.until(() => app.run(() => !!document.querySelector('.tile .new')), 'the dot')
    await undo()
    await app.key('g')
  })

  it('copies every pixel', async (t) => {
    let size
    if (process.platform === 'win32') {
      size = () =>
        execFileSync('powershell', [
          '-NoProfile',
          '-Command',
          'Add-Type -AssemblyName System.Drawing; $i = Get-Clipboard -Format Image; "$($i.Width) $($i.Height)"'
        ]).toString()
    } else if (process.platform === 'linux') {
      size = () => {
        const copied = readPng(execFileSync('xclip', '-selection clipboard -t image/png -o'.split(' ')))
        return `${copied.width} ${copied.height}`
      }
    } else return t.skip('there is no tool to look into the clipboard')
    await app.waitForFile('6 other.psd')
    await app.key(Key.CONTROL, 'c')
    await app.waitForText('Copied', '.toast')
    assert.equal(size().trim(), '120 90')
  })
})
