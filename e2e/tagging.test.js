import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { By, Key, newHome, openApp } from './app.js'
import { media, png } from './samples.js'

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

  /** How far one is, which a click on the status shows. */
  async function tagged() {
    await app.click('.status .now')
    const text = await app.text('.menu p')
    await app.key(Key.ESCAPE)
    return text.trim()
  }

  it('shows the tags of the file and marks those outside the list', async () => {
    assert.deepEqual(await app.marks(), { dog: 'all', park: 'all', sunny: 'all other' })
    assert.equal(await tagged(), '2 of 8 tagged\n6 left')
  })

  it('a plain click selects only that tag, and nothing when it was selected', async () => {
    await app.clickTag('blurry')
    assert.deepEqual(await app.marks(), { dog: 'gone', park: 'gone', blurry: 'new', sunny: 'gone' })
    assert.equal(await app.text('.foot .sum span'), 'Adds 1 tag, removes 3')
    await app.clickTag('blurry')
    assert.equal(await app.text('.foot .sum span'), 'Removes 3 tags')
    assert.equal(app.read('a.txt'), 'dog,park,sunny', 'nothing is written before pressing Tag')
  })

  it('Reset goes back to the tags in the file, Ctrl+click changes one tag', async () => {
    await app.clickText('Reset')
    assert.equal(await app.has('.foot .sum button'), false, 'there is nothing left to reset')
    assert.deepEqual(await app.marks(), { dog: 'all', park: 'all', sunny: 'all other' })
    await app.clickTag('blurry', { ctrl: true })
    await app.clickTag('park', { ctrl: true })
    assert.deepEqual(await app.marks(), { dog: 'all', park: 'gone', blurry: 'new', sunny: 'all other' })
  })

  it('the checkbox changes one tag and leaves the others alone', async () => {
    const check = async (name) => app.clickOn(await (await app.tagRow(name)).findElement(By.css('.box')))
    await check('cat')
    await check('dog')
    assert.deepEqual(await app.marks(), {
      dog: 'gone',
      park: 'gone',
      blurry: 'new',
      cat: 'new',
      sunny: 'all other'
    })
    await check('cat')
    await check('dog')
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
    assert.equal(await tagged(), '2 of 8 tagged\n6 left')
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
    // Enter goes to the files and keeps the filter, so the next keys are for them.
    await app.driver.findElement({ css: '#filter' }).sendKeys(Key.ENTER)
    await app.waitForFile('c.png')
    await app.key('g')
    await app.until(() => app.run(() => document.querySelectorAll('.tile').length === 1), 'one tile')
    await app.key('g')
    await app.key('f')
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
    await app.click('.row')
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
    await app.says('Saved f - copy.jpg')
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

  it('leaves out what is tagged when the same filter is chosen again', async () => {
    const rows = () => app.run(() => document.querySelectorAll('.row').length)
    const untagged = async () => {
      await app.click('[title="Show only some files"]')
      await app.clickText('Untagged')
      await app.key(Key.ESCAPE)
    }
    await untagged()
    await app.until(async () => (await rows()) === 4, 'the untagged files')
    await app.click('.row')
    await app.clickTag('cat')
    await app.key(Key.ENTER)
    await app.says('Tagged')
    assert.equal(await rows(), 4)
    await untagged()
    await app.until(async () => (await rows()) === 3, 'the others')
    await app.clickUndo()
    await app.click('[title="Show only some files"]')
    await app.clickText('Any')
    await app.key(Key.ESCAPE)
    await app.until(async () => (await rows()) === 8, 'all files')
    await app.clickTag('cat')
    assert.equal((await app.marks()).cat, undefined)
  })

  it('goes to what the filter finds, however fast the next key is', async () => {
    await app.click('.row')
    await app.clickTag('cat')
    await app.run(() => {
      const field = document.querySelector('#filter')
      field.value = 'h.p'
      field.dispatchEvent(new InputEvent('input', { bubbles: true }))
      field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }))
      document.querySelector('#tag').click()
    })
    await app.says('Tagged h.png')
    assert.match(app.read('h.txt'), /cat/)
  })
})

/** Each one is heard before the next one, but none waits for what the one before it does. */
const press = (app, ...keys) =>
  app.run(async (keys) => {
    for (const key of keys) {
      document.body.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }))
      for (let i = 0; i < 50; i++) await null
    }
  }, keys)

describe('keys that come faster than the app can answer', () => {
  let app
  const tagged = () => app.files().filter((name) => name.endsWith('.txt'))
  before(async () => {
    const names = Array.from({ length: 30 }, (_, n) => `${n + 1}.png`)
    app = await openApp({ files: Object.fromEntries(names.map((name) => [name, png()])) })
    await app.waitForFile('1.png')
    await app.addTags('海')
    await app.clickTag('海')
  })
  after(() => app.close())

  it('a file gets its tags, however soon the next one is wanted', async () => {
    for (let n = 1; n <= 10; n += 3) {
      await press(app, 'Enter', 'ArrowRight')
      // One further because it was tagged, and one for the key.
      await app.waitForFile(`${n + 2}.png`)
      assert.ok(tagged().includes(`${n}.txt`), `${n} of ${tagged()}`)
      assert.ok(!tagged().includes(`${n + 1}.txt`), `${n + 1} of ${tagged()}`)
      await app.next(`${n + 3}.png`)
    }
  })

  it('steps before and after it stay apart', async () => {
    await app.waitForFile('13.png')
    await press(app, 'ArrowRight', 'ArrowRight', 'Enter', 'ArrowRight', 'ArrowRight')
    await app.until(() => tagged().length === 5, 'the tags')
    assert.ok(tagged().includes('15.txt'), `${tagged()}`)
    await app.waitForFile('18.png')
  })

  it('also when a file is still being tagged', async () => {
    await press(app, 'Enter', 'Enter', 'ArrowRight', 'Enter', 'ArrowLeft', 'ArrowLeft')
    await app.waitForFile('20.png')
    await app.until(() => tagged().length === 8, 'the tags')
    const wanted = [18, 19, 21].map((n) => `${n}.txt`)
    assert.deepEqual(
      wanted.filter((name) => !tagged().includes(name)),
      [],
      `${tagged()}`
    )
  })
})

it('a question is about the files it was asked for, whichever is on screen by then', async () => {
  const app = await openApp({
    files: { 'cat.gif': png(), 'cat.png': png(), 'cat.txt': 'pet', 'dog.png': png() }
  })
  try {
    await app.waitForFile('cat.gif')
    await app.addTags('pet, funny')
    await app.clickTag('funny', { ctrl: true })
    await press(app, 'Enter', 'ArrowRight', 'ArrowRight')
    await app.waitForText('These files need their own names', 'dialog')
    await app.waitForFile('dog.png')
    await app.key(Key.ENTER)
    await app.until(() => app.read('cat (1).txt') === 'funny,pet', 'the new names')
    await app.until(() => app.read('cat (2).txt') === 'pet', 'the tags of the other file')
    assert.equal(app.read('dog.txt'), null)
  } finally {
    await app.close()
  }
})

// Only Linux has names that are not text.
if (process.platform === 'linux') {
  it('files whose names look the same are told apart', async () => {
    const home = newHome()
    fs.mkdirSync(path.join(home, 'files'))
    const file = (letter, type) =>
      Buffer.concat([Buffer.from(path.join(home, 'files/')), Buffer.from([letter]), Buffer.from(type)])
    for (const letter of [0xfe, 0xff]) {
      fs.writeFileSync(file(letter, '.png'), png())
      fs.writeFileSync(file(letter, '.txt'), 'sea')
    }
    const app = await openApp({ home })
    try {
      await app.says('2 files')
      await app.waitForText('1 of 2', '.position')
      await app.addTags('sea')
      await app.clickTag('sea')
      assert.deepEqual(await app.marks(), { sea: 'gone' })
      await app.key(Key.ARROW_RIGHT)
      await app.waitForText('2 of 2', '.position')
      await app.until(async () => (await app.marks()).sea === 'all', 'the tags of the second file')
    } finally {
      await app.close()
    }
  })
}

describe('only some kinds of files', () => {
  let app
  const rows = () =>
    app.run(() =>
      [...document.querySelectorAll('.row')].map((r) => r.querySelector('.text span').textContent)
    )
  const shows = (names) => app.until(async () => `${await rows()}` === `${names}`, names)
  before(async () => {
    const names = [
      '1 資料.zip',
      '2 фото.png',
      '3 notes.md',
      '4 clip.mp4',
      '5 data.bin',
      '6 音.mp3',
      '7 été.jpg'
    ]
    const files = Object.fromEntries(names.map((name) => [name, 'something']))
    app = await openApp({
      files: { ...files, '2 фото.png': png(), '7 été.jpg': png(), '4 clip.mp4': media('phone.mp4') }
    })
    await app.waitForFile('1 資料.zip')
  })
  after(() => app.close())

  it('shows images and videos after one click, and goes from one to the next', async () => {
    await app.click('[title="Show only some files"]')
    await app.clickText('Images and videos', '.item')
    await shows(['2 фото.png', '4 clip.mp4', '7 été.jpg'])
    await app.key(Key.ESCAPE)
    // The one before is not among them.
    await app.waitForFile('2 фото.png')
    for (const next of ['4 clip.mp4', '7 été.jpg']) await app.next(next)
    await app.key(Key.ARROW_LEFT)
    await app.waitForFile('4 clip.mp4')
  })

  it('takes any kinds together, also in the grid', async () => {
    await app.click('[title="Show only some files"]')
    await app.clickText('Images', '.item')
    await shows(['4 clip.mp4'])
    await app.clickText('Sound', '.item')
    await shows(['4 clip.mp4', '6 音.mp3'])
    await app.key(Key.ESCAPE)
    await app.key('g')
    await app.until(() => app.run(() => document.querySelectorAll('.tile').length === 2), 'two tiles')
    await app.click('[title="Show only some files"]')
    await app.clickText('All files', '.item')
    await app.until(() => app.run(() => document.querySelectorAll('.tile').length === 7), 'all files')
    await app.key(Key.ESCAPE)
    assert.ok(!(await app.has('.filter .icon-button.on')))
  })
})
