import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { Key, openApp } from './app.js'
import { png } from './samples.js'

describe('the history', () => {
  let app
  before(async () => {
    const files = Object.fromEntries('abcdef'.split('').map((n) => [`${n}.png`, png()]))
    app = await openApp({ files })
    await app.waitForFile('a.png')
  })
  after(() => app.close())

  const viewed = (count) => app.waitForText(`${count} file${count === 1 ? '' : 's'} viewed`, 'aside footer')
  const restart = async () => {
    await app.close({ keep: true })
    app = await openApp({ home: app.home, args: [] })
  }
  const check = (name) =>
    app.run((name) => {
      const label = [...document.querySelectorAll('dialog label')].find((l) =>
        l.innerText.trim().startsWith(name)
      )
      label.querySelector('input').click()
      return label.innerText
    }, name)

  it('is still there after a restart', async () => {
    await viewed(1)
    await app.addTags('sea')
    await app.clickTag('sea')
    await app.key(Key.ENTER)
    await app.waitForFile('b.png')
    await app.key(Key.ARROW_RIGHT)
    await app.waitForFile('c.png')
    await app.key('b')
    await viewed(3)
    await restart()
    await app.waitForFile('c.png')
    await viewed(3)
    const seen = await app.run(() =>
      [...document.querySelectorAll('.row.seen')].map((r) => r.innerText.trim())
    )
    assert.deepEqual(seen, ['a.png', 'b.png'])
  })

  it('knows where a moved file came from, even in the folder it was moved to', async () => {
    const done = path.join(app.home, 'done')
    fs.mkdirSync(done)
    await app.moveTo(done)
    await app.waitForFile('c.png')
    await app.clickTag('sea')
    await app.key(Key.ENTER)
    await app.waitForFile('d.png')
    await restart()
    await app.waitForFile('d.png')
    await app.openFolder(done)
    await app.waitForFile('c.png')
    await viewed(1)
    assert.ok(await app.has('.row [title="Bookmarked"]'), 'the bookmark went along')
    // In a small window, it is only an arrow.
    await app.until(() => app.has('.title [title="Undo move"]'), 'the way back')
    await app.click('.title [title="Undo move"]')
    await app.until(() => app.files().includes('c.png'), 'the file to go back')
    await app.until(async () => !(await app.has('[title^="From "]')), 'the mark to go')
    await app.openFolder(path.join(app.home, 'files'))
    await app.waitForFile('a.png')
    await viewed(4)
  })

  it('can be cleared like in a browser', async () => {
    await app.key(Key.CONTROL, Key.SHIFT, Key.DELETE)
    await app.waitForText('4 files will count as not viewed.', 'dialog')
    await app.clickText('Clear', 'dialog .danger')
    await app.until(async () => !(await app.has('dialog')), 'the dialog to close')
    await viewed(0)
    assert.ok(
      await app.run(() => !document.querySelector('[title^="Undo: "]').disabled),
      'changes were not chosen'
    )

    await app.key(Key.CONTROL, Key.SHIFT, Key.DELETE)
    await app.waitForText('3 changes can no longer be undone.', 'dialog')
    assert.match(await app.text('dialog'), /Nothing from this time/)
    assert.match(await check('Undo history'), /3 changes/)
    assert.match(await check('Bookmarks'), /1 bookmark /)
    await app.clickText('Clear', 'dialog .danger')
    await app.until(() => app.has('[title="Nothing to undo"]'), 'the changes to go')
    assert.ok(!(await app.has('.row [title="Bookmarked"]')))
    assert.equal(app.read('a.txt'), 'sea', 'the tags stay')

    await restart()
    await app.waitForFile('a.png')
    await viewed(1)
    assert.ok(await app.has('[title="Nothing to undo"]'))
  })
})
