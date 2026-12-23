import assert from 'node:assert/strict'
import { after, before, describe, it } from 'node:test'
import { mouse, openApp, photograph } from './app.js'
import { png } from './samples.js'

const files = { 'a.png': png(), 'b.png': png() }

describe('the window', () => {
  it('can be closed while a dialog is open', async () => {
    const app = await openApp({ files })
    try {
      await app.waitForFile('a.png')
      await app.click('[title="Settings"]')
      await app.waitForText('Auto tagging program', 'dialog')
      assert.ok(await app.run(() => document.querySelector('main').inert))
      // The app may be gone before it answers.
      await app.click('.buttons [title="Close"]').catch(() => {})
      const ended = () =>
        app
          .run(() => true)
          .then(
            () => false,
            () => true
          )
      await app.until(ended, 'the app to end')
    } finally {
      await app.close()
    }
  })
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

  it('moves the window', async () => {
    const before = await place()
    mouse(await app.middle('.progress'), [-40, 30])
    await app.until(async () => (await place()).y === before.y + 30, 'the window to move')
    assert.equal((await place()).x, before.x - 40)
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

  it('maximizes with a double click', async () => {
    mouse(await app.middle('.progress'), 'double')
    await app.until(() => app.has('[title="Restore"]'), 'the large window')
  })
})
