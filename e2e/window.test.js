import assert from 'node:assert/strict'
import { after, before, describe, it } from 'node:test'
import { Key, mouse, openApp, photograph, restore, under } from './app.js'
import { png } from './samples.js'

const files = { 'a.png': png(), 'b.png': png() }

describe('the window', () => {
  it('can be closed while a dialog is open', async () => {
    const app = await openApp({ files })
    try {
      await app.waitForFile('a.png')
      await app.click('[title="Settings"]')
      await app.waitForText('Auto tagging', 'dialog')
      assert.ok(await app.run(() => document.querySelector('main').inert))
      // The app may be gone before it answers.
      await app.click('.window-buttons [title="Close"]').catch(() => {})
      await app.untilEnded()
    } finally {
      await app.close()
    }
  })
})

describe('a menu', () => {
  it('opens with a click on its button, and closes with the next one', async () => {
    const app = await openApp({ files })
    const menu = (open, what) => app.until(async () => (await app.has('.menu')) === open, what)
    try {
      await app.waitForFile('a.png')
      const buttons = ['Workspace and folder', 'Tag lists', 'Show only some files']
      for (const button of buttons.map((title) => `[title="${title}"]`)) {
        for (const open of [true, false, true, false, true]) {
          await app.click(button)
          await menu(open, `${button} to ${open ? 'open' : 'close'} the menu`)
        }
        await app.click('.stage')
        await menu(false, 'the menu to close')
      }
      await app.click('[title="Tag lists"]')
      await menu(true, 'the tag lists')
      await app.click('[title="Show only some files"]')
      await app.waitForText('Only bookmarked', '.menu')
    } finally {
      await app.close()
    }
  })
})

describe('a dialog', () => {
  it('can be typed into at once when it opens from a menu', async () => {
    const app = await openApp({ files })
    const focused = () => app.run(() => document.activeElement.localName)
    try {
      await app.waitForFile('a.png')
      await app.addTags('sea')
      for (const [menu, item, field] of [
        ['Tag lists', 'New group', 'input'],
        ['Tag lists', 'Rename', 'input'],
        ['Tag lists', 'Edit as text', 'textarea'],
        ['Tag lists', 'Delete', 'button'],
        ['Workspace and folder', 'New workspace', 'input']
      ]) {
        await app.click(`[title="${menu}"]`)
        await app.choose(item)
        await app.until(() => app.has('dialog'), item)
        assert.equal(await focused(), field, item)
        await app.key(Key.ESCAPE)
        await app.until(async () => !(await app.has('dialog')), `${item} to close`)
      }
      // After a click into a menu, the keys are for the files again.
      await app.click('[title="Tag lists"]')
      await app.until(() => app.has('.menu'), 'the menu')
      await app.key(Key.ESCAPE)
      await app.key(Key.ARROW_RIGHT)
      await app.waitForFile('b.png')
      assert.equal(await focused(), 'body')
    } finally {
      await app.close()
    }
  })
})

describe('a small window', () => {
  it('has room for everything', async () => {
    const long = 'a very long name that does not fit into the small window, and goes on for a while.png'
    const app = await openApp({ files: { [long]: png(), 'b.md': 'text' } })
    try {
      await app.waitForFile(long)
      await app.driver.manage().window().setRect({ width: 880, height: 560 })
      await app.until(() => app.run(() => innerWidth < 960), 'the small window')
      const outside = () =>
        app.run(() =>
          ['main > *', 'main > * > *', 'header > *', '.title > *', '.stage > *'].flatMap((all) =>
            [...document.querySelectorAll(all)]
              .filter((e) => e.checkVisibility())
              .filter((e) => {
                const [own, around] = [e, e.parentElement].map((e) => e.getBoundingClientRect())
                return (
                  own.left < around.left - 1 || own.right > around.right + 1 || own.bottom > around.bottom + 1
                )
              })
              .map((e) => `${all}: ${e.className || e.localName}`)
          )
        )
      assert.deepEqual(await outside(), [])
      const name = await app.run(() => document.querySelector('.title b').clientWidth)
      assert.ok(name >= 120, `the name has only ${name} pixels`)
      await app.key('g')
      await app.until(() => app.has('.tile'), 'the grid')
      assert.deepEqual(await outside(), [])
    } finally {
      await app.close()
    }
  })
})

/** The free part of the title bar, right beside the status. */
const beside = (app) =>
  app.run(() => {
    const { right, y, height } = document.querySelector('.status').getBoundingClientRect()
    return [(right + 8) * devicePixelRatio, (y + height / 2) * devicePixelRatio]
  })

describe('the title bar with a real mouse', { skip: process.platform !== 'win32' }, () => {
  let app
  before(async () => {
    app = await openApp({ files })
    await app.waitForFile('a.png')
  })
  after(() => app.close())

  const place = () => app.run(() => ({ x: screenX, y: screenY, width: innerWidth, height: innerHeight }))
  const available = () => app.run(() => ({ width: screen.availWidth, height: screen.availHeight }))

  it('starts inside the free part of the screen', async () => {
    const [{ x, y, width, height }, free] = [await place(), await available()]
    assert.ok(x >= 0 && y >= 0 && x + width <= free.width && y + height <= free.height, `${x} ${y} ${width}`)
  })

  /** Where the window goes when it is dragged from a spot by 80 pixels to the left and 60 down. */
  async function dragged(spot) {
    const before = await place()
    mouse(spot, [-80, 60])
    await app.until(async () => (await place()).y !== before.y, 'the window to move')
    const { x, y } = await place()
    assert.equal(await app.has('.menu'), false, 'that was no click')
    return [x - before.x, y - before.y]
  }

  it('moves the window', async () => {
    assert.deepEqual(await dragged(await beside(app)), [-80, 60])
  })

  it('moves the window by the status in its middle', async () => {
    // It starts to move after the first steps, when it is clear that this is no click.
    const [x, y] = await dragged(await app.middle('.status .now'))
    assert.ok(x <= -40 && x >= -80 && y >= 30 && y <= 60, `moved by ${x}, ${y}`)
  })

  it('shows what happened on a click on the status, also after the window was moved by it', async () => {
    mouse(await app.middle('.status .now'), 'click')
    await app.waitForText('0 of 2 tagged', '.menu')
    mouse(await app.middle('.status .now'), 'click')
    await app.until(async () => !(await app.has('.menu')), 'the list to close')
  })

  it('fills the screen but not the taskbar, and goes back', async () => {
    mouse(await app.middle('[title="Maximize"]'), 'click')
    await app.until(() => app.has('[title="Restore"]'), 'the large window')
    const [{ width, height }, free] = [await place(), await available()]
    photograph('maximized')
    assert.deepEqual([width, height], [free.width, free.height])

    mouse(await app.middle('[title="Restore"]'))
    await app.until(() => app.has('.over'), 'the button to light up')
    photograph('layouts')
    mouse(await app.middle('[title="Restore"]'), 'click')
    await app.until(() => app.has('[title="Maximize"]'), 'the small window')
  })

  it('has buttons that are no part of what moves the window', async () => {
    const [button, bar] = [under(await app.middle('[title="Settings"]')), under(await beside(app))]
    assert.notEqual(button, bar)
    for (const title of ['Minimize', 'Close']) {
      assert.equal(under(await app.middle(`[title="${title}"]`)), button, title)
    }
  })

  it('is moved by its title bar only, whatever is scrolled below', async () => {
    const others = () =>
      app.run(() =>
        [...document.querySelectorAll('body *')]
          .filter((e) => getComputedStyle(e).appRegion !== 'none' && !e.closest('header, .window-buttons'))
          .map((e) => e.outerHTML.slice(0, 80))
      )
    assert.ok(await app.run(() => getComputedStyle(document.querySelector('header')).appRegion === 'drag'))
    assert.deepEqual(await others(), [])
    await app.openGrid()
    assert.deepEqual(await others(), [])
    await app.key('g')
    await app.until(() => app.has('.row'), 'the list')
  })

  it('maximizes with a double click, and goes back with one on the status', async () => {
    mouse(await beside(app), 'double')
    await app.until(() => app.has('[title="Restore"]'), 'the large window')
    mouse(await app.middle('.status .now'), 'double')
    await app.until(() => app.has('[title="Maximize"]'), 'the small window')
    assert.equal(await app.has('.menu'), false)
  })

  // The last one, because other windows can be in front afterwards.
  it('minimizes', async () => {
    mouse(await app.middle('[title="Minimize"]'), 'click')
    await app.until(restore, 'the window to go')
  })
})

describe('a click on Close with a real mouse', { skip: process.platform !== 'win32' }, () => {
  for (const active of [true, false]) {
    it(`closes the window while ${active ? 'it' : 'another one'} is active`, async () => {
      const app = await openApp({ files })
      try {
        await app.waitForFile('a.png')
        // An empty part of the taskbar, or of the header.
        const taskbar = () =>
          app.run(() => [8 - screenX, screen.height - 20 - screenY].map((n) => n * devicePixelRatio))
        mouse(active ? await beside(app) : await taskbar(), 'click')
        await app.until(() => app.run((active) => document.hasFocus() === active, active), 'the right window')
        mouse(await app.middle('[title="Close"]'), 'click')
        await app.untilEnded()
      } finally {
        await app.close()
      }
    })
  }
})
