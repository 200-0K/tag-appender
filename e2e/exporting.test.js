import assert from 'node:assert/strict'
import { after, before, describe, it } from 'node:test'
import { By, Key, openApp } from './app.js'
import { gif, layeredPsd, png, readPng } from './samples.js'

const PANEL = '[aria-label="Export"]'
const FRAME = '[aria-label="Part to export"]'
const QUALITY = '[aria-label="Quality"]'
const SKY = [40, 90, 200]
const SUN = [250, 200, 40]
const poster = layeredPsd(
  80,
  40,
  [
    { name: '空', area: [0, 0, 80, 40], colour: SKY },
    { name: 'Солнце', area: [0, 0, 40, 40], colour: SUN, effect: 'DrSh' }
  ],
  [90, 90, 90]
)
const drawing = (colour) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="20" height="20" fill="${colour}"/></svg>`
const files = {
  '1 夏の海.png': png(400, 200),
  '1 夏の海.txt': '海, море',
  '2 ملصق.psd': poster,
  '3 icon.svg': drawing('#c00'),
  '4 moving.gif': gif(8, 8, [
    [200, 30, 30],
    [30, 30, 200]
  ]),
  '5 フォント.ttf': 'letters',
  '6 broken.jpg': 'not a picture',
  // Only the web view can draw this.
  '7 スタイル.svg': `<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><style>
    :root { --Farbe: rgb(0, 120, 60) } rect { fill: var(--Farbe) }</style><rect x="10" width="30" height="20"/></svg>`
}

describe('exporting', () => {
  let app
  before(async () => {
    app = await openApp({ files })
    await app.waitForFile('1 夏の海.png')
    await app.waitForText('400 × 200', '.title')
  })
  after(() => app.close())

  const saved = async (text) =>
    (await app.saved(text)).filter((name) => name !== 'Exports').map((name) => name.replaceAll('\\', '/'))
  const sizes = () =>
    app.run(() => [...document.querySelectorAll('#share option')].map((o) => o.innerText.trim()))
  const drag = async (selector, x, y) => {
    const element = await app.driver.findElement(By.css(selector))
    const actions = app.driver.actions()
    await actions.move({ origin: element }).press().move({ origin: element, x, y }).release().perform()
  }
  it('takes the place of the tags, and gives it back', async () => {
    await app.click('[title="Export (Ctrl+E)"]')
    await app.waitForText('Export PNG', PANEL)
    assert.equal(await app.has('#tags'), false)
    await app.key(Key.ESCAPE)
    await app.until(() => app.has('#tags'), 'the tags')
    await app.addTags('locked')
    await app.clickTag('locked')
    await app.key(Key.CONTROL, 'e')
    await app.waitForText('A new file, the original stays as it is', PANEL)
    await app.key(Key.CONTROL, 'e')
    await app.until(() => app.has('#tags'), 'the tags')
    assert.equal((await app.marks()).locked, 'new', 'what was selected is still there')
    await app.key(Key.CONTROL, 'e')
    await app.until(() => app.has(PANEL), 'the panel')
    assert.deepEqual(await sizes(), ['Full, 400 × 200', 'Half, 200 × 100', 'Quarter, 100 × 50'])
    assert.equal(await app.newName(), '1 夏の海 - copy')
  })

  it('cuts out what is in the frame, in the chosen size', async () => {
    assert.equal(await app.has(FRAME), false)
    await app.select('shape', 'Square')
    assert.deepEqual(await sizes(), ['Full, 200 × 200', 'Half, 100 × 100', 'Quarter, 50 × 50'])
    assert.equal(await app.newName(), '1 夏の海 - part')
    assert.equal(await app.run(() => document.querySelectorAll('.handle').length), 4)
    await drag('.handle.se', -80, -10)
    assert.equal((await sizes())[0], 'Full, 190 × 190')
    await drag(FRAME, 250, 150)
    const place = () => app.run((f) => ['left', 'top'].map((s) => document.querySelector(f).style[s]), FRAME)
    assert.deepEqual(await place(), ['52.5%', '5%'], 'it ends at the edge of the picture')
    await app.select('share', 'Half')
    await app.clickText('Export PNG')
    assert.deepEqual(await saved('Saved 1 夏の海 - part.png'), ['1 夏の海 - part.png', '1 夏の海 - part.txt'])
    const picture = readPng(app.bytes('1 夏の海 - part.png'))
    assert.deepEqual([picture.width, picture.height, picture.at(0.5, 0.5)], [95, 95, [80, 140, 220]])
    assert.equal(app.read('1 夏の海 - part.txt'), '海, море')
    assert.equal(await app.title(), '1 夏の海.png')
    assert.ok(await app.has(PANEL), 'it stays open')
    await app.undo()
    await app.select('share', 'Full')
  })

  it('has any shape too, and the keyboard moves the frame', async () => {
    await app.select('shape', 'Any shape')
    assert.equal(await app.run(() => document.querySelectorAll('.handle').length), 8)
    assert.equal(await app.newName(), '1 夏の海 - copy', 'the frame is as large as the picture')
    await drag('.handle.w', 100, 0)
    assert.equal((await sizes())[0], 'Full, 300 × 200')
    assert.equal(await app.newName(), '1 夏の海 - part')
    const left = () => app.run((frame) => document.querySelector(frame).style.left, FRAME)
    assert.equal(await left(), '25%')
    await app.key(Key.SHIFT, Key.ARROW_LEFT)
    await app.key(Key.ARROW_LEFT)
    assert.equal(await left(), '22.25%')
    assert.equal(await app.title(), '1 夏の海.png', 'the arrow keys are for the frame now')
    await app.key(Key.ENTER)
    await saved('Saved 1 夏の海 - part.png')
    await app.undo()
    await app.next('2 ملصق.psd')
    await app.until(async () => (await sizes())[0] === 'Full, 80 × 40', 'a frame of its own')
    await app.key(Key.ARROW_LEFT)
    await app.waitForFile('1 夏の海.png')
    await app.until(
      async () => (await sizes())[0] === 'Full, 300 × 200',
      'the frame, which is still the same'
    )
    await app.select('shape', 'Whole picture')
    assert.equal(await app.has(FRAME), false)
  })

  it('keeps the keys working after a click into a list or on the slider', async () => {
    await app.clickText('JPG', `${PANEL} button`)
    await app.click(QUALITY)
    await app.key(Key.ARROW_RIGHT)
    await app.waitForFile('2 ملصق.psd')
    await app.key(Key.ARROW_LEFT)
    await app.waitForFile('1 夏の海.png')
    // With the keyboard, the arrow keys belong to what has the focus, and the others still work.
    await app.key(Key.TAB)
    await app.run((slider) => document.querySelector(slider).focus(), QUALITY)
    const before = await app.text(PANEL)
    await app.key(Key.ARROW_LEFT)
    await app.until(async () => (await app.text(PANEL)) !== before, 'another quality')
    assert.equal(await app.title(), '1 夏の海.png')
    await app.key(Key.ESCAPE)
    await app.until(() => app.has('#tags'), 'the tags')
    await app.key(Key.CONTROL, 'e')
    await app.until(() => app.has(PANEL), 'the panel')
    await app.run((quality) => {
      const slider = document.querySelector(quality)
      slider.value = 90
      slider.dispatchEvent(new Event('input', { bubbles: true }))
    }, QUALITY)
  })

  it('writes other formats, under any name and in a folder of their own', async () => {
    await app.clickText('WebP', `${PANEL} button`)
    await app.select('place', 'Exports')
    assert.equal(await app.newName(), '1 夏の海', 'there, it can have the same name')
    await app.clickText('Export WebP')
    assert.deepEqual(await saved('Saved 1 夏の海.webp in Exports'), [
      'Exports/1 夏の海.txt',
      'Exports/1 夏の海.webp'
    ])
    assert.equal(app.bytes('Exports/1 夏の海.webp').toString('latin1', 8, 12), 'WEBP')
    await app.waitForText('1 of 7', '.title')
    await app.undo()

    const field = await app.driver.findElement(By.css('[aria-label="Name of the new file"]'))
    await app.clickOn(field)
    await app.key(process.platform === 'darwin' ? Key.META : Key.CONTROL, 'a')
    await field.sendKeys('Été / صيف.webp', Key.chord(Key.CONTROL, 's'))
    assert.deepEqual(await saved('Saved Été - صيف.webp in Exports'), [
      'Exports/Été - صيف.txt',
      'Exports/Été - صيف.webp'
    ])
    await app.until(async () => (await app.newName()) === '1 夏の海', 'a name of its own for the next one')
    await app.undo()
    await app.select('place', 'Next')
    await app.clickText('JPG', `${PANEL} button`)
    await app.waitForText('Empty areas turn white in a JPG.', PANEL)
    await app.waitForText('90%', PANEL)
    await app.key(Key.CONTROL, 's')
    assert.deepEqual(await saved('Saved 1 夏の海 - copy.jpg'), ['1 夏の海 - copy.jpg', '1 夏の海 - copy.txt'])
    await app.undo()
    await app.clickText('PNG', `${PANEL} button`)
  })

  it('says whether a Photoshop file is exact', async () => {
    await app.next('2 ملصق.psd')
    await app.waitForText('Photoshop’s own picture, exact.', PANEL)
    await app.click('[aria-label="Hide 空"]')
    await app.waitForText('Not exact: the shadow of “Солнце” is not drawn.', PANEL)
    assert.equal(await app.newName(), '2 ملصق - 1 layer')
    await app.click('[aria-label="Hide Солнце"]')
    await app.waitForText('No layer is shown', PANEL)
    assert.ok(await app.run(() => document.getElementById('export').disabled))
    await app.click('[aria-label="Show 空"]')
    await app.waitForText('Drawn from the layers, same as Photoshop.', PANEL)
    await app.key(Key.ENTER)
    await saved('Saved 2 ملصق - 1 layer.png')
    assert.deepEqual(readPng(app.bytes('2 ملصق - 1 layer.png')).at(0.2, 0.5), [...SKY, 255])
    await app.undo()
    await app.clickText('Reset')
  })

  it('makes drawings larger, and only takes what it can export', async () => {
    await app.next('3 icon.svg')
    await app.until(async () => (await sizes())[1] === '2 times, 80 × 40', 'the sizes')
    await app.select('share', '16 times')
    await app.clickText('Export PNG')
    await saved('Saved 3 icon - copy.png')
    const picture = readPng(app.bytes('3 icon - copy.png'))
    assert.deepEqual(
      [picture.width, picture.at(0.499, 0.5), picture.at(0.501, 0.5)],
      [640, [204, 0, 0, 255], [0, 0, 0, 0]]
    )
    await app.undo()
    await app.select('share', 'As it is')
    await app.next('4 moving.gif')
    await app.waitForText('Only the first picture, without movement.', PANEL)
    await app.next('5 フォント.ttf')
    await app.waitForText('This file cannot be exported.', PANEL)
    assert.ok(await app.run(() => document.getElementById('export').disabled))
  })

  it('exports and copies drawings that only the web view can draw', async () => {
    const GREEN = [0, 120, 60, 255]
    await app.next('6 broken.jpg')
    await app.next('7 スタイル.svg')
    await app.until(async () => (await sizes())[1] === '2 times, 80 × 40', 'the sizes')
    await app.select('share', '8 times')
    await app.clickText('Export PNG')
    await saved('Saved 7 スタイル - copy.png')
    let picture = readPng(app.bytes('7 スタイル - copy.png'))
    assert.deepEqual(
      [picture.width, picture.height, picture.at(0.249, 0.5), picture.at(0.251, 0.5)],
      [320, 160, [0, 0, 0, 0], GREEN]
    )
    await app.undo()
    await app.select('share', 'As it is')
    await app.select('shape', 'Square')
    await app.clickText('Export PNG')
    await saved('Saved 7 スタイル - part.png')
    picture = readPng(app.bytes('7 スタイル - part.png'))
    assert.deepEqual([picture.width, picture.height, picture.at(0, 0)], [20, 20, GREEN.slice(0, 3)])
    await app.undo()
    await app.select('shape', 'Whole picture')
    await app.key(Key.CONTROL, 'c')
    await app.waitForText('Copied', '.toast')
  })

  it('exports many files at once', async () => {
    await app.key('g')
    await app.until(() => app.has('.tile'), 'the grid')
    await app.key(Key.CONTROL, 'a')
    await app.waitForText('6 pictures, 1 from Photoshop', PANEL)
    await app.waitForText('1 other file cannot be exported and is left out.', PANEL)
    await app.select('limit', 'At most 1080')
    await app.clickText('Export 6 files')
    const names = ['1 夏の海', '2 ملصق', '3 icon', '4 moving', '7 スタイル'].map((n) => `${n} - 1080.png`)
    const made = await saved('Saved 5 of 6 files. Could not save 6 broken - 1080.png')
    assert.deepEqual(made, [names[0], '1 夏の海 - 1080.txt', ...names.slice(1)])
    const widths = [names[0], names[2], names[4]].map((name) => readPng(app.bytes(name)).width)
    assert.deepEqual(widths, [400, 40, 40], 'nothing gets larger')
    await app.undo()

    // Faster than the window can show what is selected.
    await app.run(() => {
      const [first, second] = document.querySelectorAll('.tile')
      first.click()
      second.dispatchEvent(new MouseEvent('click', { bubbles: true, ctrlKey: true }))
      second.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 300, clientY: 300 }))
    })
    const menu = () =>
      app.run(() =>
        [...document.querySelectorAll('.menu .item')].map((e) => e.innerText.replace(/\s+/g, ' ').trim())
      )
    await app.until(async () => (await menu())[0]?.startsWith('Export 2 files'), 'the menu for both')
    assert.deepEqual(await menu(), [
      'Export 2 files… Ctrl+E',
      'Open in its own app O',
      'Show in folder',
      'Bookmark B'
    ])
    await app.clickOn(await app.run(() => document.querySelector('.menu .item')))
    await app.waitForText('2 pictures, 1 from Photoshop', PANEL)
    await app.key(Key.ESCAPE)
    await app.until(() => app.has('#tags'), 'the tags')
    await app.key('g')
  })
})
