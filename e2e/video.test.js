import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { Key, openApp } from './app.js'
import { png } from './samples.js'

const media = (name) => fs.readFileSync(path.join(import.meta.dirname, 'media', name))
const seconds = (app) =>
  app.run(() => {
    const [m, s] = (document.querySelector('.controls span')?.innerText ?? '0:00').split(':')
    return m * 60 + Number(s)
  })

/** A picture of the real screen, because the player draws outside the web page. */
function photograph(name) {
  const folder = path.join(import.meta.dirname, 'screens')
  fs.mkdirSync(folder, { recursive: true })
  const file = path.join(folder, `${name}.png`)
  const script = `
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $picture.Save('${file}')
    $colours = @{}
    for ($x = 0; $x -lt $area.Width; $x += 8) { for ($y = 0; $y -lt $area.Height; $y += 8) {
      $c = $picture.GetPixel($x, $y)
      if ([Math]::Max($c.R, [Math]::Max($c.G, $c.B)) - [Math]::Min($c.R, [Math]::Min($c.G, $c.B)) -gt 150) { $colours["$($c.R -shr 6)$($c.G -shr 6)$($c.B -shr 6)"] = 1 }
    } }
    $colours.Count`
  return Number(execFileSync('powershell', ['-NoProfile', '-Command', script]).toString())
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
    assert.ok(photograph('video') >= 4, 'the colours of the test picture are on the screen')
  })

  it('pauses with the space bar', async () => {
    await app.key(' ')
    await app.until(() => app.has('.controls [title^="Play"]'), 'the pause')
  })

  it('makes room for menus and dialogs', async () => {
    await app.click('[title="Settings"]')
    await app.waitForText('Auto tagging program', 'dialog')
    photograph('dialog')
    await app.key(Key.ESCAPE)
    await app.until(async () => !(await app.has('dialog')), 'the dialog to close')
  })

  it('plays HEVC and ProRes', async () => {
    await app.key(Key.ARROW_RIGHT)
    await app.waitForFile('b phone.mp4')
    await app.waitForText('320 × 180', '.title')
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
    await app.until(() => fs.existsSync(path.join(done, 'a old.avi')), 'the moved video')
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
