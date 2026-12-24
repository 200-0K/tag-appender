import assert from 'node:assert/strict'
import { after, before, describe, it } from 'node:test'
import { By, Key, openApp } from './app.js'
import { colouredPdf, png, readPng } from './samples.js'

const PANEL = '[aria-label="Export"]'
const COLOURS = [
  [255, 0, 0],
  [0, 255, 0],
  [0, 0, 255],
  [255, 255, 0],
  [0, 255, 255],
  [255, 0, 255],
  [0, 0, 0],
  [255, 255, 255]
]
const note = (area, more = '') =>
  `<< /Type /Annot /Subtype /Square /Rect [${area}] /C [0 0 1] /IC [0 0 1] ${more} >>`
const files = {
  '1 契約書.pdf': colouredPdf(COLOURS),
  '1 契約書.txt': 'договор, 契約',
  // With a note in the middle, as many programs leave them: it does not say that it is also for paper. There is
  // another one on the left that is only for paper.
  '2 عقد.pdf': colouredPdf(
    COLOURS.slice(0, 2),
    `/Rotate 90 /Annots [${note('72 48 144 96')} ${note('0 48 60 96', '/F 36')}]`
  ),
  '3 broken.pdf': '%PDF-1.4 but nothing else',
  '4 photo.png': png(40, 20)
}

describe('pages of documents', () => {
  let app
  before(async () => {
    app = await openApp({ files })
    await app.waitForText('page 1 of 8', '.title')
  })
  after(() => app.close())

  /** Scrolls as far as the page is in the document. All pages have the same height. */
  const goTo = async (page) => {
    await app.run(
      (part) => {
        const view = document.querySelector('.pdf')
        view.scrollTop = part * (view.scrollHeight - view.clientHeight)
      },
      (page - 0.5) / COLOURS.length
    )
    await app.waitForText(`page ${page} of 8`, '.title')
  }
  const page = (number) => app.run((n) => document.querySelector(`[data-page="${n}"]`), number)
  /** The colours of the pages in a file, in their order. */
  const colours = (name) =>
    [
      ...app
        .bytes(name)
        .toString('latin1')
        .matchAll(/([\d.]+) ([\d.]+) ([\d.]+) rg/g)
    ].map((found) => found.slice(1).map((c) => c * 255))
  const chosen = () =>
    app.run(() =>
      [...document.querySelectorAll('[role=checkbox][aria-checked=true]')].map((e) => +e.dataset.page)
    )
  it('says which page is in view, from the first to the last', async () => {
    for (const page of [8, 5, 1]) await goTo(page)
    await app.run(() => document.querySelector('.pdf').scrollTo(0, 1e6))
    await app.waitForText('page 8 of 8', '.title')
  })

  it('saves a page as a picture with a right click', async () => {
    await goTo(2)
    await app.clickOn(await page(2), { right: true })
    assert.deepEqual(await app.menu(), [
      'Save page 2 as PNG Ctrl+S',
      'Save page 2 as PDF',
      'Copy page Ctrl+C',
      'Export… Ctrl+E',
      'Open in its own app O',
      'Show in folder',
      'Bookmark B'
    ])
    await app.choose('Save page 2 as PNG')
    assert.deepEqual(await app.saved('Saved 1 契約書 - page 2.png'), [
      '1 契約書 - page 2.png',
      '1 契約書 - page 2.txt'
    ])
    const picture = readPng(app.bytes('1 契約書 - page 2.png'))
    assert.deepEqual([picture.width, picture.height], [600, 400], '200 pixels for each inch')
    assert.deepEqual(picture.at(0.5, 0.5).slice(0, 3), COLOURS[1])
    assert.equal(app.read('1 契約書 - page 2.txt'), 'договор, 契約')
    assert.equal(await app.title(), '1 契約書.pdf')
    await app.undo()
  })

  it('saves a page as a document of its own, and with the keyboard', async () => {
    await goTo(3)
    await app.clickOn(await page(3), { right: true })
    await app.choose('Save page 3 as PDF')
    await app.saved('Saved 1 契約書 - page 3.pdf')
    assert.deepEqual(colours('1 契約書 - page 3.pdf'), [COLOURS[2]])
    await app.undo()
    await app.key(Key.CONTROL, 's')
    await app.saved('Saved 1 契約書 - page 3.png')
    assert.deepEqual(readPng(app.bytes('1 契約書 - page 3.png')).at(0.5, 0.5).slice(0, 3), COLOURS[2])
    await app.undo()
    await app.key(Key.CONTROL, 'c')
    await app.waitForText('Copied', '.toast')
  })

  it('makes a document of the chosen pages', async () => {
    await app.key(Key.CONTROL, 'e')
    await app.until(() => app.has('[role=checkbox]'), 'the pages')
    assert.deepEqual(await chosen(), [3], 'at first, the one in view')
    assert.equal(await app.newName(), '1 契約書 - page 3')
    await app.clickOn(await page(5), { shift: true })
    assert.equal((await chosen()).at(-1), 5)
    await app.clickText('None', `${PANEL} button`)
    await app.waitForText('Nothing is chosen', PANEL)
    assert.ok(await app.run(() => document.getElementById('export').disabled))
    await app.clickOn(await page(2))
    await app.clickOn(await page(4), { shift: true })
    await app.clickOn(await page(7))
    assert.deepEqual(await chosen(), [2, 3, 4, 7])
    assert.equal(await app.run(() => document.getElementById('pages').value), '2-4, 7')
    await app.clickText('Export PDF')
    assert.deepEqual(await app.saved('Saved 1 契約書 - pages 2-4, 7.pdf'), [
      '1 契約書 - pages 2-4, 7.pdf',
      '1 契約書 - pages 2-4, 7.txt'
    ])
    assert.deepEqual(
      colours('1 契約書 - pages 2-4, 7.pdf'),
      [1, 2, 3, 6].map((i) => COLOURS[i])
    )
    await app.undo()
    // Closing the panel goes back to where one was.
    await app.key(Key.CONTROL, 'e')
    await app.until(async () => !(await app.has(PANEL)), 'the panel to close')
    await app.waitForText('page 3 of 8', '.title')
    await app.until(() => app.run(() => document.querySelector('.pdf').scrollTop > 0), 'the place')
    await app.key(Key.CONTROL, 'e')
    await app.until(() => app.has('[role=checkbox]'), 'the pages')
  })

  it('makes pictures of the chosen pages, which can be typed in other digits too', async () => {
    const field = await app.driver.findElement(By.id('pages'))
    await app.clickOn(field)
    await app.key(process.platform === 'darwin' ? Key.META : Key.CONTROL, 'a')
    await field.sendKeys('٨ ،٢-١', Key.TAB)
    assert.equal(await app.run(() => document.getElementById('pages').value), '1-2, 8')
    await app.clickText('JPG', `${PANEL} button`)
    await app.waitForText('One picture for each page.', PANEL)
    await app.clickText('Export 3 JPG files')
    assert.deepEqual(
      await app.saved('Saved 3 files'),
      [1, 2, 8].flatMap((n) => [`1 契約書 - page ${n}.jpg`, `1 契約書 - page ${n}.txt`])
    )
    assert.deepEqual([...app.bytes('1 契約書 - page 8.jpg').subarray(0, 3)], [0xff, 0xd8, 0xff])
    await app.undo()
  })

  it('takes turned pages as they are seen, and says when a document cannot be read', async () => {
    await app.key(Key.ARROW_RIGHT)
    await app.waitForText('page 1 of 2', '.title')
    await app.clickText('PNG', `${PANEL} button`)
    await app.clickText('Export PNG')
    await app.saved('Saved 2 عقد - page 1.png')
    const picture = readPng(app.bytes('2 عقد - page 1.png'))
    assert.deepEqual([picture.width, picture.height], [400, 600])
    const seen = [0.5, 0.15, 0.85].map((down) => picture.at(0.5, down).slice(0, 3))
    assert.deepEqual(seen, [[0, 0, 255], COLOURS[0], COLOURS[0]], 'only the note that is on screen')
    await app.undo()
    await app.key(Key.ARROW_RIGHT)
    await app.waitForText('This PDF cannot be shown.')
    assert.ok(await app.run(() => document.getElementById('export').disabled))
  })

  it('makes pictures of everything that is selected in the grid, in one step', async () => {
    await app.key('g')
    await app.until(() => app.has('.tile'), 'the grid')
    await app.key(Key.CONTROL, 'a')
    await app.waitForText('3 PDFs, one picture for each page', PANEL)
    await app.waitForText('1 picture', PANEL)
    await app.clickText('Export 4 files')
    const made = await app.saved(
      'Saved 11 of 12 files. Could not save 3 broken - page 1.png: This PDF cannot be shown'
    )
    assert.equal(made.filter((name) => name.endsWith('.png')).length, 10)
    assert.ok(made.includes('2 عقد - page 2.png') && made.includes('4 photo - copy.jpg'))
    await app.undo()
  })
})

describe('many documents', () => {
  let app
  before(async () => {
    const files = Array.from({ length: 200 }, (_, n) => [`${n} 文書.pdf`, colouredPdf(COLOURS)])
    app = await openApp({ files: Object.fromEntries(files) })
    await app.waitForText('page 1 of 8', '.title')
  })
  after(() => app.close())

  it('copies the first page of one in the grid, also while the panel is open', async () => {
    await app.key('g')
    await app.until(() => app.has('.tile'), 'the grid')
    await app.key(Key.CONTROL, 'e')
    await app.waitForText('1 PDF', PANEL)
    await app.key(Key.CONTROL, 'c')
    await app.waitForText('Copied', '.toast')
  })

  it('stops when it is cancelled, also while it counts the pages', async () => {
    await app.key(Key.CONTROL, 'a')
    await app.waitForText('200 PDFs', PANEL)
    await app.clickText('Export 200 files')
    await app.waitForText('Counting pages', 'header')
    await app.clickText('Cancel', 'header button')
    await app.waitForText('Cancelled, nothing was saved', '.toast')
    assert.equal(app.files().length, 200)
  })
})
