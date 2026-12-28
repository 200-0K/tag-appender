import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { By, Key, mouse, openApp, photograph } from './app.js'
import { media, png, readPng, wav } from './samples.js'

const seconds = (app) => app.run(() => Number(document.querySelector('[aria-label="Position"]')?.value ?? 0))

/** Takes a picture of the screen, and tells what is seen of the video and of something else. */
async function look(app, name, above) {
  // The corners of a menu are round, and what is behind it is seen there.
  const area = (selector) => {
    const { x, y, width, height } = document.querySelector(selector).getBoundingClientRect()
    return [screenX + x + 12, screenY + y + 12, width - 24, height - 24].map((n) =>
      Math.round(n * devicePixelRatio)
    )
  }
  const areas = [await app.run(area, '.screen')]
  if (above) areas.push(await app.run(area, above))
  const [video, other] = photograph(name, ...areas)
  return { video, other }
}

/** The test picture has more strong colours than anything in the interface. */
const isSeen = ({ colours }) => colours >= 4

/** The players that are running, each with the app it belongs to. */
function players() {
  const script = `Get-CimInstance Win32_Process -Filter "Name='mpv.exe'" | ForEach-Object { $_.CommandLine }`
  const lines = execFileSync('powershell', ['-NoProfile', '-Command', script]).toString()
  return [...lines.matchAll(/pipe\\tag-appender-(\d+)-/g)].map((m) => Number(m[1]))
}

/** Back to the start, where it goes on as it was. After its end, it plays again. */
const rewind = (app) =>
  app.run(() => {
    const position = document.querySelector('[aria-label="Position"]')
    position.value = 0
    for (const type of ['input', 'change']) position.dispatchEvent(new Event(type, { bubbles: true }))
  })

describe('video with the bundled player', { skip: process.platform !== 'win32' }, () => {
  let app
  before(async () => {
    const files = {
      'a old.avi': media('old.avi'),
      'b phone.mp4': media('phone.mp4'),
      'c edit.mov': media('edit.mov')
    }
    app = await openApp({ files: { ...files, 'd broken.mp4': 'nothing', 'e.png': png(), 'f 音.wav': wav() } })
  })
  after(() => app.close())

  it('plays formats the web view cannot', async () => {
    await app.waitForFile('a old.avi')
    await app.waitForText('320 × 180', '.title')
    await app.waitForText('0:03', '.controls')
    await app.until(async () => (await seconds(app)) >= 1, 'the video to play')
    assert.ok(isSeen((await look(app, 'video')).video), 'the colours of the test picture are on the screen')
  })

  it('pauses with the space bar', async () => {
    // It is a short one, and may have ended by now. Then the space bar would play it again.
    await rewind(app)
    await app.until(async () => (await seconds(app)) < 1, 'the start')
    await app.until(() => app.has('.controls [title^="Pause"]'), 'the video to play')
    await app.key(' ')
    await app.until(() => app.has('.controls [title^="Play"]'), 'the pause')
    assert.ok((await seconds(app)) < 2.5, 'it is not the end')
  })

  it('stays paused, also when it was still telling where it is', async () => {
    await rewind(app)
    const wrong = await app.run(async () => {
      const wait = (ms) => new Promise((done) => setTimeout(done, ms))
      const press = () =>
        document.body.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true }))
      const isPaused = () => !!document.querySelector('.controls [title^="Play"]')
      const wrong = []
      for (let round = 0; round < 30; round++) {
        press()
        await wait(25 + round)
        if (isPaused()) wrong.push(`round ${round}: it did not play`)
        press()
        for (let look = 0; look < 6; look++) {
          await wait(15)
          if (!isPaused()) wrong.push(`round ${round}: it plays again`)
        }
      }
      return wrong
    })
    assert.deepEqual(wrong, [])
    const at = await seconds(app)
    await new Promise((done) => setTimeout(done, 300))
    assert.equal(await seconds(app), at)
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

  async function fromMenu(button, item) {
    await app.click(`[title="${button}"]`)
    await app.choose(item)
  }

  /** All that can open above a video, with what opens it. */
  const above = [
    ['the menu of the file', '.menu', () => app.click('.area', { right: true })],
    ['the tag lists', '.menu', () => app.click('[title="Tag lists"]')],
    ['the workspaces', '.menu', () => app.click('[title="Workspace and folder"]')],
    ['the menu of a tag', '.menu', async () => app.clickOn(await app.tagRow('海'), { right: true })],
    ['the menu of a group', '.menu', () => app.click('[title="Rename or delete 日本語"]')],
    ['the settings', 'dialog', () => app.click('[title="Settings"]')],
    ['auto tagging', 'dialog', () => app.click('[title^="Run your own"]', { ctrl: true })],
    ['a new tag list', 'dialog', () => fromMenu('Tag lists', 'New tag list')],
    ['deleting a tag list', 'dialog', () => fromMenu('Tag lists', 'Delete')],
    ['a tag list as text', 'dialog', () => fromMenu('Tag lists', 'Edit as text')],
    [
      'clearing the history',
      'dialog[aria-label="Clear history"]',
      async () => {
        await app.click('[title="Settings"]')
        await app.clickText('Clear', 'dialog .button')
      }
    ]
  ]

  /** Opens each of these, and looks at the screen. */
  async function openAll(state) {
    const problems = []
    for (const [name, what, open] of above) {
      await open()
      await app.until(() => app.has(what), name)
      const { video, other } = await look(app, `${state} - ${name}`, what)
      if (!isSeen(video)) problems.push(`The video is gone behind ${name}.`)
      if (isSeen(other)) problems.push(`The video covers ${name}.`)
      await app.key(Key.ESCAPE)
      await app.until(async () => !(await app.has(what)), `${name} to close`)
    }
    assert.deepEqual(problems, [])
    assert.ok(isSeen((await look(app, `${state} - after all`)).video))
  }

  it('is seen behind every menu and dialog while it plays, and goes on', async () => {
    await app.addTags('海, море')
    await fromMenu('Tag lists', 'New group')
    await app.until(() => app.has('dialog input'), 'the name dialog')
    await app.driver.findElement(By.css('dialog input')).sendKeys('日本語', Key.ENTER)
    await app.waitForText('日本語', '.tags')
    // On a small screen, the settings would lie over all of it otherwise.
    await app.key('l')
    await app.until(async () => !(await app.has('.row')), 'the list to go')
    // It is a short one.
    await app.key('r')
    await app.until(() => app.has('.loop.on'), 'the loop')
    await openAll('playing')
    await app.until(() => app.has('.controls [title^="Pause"]'), 'the video to go on')
    await app.click('[title="Settings"]')
    const [one, two] = [await look(app, 'moving 1', 'dialog'), await look(app, 'moving 2', 'dialog')]
    assert.notEqual(one.video.look, two.video.look, 'it also moves behind a dialog')
    await app.key(Key.ESCAPE)
  })

  it('is seen behind every menu and dialog while it is paused', async () => {
    await app.key(' ')
    await app.until(() => app.has('.controls [title^="Play"]'), 'the pause')
    await openAll('paused')
    assert.ok(await app.has('.controls [title^="Play"]'), 'it is still paused')
  })

  it('is seen behind them at its end, and in the light theme', async () => {
    await app.key('r')
    await app.key(' ')
    await app.until(async () => (await seconds(app)) >= 3, 'the end')
    await app.until(() => app.has('.controls [title^="Play"]'), 'the player to stop')
    await app.click('[title="Settings"]')
    await app.clickText('Light', 'dialog button')
    const { video, other } = await look(app, 'light', 'dialog')
    assert.deepEqual([isSeen(video), isSeen(other)], [true, false])
    await app.clickText('Dark', 'dialog button')
    await app.key(Key.ESCAPE)
    await app.click('[title="Tag lists"]')
    assert.ok(isSeen((await look(app, 'end', '.menu')).video))
    await app.key(Key.ESCAPE)
  })

  it('follows its place when the list or the window changes', async () => {
    await app.driver.manage().window().setRect({ x: 0, y: 0, width: 890, height: 570 })
    await app.until(() => app.run(() => innerWidth < 900), 'the small window')
    assert.ok(isSeen((await look(app, 'small window')).video))
    await app.driver.manage().window().setRect({ x: 0, y: 0, width: 1020, height: 700 })
    await app.until(() => app.run(() => innerWidth > 1000), 'the large window')
    await app.key('l')
    await app.until(() => app.has('.row'), 'the list')
    // This button belongs to the list.
    await app.click('[title="Show only some files"]')
    const { video, other } = await look(app, 'the filter', '.menu')
    assert.deepEqual([isSeen(video), isSeen(other)], [true, false])
    await app.key(Key.ESCAPE)
  })

  it('saves the picture that was clicked', async () => {
    mouse(await app.middle('.screen'), 'right')
    await app.clickText('Save this frame as PNG\nCtrl+S', '.item')
    await app.says('Saved a old - 0m0')
    const [name] = app.files().filter((name) => name.startsWith('a old - '))
    const picture = readPng(app.bytes(name))
    assert.deepEqual([picture.width, picture.height], [320, 180])
    await app.clickUndo()
    await app.says('Undone')
  })

  it('stands still while one chooses a part of the picture', async () => {
    await app.key(Key.CONTROL, 'e')
    await app.clickText('Picture')
    await app.select('shape', 'Square')
    await app.until(() => app.has('.controls [title^="Play"]'), 'the pause')
    assert.ok(isSeen((await look(app, 'crop')).video))
    // What is left out is darker, so the real mouse has to reach the frame.
    const left = () => app.run(() => document.querySelector('[aria-label="Part to export"]').offsetLeft)
    const before = await left()
    mouse(await app.middle('[aria-label="Part to export"]'), [-60, 0])
    await app.until(async () => (await left()) < before - 30, 'the frame to move')
    await app.key(Key.ESCAPE)
    await app.until(async () => !(await app.has('[aria-label="Part to export"]')), 'the frame to go')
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

  it('shows the icon of a sound without a cover', async () => {
    await app.clickText('f 音.wav', '.row')
    await app.waitForFile('f 音.wav')
    await app.until(async () => (await app.text('.controls'))?.includes('of 0:0'), 'the sound')
    const isOnTop = () =>
      app.run(() => {
        const { x, y, width, height } = document.querySelector('.screen').getBoundingClientRect()
        return document.elementFromPoint(x + width / 2, y + height / 2).closest('.mute') !== null
      })
    await app.until(isOnTop, 'the icon')
  })

  it('plays on after the player has crashed, the same video and the next one', async () => {
    await app.clickText('b phone.mp4', '.row')
    await app.waitForText('180 × 320', '.title')
    await app.until(async () => isSeen((await look(app, 'before the crash')).video), 'the video')
    execFileSync('powershell', ['-NoProfile', '-Command', 'Stop-Process -Name mpv -Force'])
    await app.until(() => app.has('.controls [title^="Play"]'), 'the button to play')
    await app.key(' ')
    await app.until(() => app.has('.controls [title^="Pause"]'), 'the video to play again')
    await app.until(async () => isSeen((await look(app, 'played again')).video), 'the same video')
    execFileSync('powershell', ['-NoProfile', '-Command', 'Stop-Process -Name mpv -Force'])
    await app.until(() => app.has('.controls [title^="Play"]'), 'the button to play')
    await app.clickText('c edit.mov', '.row')
    await app.waitForText('160 × 90', '.title')
    await app.until(async () => isSeen((await look(app, 'after the crash')).video), 'the video')
  })

  it('ends the player when the app is killed', async () => {
    const [owner, ...others] = players()
    assert.ok(owner && others.length === 0, 'one player is running')
    process.kill(owner)
    await app.until(() => players().length === 0, 'the player to end')
  })
})
