import assert from 'node:assert/strict'
import { after, before, describe, it } from 'node:test'
import { Key, openApp } from './app.js'
import { png } from './samples.js'

describe('tagging one file at a time', () => {
  let app
  before(async () => {
    app = await openApp({
      files: {
        'a.png': png(),
        'a.txt': 'dog,park,sunny',
        'b.png': png(),
        'b.txt': 'cat',
        'c.png': png(),
        'd.png': png(),
        'e.png': png(),
        'f.png': png(),
        'g.png': png(),
        'h.png': png()
      }
    })
    await app.waitForFile('a.png')
    await app.addTags('dog, park, blurry, cat')
  })
  after(() => app.close())

  it('shows the tags of the file and marks those outside the list', async () => {
    assert.deepEqual(await app.marks(), { dog: 'all', park: 'all', sunny: 'all other' })
    assert.match(await app.text('header'), /2 of 8 tagged/)
    assert.match(await app.text('header'), /6 left/)
  })

  it('a plain click selects only that tag, and nothing when it was selected', async () => {
    await app.clickTag('blurry')
    assert.deepEqual(await app.marks(), { dog: 'gone', park: 'gone', blurry: 'new', sunny: 'gone' })
    assert.equal(await app.text('.foot .sum'), 'Adds 1 tag, removes 3')
    await app.clickTag('blurry')
    assert.equal(await app.text('.foot .sum'), 'Removes 3 tags')
    assert.equal(app.read('a.txt'), 'dog,park,sunny', 'nothing is written before pressing Tag')
  })

  it('Reset goes back to the tags in the file, Ctrl+click changes one tag', async () => {
    await app.click('[title^="Back to the tags"]')
    assert.deepEqual(await app.marks(), { dog: 'all', park: 'all', sunny: 'all other' })
    await app.clickTag('blurry', { ctrl: true })
    await app.clickTag('park', { ctrl: true })
    assert.deepEqual(await app.marks(), { dog: 'all', park: 'gone', blurry: 'new', sunny: 'all other' })
  })

  it('Tag writes the tags in order and goes to the next file, with listed tags carried over', async () => {
    await app.click('#tag')
    await app.waitForFile('b.png')
    assert.equal(app.read('a.txt'), 'blurry,dog,sunny')
    assert.deepEqual(await app.marks(), { dog: 'new', blurry: 'new', cat: 'all' })
  })

  it('Enter tags too, also right after clicking a tag', async () => {
    await app.clickTag('park')
    await app.key(Key.ENTER)
    await app.waitForFile('c.png')
    assert.equal(app.read('b.txt'), 'park')
    assert.match(await app.text('header'), /2 of 8 tagged/)
  })

  it('a locked tag stays on for every file, until it is clicked off', async () => {
    const row = await app.tagRow('cat')
    await app.driver.actions().move({ origin: row }).perform()
    await app.run((r) => r.querySelector('.side').click(), row)
    await app.waitForText('Adds 2 tags', '.foot')
    await app.clickTag('blurry')
    assert.deepEqual(await app.marks(), { blurry: 'new', cat: 'new' }, 'a plain click keeps locked tags')
    await app.key(Key.ENTER)
    await app.waitForFile('d.png')
    assert.equal(app.read('c.txt'), 'blurry,cat')
    await app.clickTag('cat', { ctrl: true })
    await app.until(() => app.run(() => !document.querySelector('.locked')), 'the lock to open')
    assert.deepEqual(await app.marks(), { blurry: 'new' })
  })

  it('undo takes back the last change', async () => {
    await app.key(Key.CONTROL, 'z')
    await app.until(() => app.read('c.txt') === null, 'the tag file to go')
    await app.key(Key.CONTROL, 'z')
    await app.until(() => app.read('b.txt') === 'cat', 'the tags of b')
    await app.key(Key.CONTROL, 'z')
    await app.until(() => app.read('a.txt') === 'dog,park,sunny', 'the tags of a')
  })

  it('moves with the arrow keys, five at a time with Ctrl', async () => {
    await app.waitForFile('d.png')
    await app.key(Key.ARROW_LEFT)
    await app.waitForFile('c.png')
    await app.key(Key.CONTROL, Key.ARROW_RIGHT)
    await app.waitForFile('h.png')
    await app.key(Key.CONTROL, Key.ARROW_LEFT)
    await app.waitForFile('c.png')
    await app.click('[aria-label="Previous"]')
    await app.waitForFile('b.png')
  })

  it('bookmarks a file and finds it again', async () => {
    await app.key('b')
    await app.until(() => app.has('.title .icon-button.on[title^="Remove bookmark"]'), 'the bookmark')
    await app.key(Key.CONTROL, Key.ARROW_RIGHT)
    await app.waitForFile('g.png')
    await app.click('[title="Next bookmark"]')
    await app.waitForFile('b.png')
  })

  it('filters by name and state', async () => {
    await app.type('#filter', 'c.p')
    await app.until(() => app.run(() => document.querySelectorAll('.row').length === 1), 'one file')
    await app.driver.findElement({ css: '#filter' }).sendKeys(Key.ESCAPE)
    await app.click('[title="Show only some files"]')
    await app.clickText('Tagged')
    await app.until(() => app.run(() => document.querySelectorAll('.row').length === 2), 'two tagged files')
    await app.clickText('Any')
    await app.until(() => app.run(() => document.querySelectorAll('.row').length === 8), 'all files')
    await app.key(Key.ESCAPE)
  })

  it('goes through all untagged files, one after the other', async () => {
    const rows = () => app.run(() => [...document.querySelectorAll('.row')].map((r) => r.innerText.trim()))
    const some = async (state) => {
      await app.click('[title="Show only some files"]')
      await app.clickText(state)
      await app.key(Key.ESCAPE)
    }
    await some('Untagged')
    await app.until(async () => (await rows()).length === 6, 'the untagged files')
    await app.clickOn(await app.run(() => document.querySelector('.row')))
    await app.waitForFile('c.png')
    // The tags from before are still on, so this one takes them off.
    await app.clickTag('park')
    await app.clickTag('park')
    for (const next of ['d.png', 'e.png', 'f.png']) {
      await app.key(Key.ENTER)
      await app.waitForFile(next)
    }
    assert.deepEqual([app.read('c.txt'), app.read('d.txt'), app.read('e.txt')], ['park', 'park', 'park'])
    assert.equal((await rows()).length, 6, 'those that were just tagged are still there')
    await app.key(Key.CONTROL, 's')
    await app.waitForText('Saved f - copy.jpg', '.toast')
    assert.equal((await rows()).length, 7)
    assert.equal(await app.title(), 'f.png')
    for (const files of [6, 6]) {
      await app.key(Key.CONTROL, 'z')
      await app.until(async () => (await rows()).length === files, 'the list')
    }
    await app.until(() => app.read('e.txt') === null, 'the tag file to go')
    await some('Tagged')
    await app.until(async () => (await rows()).length === 4, 'the tagged files')
    await some('Any')
    await app.until(async () => (await rows()).length === 8, 'all files')
  })
})
