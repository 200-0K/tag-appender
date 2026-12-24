import assert from 'node:assert/strict'
import { after, before, describe, it } from 'node:test'
import { By, Key, openApp, same } from './app.js'
import { png } from './samples.js'

describe('a tag list as text', () => {
  let app
  const FIELD = 'dialog textarea'
  const text = () => app.run((f) => document.querySelector(f).value, FIELD)
  /** What the dialog says saving will do. */
  const changes = () => app.text('dialog .changes')
  /** Writes at once, like pasting. */
  const write = (text) =>
    app.run(
      (field, text) => {
        const area = document.querySelector(field)
        area.value = text
        area.dispatchEvent(new Event('input', { bubbles: true }))
      },
      FIELD,
      text
    )
  const open = async () => {
    await app.click('[title="Tag lists"]')
    await app.choose('Edit as text')
    await app.until(() => app.has(FIELD), 'the text')
  }
  const closed = () => app.until(async () => !(await app.has('dialog')), 'the dialog to close')
  const isOff = () => app.run(() => document.querySelector('dialog .primary').disabled)

  const START = 'sea\nпляж\n\n# Light\ndawn\ndusk\n\n# 場所\n海\nمدينة\n'
  const start = { Light: ['dawn', 'dusk'], 場所: ['海', 'مدينة'], Ungrouped: ['sea', 'пляж'] }

  before(async () => {
    app = await openApp({ files: { 'a.png': png(), 'a.txt': 'sea, dawn', 'b.png': png() } })
    await app.waitForFile('a.png')
  })
  after(() => app.close())

  it('takes a pasted list with groups, in any language', async () => {
    await app.click('[title="Tag lists"]')
    await app.choose('Write tags as text')
    await app.until(() => app.has(FIELD), 'the text')
    assert.equal(await text(), '')
    assert.equal(await isOff(), true, 'there is nothing to save yet')
    await write(START)
    await app.waitForText('6 new', 'dialog .changes')
    await app.waitForText('2 new groups', 'dialog .changes')
    await app.clickText('Save', 'dialog button')
    await closed()
    await same(app, start)
    await open()
    assert.equal(await text(), START)
    await app.key(Key.ESCAPE)
    await closed()
  })

  it('shows before saving what is new, gone, moved and twice', async () => {
    await open()
    await write('sea\nпляж\ndawn\n\n# Light\ndusk\nsea\n\n# 場所\nمدينة\nZürich, 서울\n')
    await app.waitForText('is there twice', 'dialog .changes')
    const shown = (await changes())
      .split(/\n+/)
      .map((line) => line.replace(/[\u2066-\u2069]/g, '').trim())
      .filter(Boolean)
    assert.deepEqual(shown, [
      '2 new',
      'Zürich, 서울',
      '1 deleted',
      '海',
      '1 moved',
      'into Ungrouped',
      'sea is there twice. The first one counts.'
    ])
    assert.deepEqual(
      await app.run(() => [...document.querySelectorAll('.tag')].length),
      6,
      'nothing is changed yet'
    )
    await app.key(Key.ESCAPE)
    assert.ok(await app.has(FIELD), 'Escape does not throw away what was written')
    await app.key(Key.CONTROL, Key.ENTER)
    await closed()
    await same(app, {
      Light: ['dusk'],
      場所: ['مدينة', 'Zürich', '서울'],
      Ungrouped: ['sea', 'пляж', 'dawn']
    })
    assert.equal(app.read('a.txt'), 'sea, dawn', 'files keep their tags')
  })

  it('is undone as a whole, also after a restart', async () => {
    await app.close({ keep: true })
    app = await openApp({ home: app.home, args: [] })
    await app.waitForFile('a.png')
    await app.clickUndo()
    await same(app, start)
  })

  it('is written with the keyboard, line by line', async () => {
    await open()
    // Without a click, and at the start of the text.
    await app.driver.actions().sendKeys('first', Key.ENTER, '# new', Key.ENTER).perform()
    assert.equal(await text(), `first\n# new\n${START}`)
    await app.waitForText('1 new group', 'dialog .changes')
    await app.clickText('Cancel', 'dialog button')
    await closed()
    await same(app, start)
  })

  it('brings back a locked tag as a locked one', async () => {
    const lock = await (await app.tagRow('海')).findElement(By.css('.side'))
    await app.clickOn(lock)
    const isLocked = async () => /Unlock/.test(await (await app.tagRow('海')).getAttribute('innerHTML'))
    await app.until(isLocked, 'the lock')
    await open()
    await write(START.replace('海\n', ''))
    await app.clickText('Save', 'dialog button')
    await closed()
    await same(app, { ...start, 場所: ['مدينة'] })
    await app.clickUndo()
    await same(app, start)
    assert.ok(await isLocked())
  })

  it('duplicates a list, which then changes alone', async () => {
    await app.click('[title="Tag lists"]')
    await app.choose('Duplicate')
    await app.waitForText('(2)', 'aside .head')
    await same(app, start)
    await open()
    await write('only this')
    await app.clickText('Save', 'dialog button')
    await closed()
    await same(app, { Ungrouped: ['only this', 'dawn', 'sea'] })
    const name = (await app.text('aside .head')).split('\n')[0].replace(' (2)', '')
    await app.click('[title="Tag lists"]')
    await app.choose(name)
    await same(app, start)
  })
})
