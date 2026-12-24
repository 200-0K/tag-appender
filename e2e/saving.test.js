import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { after, before, describe, it } from 'node:test'
import { Key, openApp } from './app.js'
import { gif, layeredPsd, png, psd, readPng } from './samples.js'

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
  '4 フォント.ttf': 'letters',
  '5 broken.jpg': 'not a picture',
  '6 other.psd': psd()
}

describe('saving', () => {
  let app
  before(async () => {
    app = await openApp({ files })
    await app.waitForFile('1 ملصق 夏.psd')
    await app.waitForText('of 3', '[aria-label="Layers"]')
  })
  after(() => app.close())

  const layer = (name) =>
    app.run(
      (name) => [...document.querySelectorAll('.layer .name')].find((e) => e.innerText.trim() === name),
      name
    )
  const rows = () =>
    app.run(() =>
      [...document.querySelectorAll('aside .row')].map(
        (row) => row.querySelector('.text .ellipsis').textContent + (row.querySelector('.new') ? ' *' : '')
      )
    )

  it('offers what fits the file on a right click', async () => {
    await app.click('.stage .picture', { right: true })
    assert.deepEqual(await app.menu(), [
      'Save as PNG Ctrl+S',
      'Copy picture Ctrl+C',
      'Export… Ctrl+E',
      'Bookmark B',
      'Show in folder',
      'Open in its own app O'
    ])
    await app.key(Key.ESCAPE)
    assert.deepEqual(await app.menu(), [])
  })

  it('saves the picture that Photoshop made, beside the original and with its tags', async () => {
    await app.key(Key.CONTROL, 's')
    assert.deepEqual(await app.saved('1 ملصق 夏 - copy.png'), [
      '1 ملصق 夏 - copy.png',
      '1 ملصق 夏 - copy.txt'
    ])
    assert.deepEqual(app.read('1 ملصق 夏 - copy.txt'), 'море, 海')
    const picture = readPng(app.bytes('1 ملصق 夏 - copy.png'))
    assert.deepEqual([picture.width, picture.height, picture.at(0.2, 0.5)], [80, 40, GREY])
    assert.equal(await app.title(), '1 ملصق 夏.psd', 'one stays where one is')
    await app.until(
      async () => (await rows())[1] === '1 ملصق 夏 - copy.png *',
      'the new file after the original'
    )
    await app.waitForText('1 of 7', '.title')
    await app.undo()
    await app.until(async () => (await rows())[1] === '2 photo.png', 'the list as before')
  })

  it('saves the layers that are seen, and says what is missing', async () => {
    await app.click('[aria-label="Hide 空"]')
    await app.click('.stage .picture', { right: true })
    await app.choose('Save this view as PNG')
    await app.saved('1 ملصق 夏 - 1 layer.png. The shadow of “Солнце / "1"” is not drawn')
    // That is longer than the line at the top. Its parts give way, but never cover each other.
    const parts = await app.run(() =>
      [...document.querySelectorAll('.status .words, .status bdi span')]
        .map((part) => part.getBoundingClientRect())
        .map(({ left, right }) => ({ left, right }))
        .sort((a, b) => a.left - b.left)
    )
    for (const [i, { left }] of parts.slice(1).entries()) assert.ok(left > parts[i].right - 0.5, `part ${i}`)
    const picture = readPng(app.bytes('1 ملصق 夏 - 1 layer.png'))
    assert.deepEqual([picture.at(0.2, 0.5), picture.at(0.8, 0.5)], [SUN, NOTHING])
    await app.undo()
    await app.clickText('Reset')
  })

  it('saves one layer, also a hidden one', async () => {
    await app.clickOn(await layer('Notes'), { right: true })
    assert.deepEqual(await app.menu(), ['Save “Notes” as PNG', 'Copy layer', 'Show only this'])
    await app.choose('Save “Notes” as PNG')
    await app.saved('1 ملصق 夏 - Notes.png')
    const picture = readPng(app.bytes('1 ملصق 夏 - Notes.png'))
    assert.deepEqual(picture.at(0.5, 0.5), [0, 0, 0, 255])
    await app.undo()
  })

  it('saves several layers in one picture or in one for each', async () => {
    await app.clickOn(await layer('空'))
    await app.clickOn(await layer('Солнце / "1"'), { ctrl: true })
    await app.clickOn(await layer('空'), { right: true })
    assert.deepEqual(await app.menu(), [
      'Save 2 layers in one PNG',
      'Save as 2 separate PNGs',
      'Copy layers',
      'Show only these'
    ])
    await app.choose('Save 2 layers in one PNG')
    await app.saved('1 ملصق 夏 - 2 layers.png')
    const both = readPng(app.bytes('1 ملصق 夏 - 2 layers.png'))
    assert.deepEqual([both.at(0.2, 0.5), both.at(0.8, 0.5)], [SUN, SKY])
    await app.undo()

    await app.clickOn(await layer('空'), { right: true })
    await app.choose('Save as 2 separate PNGs')
    const [sun, , sky] = await app.saved('2 files')
    assert.deepEqual([sun, sky], ['1 ملصق 夏 - Солнце - 1.png', '1 ملصق 夏 - 空.png'])
    const colours = [sun, sky].map((name) => readPng(app.bytes(name)).at(0.8, 0.5))
    assert.deepEqual(colours, [NOTHING, SKY])
    // Both at once.
    await app.undo()
  })

  it('shows the new file, also if the filter hides it', async () => {
    await app.type('#filter', 'psd')
    await app.waitForText('1 of 2', '.title')
    await app.run(() => document.activeElement.blur())
    await app.key(Key.CONTROL, 's')
    await app.saved('1 ملصق 夏 - copy.png')
    await app.waitForText('1 of 2', '.title')
    await app.clickText('Show', '.status button')
    await app.waitForFile('1 ملصق 夏 - copy.png')
    await app.until(async () => (await rows())[1] === '1 ملصق 夏 - copy.png', 'the file without the dot')
    // Without the file on screen, the one it was made from is there again.
    await app.key(Key.CONTROL, 'z')
    await app.waitForFile('1 ملصق 夏.psd')
    assert.deepEqual(app.files(), app.start)
  })

  it('saves a PNG as JPG, and never takes a name twice', async () => {
    await app.next('2 photo.png')
    for (const name of ['2 photo - copy.jpg', '2 photo - copy (2).jpg']) {
      await app.click('.stage .picture', { right: true })
      await app.choose('Save as JPG')
      await app.saved(`${name}`)
      assert.equal(app.bytes(name).readUInt16BE(0), 0xffd8)
    }
    assert.deepEqual((await rows()).slice(1, 5), [
      '2 photo.png',
      '2 photo - copy (2).jpg *',
      '2 photo - copy.jpg *',
      '3 moving.gif'
    ])
    await app.clickUndo()
    await app.says('Undone: Saved 2 photo - copy (2).jpg')
    await app.key(Key.CONTROL, 'z')
    await app.says('Undone: Saved 2 photo - copy.jpg')
    assert.deepEqual(app.files(), app.start)
  })

  it('saves a file from the list without going to it', async () => {
    const row = (name) =>
      app.run((n) => [...document.querySelectorAll('aside .row')].find((r) => r.innerText.includes(n)), name)
    await app.clickOn(await row('3 moving.gif'), { right: true })
    await app.choose('Save first picture as PNG')
    await app.saved('3 moving - first picture.png')
    const picture = readPng(app.bytes('3 moving - first picture.png'))
    assert.deepEqual(picture.at(0.5, 0.5), [200, 30, 30])
    assert.equal(await app.title(), '2 photo.png')
    await app.undo()

    await app.clickOn(await row('4 フォント.ttf'), { right: true })
    assert.deepEqual(
      await app.menu(),
      ['Bookmark', 'Show in folder', 'Open in its own app'],
      'keys are for the file on screen'
    )
    await app.choose('Bookmark')
    await app.until(() => app.run(() => !!document.querySelector('aside [title=Bookmarked]')), 'the bookmark')
  })

  it('says why something cannot be saved, and leaves nothing behind', async () => {
    const row = await app.run(() =>
      [...document.querySelectorAll('aside .row')].find((r) => r.innerText.includes('5 broken.jpg'))
    )
    await app.clickOn(row, { right: true })
    await app.choose('Save as PNG')
    await app.says('Could not save 5 broken - copy.png')
    assert.deepEqual(app.files(), app.start)
    assert.equal(await app.text('.status .action'), 'Details', 'there is nothing to show')
  })

  it('works in the grid too', async () => {
    await app.key('g')
    await app.until(() => app.has('.tile'), 'the grid')
    const tile = () => app.run(() => document.querySelectorAll('.tile')[5])
    await app.clickOn(await tile(), { right: true })
    await app.choose('Save as PNG')
    await app.saved('6 other - copy.png')
    await app.until(() => app.run(() => !!document.querySelector('.tile .new')), 'the dot')
    await app.undo()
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
    await app.says('Copied')
    assert.equal(size().trim(), '120 90')
  })
})
