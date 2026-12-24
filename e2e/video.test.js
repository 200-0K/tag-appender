import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { Key, mouse, openApp, photograph } from './app.js'
import { png, readPng } from './samples.js'

const media = (name) => fs.readFileSync(path.join(import.meta.dirname, 'media', name))
const seconds = (app) => app.run(() => Number(document.querySelector('[aria-label="Position"]')?.value ?? 0))

/** How many strong colours the screen has where the video is, or where something else is. */
const colours = async (app, name, selector = '.screen') => {
  const area = await app.run((selector) => {
    const { x, y, width, height } = document.querySelector(selector).getBoundingClientRect()
    return [screenX + x, screenY + y, width, height].map((n) => Math.round(n * devicePixelRatio))
  }, selector)
  return photograph(name, area)
}

/** The players that are running, each with the app it belongs to. */
function players() {
  const script = `Get-CimInstance Win32_Process -Filter "Name='mpv.exe'" | ForEach-Object { $_.CommandLine }`
  const lines = execFileSync('powershell', ['-NoProfile', '-Command', script]).toString()
  return [...lines.matchAll(/pipe\\tag-appender-(\d+)-/g)].map((m) => Number(m[1]))
}

describe('video with the bundled player', { skip: process.platform !== 'win32' }, () => {
  let app
  before(async () => {
    const files = {
      'a old.avi': media('old.avi'),
      'b phone.mp4': media('phone.mp4'),
      'c edit.mov': media('edit.mov')
    }
    app = await openApp({ files: { ...files, 'd broken.mp4': 'nothing', 'e.png': png() } })
  })
  after(() => app.close())

  it('plays formats the web view cannot', async () => {
    await app.waitForFile('a old.avi')
    await app.waitForText('320 × 180', '.title')
    await app.waitForText('0:03', '.controls')
    await app.until(async () => (await seconds(app)) >= 1, 'the video to play')
    assert.ok((await colours(app, 'video')) >= 4, 'the colours of the test picture are on the screen')
  })

  it('pauses with the space bar', async () => {
    await app.key(' ')
    await app.until(() => app.has('.controls [title^="Play"]'), 'the pause')
  })

  it('plays and pauses with a click on the picture', async () => {
    mouse(await app.middle('.screen'), 'click')
    await app.until(() => app.has('.controls [title^="Pause"]'), 'the video to play')
    mouse(await app.middle('.screen'), 'click')
    await app.until(() => app.has('.controls [title^="Play"]'), 'the second click to pause it')
    // The keyboard still belongs to the interface.
    await app.key(' ')
    await app.until(() => app.has('.controls [title^="Pause"]'), 'the space bar to work')
  })

  it('stays behind menus and dialogs', async (t) => {
    // It is a short one.
    await app.key('r')
    await app.until(() => app.has('.loop.on'), 'the loop')
    mouse(await app.middle('.screen'), 'right')
    await app.waitForText('Save this frame as PNG', '.menu')
    await app.until(() => app.has('.area img'), 'a picture of the video')
    assert.ok((await colours(app, 'behind the menu')) >= 4, 'one still sees the video')
    assert.ok((await colours(app, 'menu', '.menu')) < 4, 'it does not cover the menu')
    await app.key(Key.ESCAPE)
    await app.until(async () => !(await app.has('.menu')), 'the menu to close')
    await app.until(() => app.has('.controls [title^="Pause"]'), 'the video to go on')

    const took = await app.driver.executeAsyncScript((done) => {
      const start = performance.now()
      const look = () =>
        document.querySelector('.area img')
          ? done(Math.round(performance.now() - start))
          : requestAnimationFrame(look)
      document.querySelector('[title="Settings"]').click()
      look()
    })
    t.diagnostic(`The picture of the video took ${took} ms.`)
    await app.waitForText('Auto tagging program', 'dialog')
    await app.until(async () => (await colours(app, 'dialog', 'dialog')) < 4, 'the video to make room')
    await app.key(Key.ESCAPE)
    await app.until(async () => !(await app.has('dialog')), 'the dialog to close')
    await app.until(async () => (await colours(app, 'back')) >= 4, 'the video to come back')
    await app.key('r')
  })

  it('saves the picture that was clicked', async () => {
    mouse(await app.middle('.screen'), 'right')
    await app.clickText('Save this frame as PNG\nCtrl+S', '.item')
    await app.waitForText('Saved a old - 0m0', '.toast')
    const [name] = app.files().filter((name) => name.startsWith('a old - '))
    const picture = readPng(fs.readFileSync(path.join(app.root, name)))
    assert.deepEqual([picture.width, picture.height], [320, 180])
    await app.clickText('Undo', '.toast button')
    await app.waitForText('Undone', '.toast')
  })

  it('stands still while one chooses a part of the picture', async () => {
    await app.key(Key.CONTROL, 'e')
    await app.clickText('Picture')
    await app.run(() => {
      const shape = document.getElementById('shape')
      shape.selectedIndex = [...shape.options].findIndex((o) => o.textContent.trim().startsWith('Square'))
      shape.dispatchEvent(new Event('change', { bubbles: true }))
    })
    await app.until(() => app.has('.controls [title^="Play"]'), 'the pause')
    await app.until(() => app.has('.area img'), 'a picture of the video')
    assert.ok((await colours(app, 'crop')) >= 4)
    // What is left out is darker, so the real mouse has to reach the frame.
    const left = () => app.run(() => document.querySelector('[aria-label="Part to export"]').offsetLeft)
    const before = await left()
    mouse(await app.middle('[aria-label="Part to export"]'), [-60, 0])
    await app.until(async () => (await left()) < before - 30, 'the frame to move')
    await app.key(Key.ESCAPE)
    await app.until(async () => !(await app.has('.area img')), 'the video itself')
  })

  it('plays HEVC and ProRes', async () => {
    await app.key(Key.ARROW_RIGHT)
    await app.waitForFile('b phone.mp4')
    // It was filmed upright.
    await app.waitForText('180 × 320', '.title')
    await app.key(Key.ARROW_RIGHT)
    await app.waitForFile('c edit.mov')
    await app.waitForText('160 × 90', '.title')
  })

  it('says so when a video is broken', async () => {
    await app.key(Key.ARROW_RIGHT)
    await app.waitForFile('d broken.mp4')
    await app.waitForText('This file cannot be played', '.stage')
  })

  it('lets go of a video, so that it can be renamed or moved while it plays', async () => {
    await app.click('.row:nth-child(1) button[role=option]')
    await app.waitForFile('a old.avi')
    await app.until(async () => (await app.text('.controls'))?.includes('0:03'), 'the video')
    const done = path.join(app.home, 'done')
    fs.mkdirSync(done)
    await app.moveTo(done)
    await app.waitForFile('a old.avi')
    await app.addTags('x')
    await app.clickTag('x')
    await app.key(Key.ENTER)
    const there = (name) => fs.existsSync(path.join(done, name))
    await app.until(() => there('a old.avi') && there('a old.txt'), 'the moved video and its tags')
    assert.equal(fs.readFileSync(path.join(done, 'a old.txt'), 'utf8'), 'x')
    assert.ok(!app.files().includes('a old.avi'))
  })

  it('ends the player when the app is killed', async () => {
    const [owner, ...others] = players()
    assert.ok(owner && others.length === 0, 'one player is running')
    process.kill(owner)
    await app.until(() => players().length === 0, 'the player to end')
  })
})
