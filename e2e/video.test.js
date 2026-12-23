import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { Key, mouse, openApp, photograph } from './app.js'
import { png } from './samples.js'

const media = (name) => fs.readFileSync(path.join(import.meta.dirname, 'media', name))
const seconds = (app) => app.run(() => Number(document.querySelector('[aria-label="Position"]')?.value ?? 0))

/** How many strong colours the screen has where the video is. */
const colours = async (app, name) => {
  const area = await app.run(() => {
    const { x, y, width, height } = document.querySelector('.screen').getBoundingClientRect()
    return [screenX + x, screenY + y, width, height].map((n) => Math.round(n * devicePixelRatio))
  })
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

  it('makes room for menus and dialogs', async () => {
    await app.click('[title="Settings"]')
    await app.waitForText('Auto tagging program', 'dialog')
    await app.until(async () => (await colours(app, 'dialog')) < 4, 'the video to make room')
    await app.key(Key.ESCAPE)
    await app.until(async () => !(await app.has('dialog')), 'the dialog to close')
    await app.until(async () => (await colours(app, 'back')) >= 4, 'the video to come back')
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
