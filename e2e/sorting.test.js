/** Files can be in another order, and everything else goes on as before in it. */

import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { Key, newHome, openApp, photograph, same } from './app.js'
import { png } from './samples.js'

const windows = process.platform === 'win32'

/** A folder whose files were last changed on these days. */
function dated(home, name, days, content = () => png()) {
  const folder = path.join(home, name)
  for (const [file, day] of Object.entries(days)) {
    const at = path.join(folder, file)
    fs.mkdirSync(path.dirname(at), { recursive: true })
    fs.writeFileSync(at, content(file))
    fs.utimesSync(at, new Date(day), new Date(day))
  }
  return folder
}

/** The names of the files on screen, from the first one on. */
const names = (app) =>
  app.run(() => {
    const all = document.querySelectorAll('.row .text > .ellipsis, .tile .caption > .ellipsis')
    return [...all].map((e) => e.textContent.trim())
  })

const waitForNames = (app, wanted) => same(app, wanted, names)

const BUTTON = '[title^="Sort: "]'
const openMenu = async (app) => {
  await app.click(BUTTON)
  await app.until(() => app.has('.menu'), 'the menu')
}
/** Without a direction, it is the one that comes first. */
async function sort(app, by, direction = '') {
  await openMenu(app)
  await app.choose(by)
  const option = `.menu [role=group] button:${direction ? 'last' : 'first'}-child`
  assert.match(await app.text(option), new RegExp(direction))
  await app.click(option)
  await app.closeMenu()
}
const order = (app) => app.run((s) => document.querySelector(s).title, BUTTON)
const isOn = (app) => app.run((s) => document.querySelector(s).classList.contains('on'), BUTTON)

describe('the order of files', () => {
  let app
  const days = {
    'b.png': '2026-08-14',
    'a10.png': '2026-01-01',
    'a2.png': '2026-12-24',
    '紅葉.png': '2025-11-02',
    'حلوى.png': '2026-12-24T10:00',
    'Bühne.png': '1955-05-05'
  }
  before(async () => {
    const home = newHome()
    dated(home, 'files', days, (name) => (name === 'b.png' ? png(300, 300) : png()))
    app = await openApp({ home })
    await app.waitForFile('a2.png')
  })
  after(() => app.close())

  const ALPHABET = ['a2.png', 'a10.png', 'b.png', 'Bühne.png', 'حلوى.png', '紅葉.png']
  const NEWEST = ['حلوى.png', 'a2.png', 'b.png', 'a10.png', '紅葉.png', 'Bühne.png']

  it('is by name at first, and quiet about it', async () => {
    await waitForNames(app, ALPHABET)
    assert.equal(await order(app), 'Sort: name, A to Z')
    assert.equal(await isOn(app), false)
    assert.equal(await app.status(), '6 files')
  })

  it('can be by date and size, in both directions, and is seen without pointing at anything', async () => {
    await openMenu(app)
    assert.deepEqual(await app.menu(), ['Name', 'Date modified', 'Date created', 'Size'])
    await app.choose('Date modified')
    await waitForNames(app, NEWEST)
    if (windows) photograph('sorting')
    // Whoever is at the beginning goes on with what comes first now.
    await app.waitForFile('حلوى.png')
    assert.equal(await order(app), 'Sort: date modified, newest first')
    assert.equal(await isOn(app), true)
    assert.equal(await app.status(), '6 files, newest first')
    // The menu is still open.
    await app.clickText('Oldest first', '.menu button')
    await waitForNames(app, NEWEST.toReversed())
    await app.waitForFile('Bühne.png')
    await app.choose('Size')
    await app.waitForFile('b.png')
    await waitForNames(app, ['b.png', ...ALPHABET.filter((n) => n !== 'b.png')])
    assert.equal(await app.status(), '6 files, largest first')
    await app.closeMenu()
  })

  it('decides which file is the next one, and where the current one is', async () => {
    await sort(app, 'Date modified')
    await app.waitForFile('حلوى.png')
    await app.next('a2.png')
    await app.next('b.png')
    // It stays, and only its place is another one.
    await sort(app, 'Name', 'Z to A')
    await waitForNames(app, ALPHABET.toReversed())
    assert.equal(await app.title(), 'b.png')
    await app.waitForText('4 of 6', '.title')
    await app.next('a10.png')
    await app.next('紅葉.png', Key.HOME)
    await app.next('a2.png', Key.END)
    assert.equal(await app.status(), '6 files, Z to A')
  })

  it('can be chosen with the keyboard alone', async () => {
    await sort(app, 'Name')
    await waitForNames(app, ALPHABET)
    await openMenu(app)
    for (const key of [Key.DOWN, Key.ENTER]) await app.key(key)
    await waitForNames(app, NEWEST)
    // Past the other two to the directions.
    for (const key of [Key.DOWN, Key.DOWN, Key.DOWN, Key.RIGHT]) await app.key(key)
    await waitForNames(app, NEWEST.toReversed())
    await app.key(Key.LEFT)
    await waitForNames(app, NEWEST)
    await app.closeMenu()
  })

  it('leaves selected files, the start of a range and tags that were switched off as they are', async () => {
    fs.writeFileSync(path.join(app.root, 'b.txt'), 'sea')
    fs.writeFileSync(path.join(app.root, 'a10.txt'), 'sea')
    await sort(app, 'Name')
    await app.openGrid()
    await app.clickText('b.png', '.tile .caption > .ellipsis')
    await app.clickText('a10.png', '.tile .caption > .ellipsis', { ctrl: true })
    await app.waitForText('2 selected')
    await app.clickTag('sea')
    assert.deepEqual(await app.marks(), { sea: 'gone' })
    const selected = () =>
      app.run(() =>
        [...document.querySelectorAll('.tile.selected .caption > .ellipsis')].map((e) => e.innerText)
      )
    await sort(app, 'Date modified')
    await waitForNames(app, NEWEST)
    assert.deepEqual(await selected(), ['b.png', 'a10.png'])
    assert.deepEqual(await app.marks(), { sea: 'gone' })
    // From the one that was clicked last to this one.
    await app.clickText('Bühne.png', '.tile .caption > .ellipsis', { shift: true })
    await app.waitForText('3 selected')
    assert.deepEqual(await selected(), ['a10.png', '紅葉.png', 'Bühne.png'])
    await app.key(Key.ESCAPE)
    await app.key('g')
    for (const name of ['b.txt', 'a10.txt']) fs.rmSync(path.join(app.root, name))
  })

  it('a click counts for the file that was seen there', async () => {
    await sort(app, 'Name')
    await waitForNames(app, ALPHABET)
    await app.run(async () => {
      const { invoke } = window.__TAURI_INTERNALS__
      const order = { by: 'modified', reversed: false }
      const { workspace } = await invoke('boot')
      await invoke('sort', { workspace: workspace.id, order })
      // The interface has not heard of it, and its place already belongs to another one.
      document.querySelectorAll('.row button[role=option]')[4].click()
    })
    await app.waitForFile('حلوى.png')
    await app.key(Key.F5)
    await waitForNames(app, NEWEST)
  })

  it('has room for its button next to a long tag', async () => {
    const tag = 'a very long tag that does not fit anywhere'
    fs.writeFileSync(path.join(app.root, 'b.txt'), tag)
    await app.key(Key.F5)
    await app.says('6 files, newest first')
    await app.clickText('b.png', '.row .ellipsis')
    await app.waitForFile('b.png')
    await app.clickOn(await app.tagRow(tag), { right: true })
    await app.clickText('Show files with this tag')
    await app.until(() => app.has('.chip'), 'the filter for the tag')
    const inside = () =>
      app.run(() => {
        const bar = document.querySelector('.filter').getBoundingClientRect()
        const parts = [...document.querySelectorAll('.filter > *')].map((e) => e.getBoundingClientRect())
        return parts.every(
          (r, i) => r.left >= (parts[i - 1]?.right ?? bar.left) && r.right <= bar.right && r.width > 11
        )
      })
    assert.equal(await inside(), true, 'in the list')
    await app.openGrid()
    assert.equal(await inside(), true, 'in the grid')
    await app.key('g')
    await app.click('.chip')
    await waitForNames(app, NEWEST)
    fs.rmSync(path.join(app.root, 'b.txt'))
  })
})

describe('tagging and moving in another order', () => {
  let app
  const days = { 'a.png': '2026-01-01', 'b.png': '2026-01-02', 'c.png': '2026-01-03', 'd.png': '2026-01-04' }
  before(async () => {
    const home = newHome()
    dated(home, 'files', days)
    app = await openApp({ home })
    await app.waitForFile('a.png')
    await app.addTags('sea')
  })
  after(() => app.close())

  it('files that were just tagged stay in sight, also when only those without tags are shown', async () => {
    await app.click('[title="Show only some files"]')
    await app.clickText('Untagged', '.menu button')
    await app.closeMenu()
    await sort(app, 'Date modified')
    await app.waitForFile('d.png')
    await app.clickTag('sea')
    await app.next('c.png', Key.ENTER)
    assert.equal(app.read('d.txt'), 'sea')
    await app.next('d.png', Key.LEFT)
    await app.next('c.png')
    await sort(app, 'Name')
    await waitForNames(app, ['a.png', 'b.png', 'c.png', 'd.png'])
    assert.equal(await app.title(), 'c.png')
    await app.next('d.png')
    // Until the filter is used again.
    await app.click('[title="Show only some files"]')
    await app.clickText('Tagged', '.menu button')
    await waitForNames(app, ['d.png'])
    await app.clickText('Any', '.menu button')
    await app.closeMenu()
    await app.clickUndo()
    await app.says('Undone')
  })

  it('files that were moved away keep their date, and come last by name', async () => {
    const to = path.join(app.home, '完了')
    fs.mkdirSync(to)
    await app.moveTo(to)
    await app.clickText('b.png', '.row .ellipsis')
    await app.waitForFile('b.png')
    // Without another tag, this is only about moving.
    await app.next('c.png', Key.ENTER)
    await app.says('Moved b.png to 完了')
    await waitForNames(app, ['a.png', 'b.png', 'c.png', 'd.png'])
    await sort(app, 'Date modified')
    await waitForNames(app, ['d.png', 'c.png', 'b.png', 'a.png'])
    await sort(app, 'Name', 'Z to A')
    await waitForNames(app, ['d.png', 'c.png', 'a.png', 'b.png'])
    await sort(app, 'Name')
    await waitForNames(app, ['a.png', 'c.png', 'd.png', 'b.png'])
    assert.equal(await app.title(), 'c.png')
    await sort(app, 'Date modified', 'Oldest first')
    await waitForNames(app, ['a.png', 'b.png', 'c.png', 'd.png'])
    await app.undo()
  })

  it('waits for a long task to end, and says so', async () => {
    fs.writeFileSync(
      path.join(app.home, 'slow.mjs'),
      `import fs from 'node:fs'
      while (process.argv[2].endsWith('b.png') && !fs.existsSync(new URL('go', import.meta.url))) await new Promise((r) => setTimeout(r, 20))`
    )
    await app.openGrid()
    await app.clickText('Select all')
    await app.clickText('Auto tag')
    await app.type('dialog textarea', `"${process.execPath}" "${path.join(app.home, 'slow.mjs')}"`)
    await app.clickText('Save and run')
    await app.waitForText('1 of 4', '.status')
    await sort(app, 'Name')
    fs.writeFileSync(path.join(app.home, 'go'), '')
    await app.says('Wait until the current task is done, or cancel it')
    assert.equal(await order(app), 'Sort: date modified, oldest first')
    await sort(app, 'Name')
    await app.until(async () => (await order(app)) === 'Sort: name, A to Z', 'the order')
    await app.key(Key.ESCAPE)
    await app.key('g')
  })

  it('nothing is tagged by a press that was about another file', async () => {
    await app.key(Key.HOME)
    await app.waitForFile('a.png')
    await app.clickTag('sea')
    await openMenu(app)
    await app.run(() => {
      ;[...document.querySelectorAll('.menu .item')]
        .find((e) => e.innerText.trim() === 'Date modified')
        .click()
      document.querySelector('#tag').click()
    })
    await app.says('Wait until the files are sorted')
    await app.closeMenu()
    await app.waitForFile('d.png')
    assert.deepEqual(app.files(), app.start)
  })
})

describe('an order together with a tag to look for', () => {
  let app
  before(async () => {
    app = await openApp({
      files: { 'a.png': png(), 'a.txt': '海', 'b.png': png(), 'c.png': png(300, 300), 'c.txt': '海' }
    })
    await app.waitForFile('a.png')
    await app.addTags('海')
    await app.clickOn(await app.tagRow('海'), { right: true })
    await app.clickText('Show files with this tag')
    await waitForNames(app, ['a.png', 'c.png'])
  })
  after(() => app.close())

  /** Asks for both at the same moment. Each one has to go through all files. */
  const ask = async (by, text, sortFirst) => {
    await openMenu(app)
    await app.run(
      (by, text, sortFirst) => {
        const sort = () => {
          ;[...document.querySelectorAll('.menu .item')].find((e) => e.innerText.trim() === by).click()
        }
        if (sortFirst) sort()
        const field = document.querySelector('#filter')
        field.value = text
        field.dispatchEvent(new InputEvent('input', { bubbles: true }))
        field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }))
        if (!sortFirst) sort()
      },
      by,
      text,
      sortFirst
    )
    await app.closeMenu()
  }

  it('neither turns the other away', async () => {
    await ask('Size', 'png', true)
    await waitForNames(app, ['c.png', 'a.png'])
    await ask('Name', '', false)
    await waitForNames(app, ['a.png', 'c.png'])
    await ask('Size', 'c', false)
    await waitForNames(app, ['c.png'])
    assert.equal(await order(app), 'Sort: size, largest first')
    assert.equal(await app.text('.chip'), '海')
    assert.deepEqual(await app.run(() => [...document.querySelectorAll('.status .problem')].length), 0)
  })
})

describe('what the order is remembered for', () => {
  it('each workspace has its own, also after a restart', async () => {
    const home = newHome()
    dated(home, 'files', { 'a.png': '2026-01-01', 'b/new.png': '2026-12-24', 'c.png': '2026-06-01' })
    dated(home, 'other', { '1.png': '2026-01-01', '2.png': '2026-01-02' })
    let app = await openApp({ home })
    const enter = async (name) => {
      await app.click('[title="Workspace and folder"]')
      await app.choose(name)
    }
    try {
      await app.waitForFile('a.png')
      await sort(app, 'Date modified')
      await app.waitForFile('c.png')
      // Files from all folders are mixed then, but not if they are sorted by name.
      await app.click('[title="Show only some files"]')
      await app.choose('Include subfolders')
      await app.closeMenu()
      await waitForNames(app, ['new.png', 'c.png', 'a.png'])
      assert.equal(await app.title(), 'c.png', 'the file from last time stays')
      await openMenu(app)
      assert.equal((await app.menu())[0], 'Folder and name')
      await app.closeMenu()

      await app.click('[title="Workspace and folder"]')
      await app.choose('New workspace')
      await app.type('dialog input', 'Other' + Key.ENTER)
      await app.openFolder(path.join(home, 'other'))
      await waitForNames(app, ['1.png', '2.png'])
      assert.equal(await order(app), 'Sort: name, A to Z')
      await sort(app, 'Name', 'Z to A')
      await waitForNames(app, ['2.png', '1.png'])
      await enter('Default')
      await waitForNames(app, ['new.png', 'c.png', 'a.png'])
      assert.equal(await order(app), 'Sort: date modified, newest first')
      await enter('Other')
      await waitForNames(app, ['2.png', '1.png'])
      // A setting of the workspace does not take the order back.
      await app.key(Key.F5)
      await waitForNames(app, ['2.png', '1.png'])
      await app.close({ keep: true })

      app = await openApp({ home, args: [] })
      await waitForNames(app, ['2.png', '1.png'])
      assert.equal(await app.status(), '2 files, Z to A')
      await enter('Default')
      await waitForNames(app, ['new.png', 'c.png', 'a.png'])
      assert.equal(await app.title(), 'c.png')
    } finally {
      await app.close()
    }
  })
})

describe('while a folder is being read', () => {
  const COUNT = 3000
  let app
  before(async () => {
    const home = newHome()
    // The later in the alphabet, the older.
    const day = (n) => new Date(Date.UTC(2025, 0, 1) - n * 86_400_000).toISOString()
    const days = Object.fromEntries(Array.from({ length: COUNT }, (_, n) => [`${n}.jpg`, day(n)]))
    const folder = dated(home, 'many', days, () => '')
    app = await openApp({ home, folder })
    await app.says('3,000 files')
  })
  after(() => app?.close())

  it('the order can change at any moment', async () => {
    await openMenu(app)
    await app.choose('Date modified')
    await app.says('3,000 files, newest first')
    for (const [round, delay] of [0, 1, 4, 10, 20, 40].entries()) {
      const oldest = round % 2 === 0
      await app.run(
        async (oldest, delay) => {
          window.dispatchEvent(new KeyboardEvent('keydown', { key: 'F5', bubbles: true }))
          await new Promise((done) => setTimeout(done, delay))
          document.querySelectorAll('.menu [role=group] button')[oldest ? 1 : 0].click()
        },
        oldest,
        delay
      )
      await app.says(`3,000 files, ${oldest ? 'oldest' : 'newest'} first`)
      const first = oldest ? ['2999.jpg', '2998.jpg'] : ['0.jpg', '1.jpg']
      await same(app, first, async () => (await names(app)).slice(0, 2))
      // It was the first one all the time.
      await app.waitForFile(first[0])
    }
  })
})
