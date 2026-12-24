import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { By, Key, openApp } from './app.js'
import { png, readPng, wav } from './samples.js'

const PANEL = '[aria-label="Export"]'
const FRAME = '[aria-label="Part to export"]'
const START = '[aria-label="Start of the part"]'
const END = '[aria-label="End of the part"]'
/** Each second has a colour on the left, and white on the right. Every other second is loud. */
const COLOURS = [
  [192, 32, 32],
  [32, 160, 32],
  [32, 32, 192],
  [192, 192, 32]
]
const colours = fs.readFileSync(path.join(import.meta.dirname, 'media', 'colours.webm'))
const files = {
  '1 夏の歌.webm': colours,
  '1 夏の歌.txt': 'музыка, 歌',
  '2 صوت.wav': wav(4),
  '3 second.webm': colours,
  '4 picture.png': png()
}
const start = Object.keys(files).sort()

/** How long an MP4 or M4A is, in seconds. */
function lengthOf(file) {
  const at = file.indexOf('mvhd') + 4
  const [scale, duration] =
    file[at] === 1 ? [20, Number(file.readBigUInt64BE(at + 24))] : [12, file.readUInt32BE(at + 16)]
  return duration / file.readUInt32BE(at + scale)
}

const hasPlayer = () => {
  if (process.platform === 'win32') return true
  try {
    return execFileSync('mpv', ['--version']).length > 0
  } catch {
    return false
  }
}

describe('parts of video and sound', { skip: !hasPlayer() && 'mpv is not installed' }, () => {
  let app
  before(async () => {
    app = await openApp({ files })
    await app.waitForFile('1 夏の歌.webm')
    await app.waitForText('320 × 180', '.title')
  })
  after(() => app.close())

  const added = () => app.files().filter((name) => !start.includes(name) && !name.endsWith('.txt'))
  const read = (name) => fs.readFileSync(path.join(app.root, name))
  const saved = async (text) => {
    await app.waitForText(text, '.toast')
    return added()
  }
  const undo = async () => {
    await app.clickText('Undo', '.toast button')
    await app.waitForText('Undone', '.toast')
    assert.deepEqual(app.files(), start)
  }
  const name = () => app.run(() => document.querySelector('[aria-label="Name of the new file"]').value)
  const time = () => app.run(() => Number(document.querySelector('[aria-label="Position"]').value))
  const plays = () => app.has('.controls [title^="Pause"]')
  const part = () =>
    app.run(
      (...sides) => sides.map((side) => Number(document.querySelector(side).getAttribute('aria-valuenow'))),
      START,
      END
    )
  const pause = async () => {
    if (await plays()) await app.key(' ')
    await app.until(async () => !(await plays()), 'the pause')
  }
  /** Goes to a time like someone who clicks on the timeline. */
  const goTo = async (seconds) => {
    await app.run((seconds) => {
      const position = document.querySelector('[aria-label="Position"]')
      position.value = seconds
      position.dispatchEvent(new Event('input', { bubbles: true }))
      position.dispatchEvent(new Event('change', { bubbles: true }))
    }, seconds)
    await app.until(async () => Math.abs((await time()) - seconds) < 0.05, `second ${seconds}`)
  }
  const type = async (id, text) => {
    await app.run((id) => document.getElementById(id).select(), id)
    await app.driver.actions().sendKeys(text, Key.ENTER).perform()
    await app.run(() => document.activeElement.blur())
  }
  const near = (actual, expected, by, what) =>
    assert.ok(Math.abs(actual - expected) <= by, `${what}: ${actual} instead of ${expected}`)
  const looksLike = (colour, expected) =>
    expected.forEach((value, i) => near(colour[i], value, 24, `colour ${colour}`))

  it('shows where it is loud', async () => {
    const heights = () =>
      app.run(() =>
        [
          ...document
            .querySelector('.bar path')
            .getAttribute('d')
            .matchAll(/v([\d.]+)/g)
        ].map((m) => Number(m[1]))
      )
    const all = await app.until(async () => {
      const now = await heights()
      return now.at(-3) > 20 && now
    }, 'the waves')
    const at = (seconds) => all[Math.round((seconds / 4.02) * all.length)]
    assert.deepEqual(
      [0.5, 1.5, 2.5, 3.5].map((s) => at(s) > 20),
      [false, true, false, true]
    )
  })

  it('saves the picture one sees with a right click', async () => {
    await pause()
    await goTo(1.5)
    await app.click('.screen', { right: true })
    await app.clickText('Save this frame as PNG\nCtrl+S', '.item')
    assert.deepEqual(await saved('1 夏の歌 - 0m01.5s.png'), ['1 夏の歌 - 0m01.5s.png'])
    const picture = readPng(read('1 夏の歌 - 0m01.5s.png'))
    assert.deepEqual([picture.width, picture.height], [320, 180])
    looksLike(picture.at(0.25, 0.5), COLOURS[1])
    looksLike(picture.at(0.75, 0.5), [255, 255, 255])
    assert.equal(app.read('1 夏の歌 - 0m01.5s.txt'), 'музыка, 歌')
    assert.equal(await app.title(), '1 夏の歌.webm', 'the video stays on the screen')
    await undo()

    // Right after a jump, it is the picture from there.
    await goTo(3.5)
    await app.key(Key.CONTROL, 's')
    await saved('1 夏の歌 - 0m03.5s.png')
    looksLike(readPng(read('1 夏の歌 - 0m03.5s.png')).at(0.25, 0.5), COLOURS[3])
    await undo()
  })

  it('waits while the menu is open', async () => {
    await goTo(0.2)
    await app.key(' ')
    await app.until(plays, 'the video to play')
    await app.click('.screen', { right: true })
    await app.until(async () => !(await plays()), 'the pause')
    await app.key(Key.ESCAPE)
    await app.until(plays, 'the video to go on')
    await pause()
  })

  it('offers nothing that needs the screen for another file', async () => {
    await app.click('.row:nth-child(3) button[role=option]', { right: true })
    await app.waitForText('Export…', '.menu')
    assert.doesNotMatch(await app.text('.menu'), /frame/)
    await app.key(Key.ESCAPE)
  })

  it('has handles for the part in the panel', async () => {
    await app.key(Key.CONTROL, 'e')
    await app.waitForText('Export MP4', PANEL)
    assert.equal(await name(), '1 夏の歌 - copy')
    const [from, to] = await part()
    assert.equal(from, 0)
    near(to, 4.02, 0.05, 'the end')

    const width = await app.run(() => document.querySelector('.bar.choosing').clientWidth)
    const handle = await app.driver.findElement(By.css(START))
    const actions = app.driver.actions()
    const by = Math.round(width / 4)
    await actions.move({ origin: handle }).press().move({ origin: handle, x: by, y: 0 }).release().perform()
    near((await part())[0], 1, 0.05, 'the start')
    await app.until(
      async () => Math.abs((await time()) - (await part())[0]) < 0.05,
      'the picture at the start'
    )
    assert.equal(await name(), '1 夏の歌 - part')

    await app.run((end) => document.querySelector(end).focus(), END)
    await app.key(Key.ARROW_LEFT)
    near((await part())[1], to - 0.1, 0.001, 'the end')
    await app.key(Key.SHIFT, Key.ARROW_LEFT)
    near((await part())[1], to - 1.1, 0.001, 'the end')
    assert.equal(await app.title(), '1 夏の歌.webm', 'the arrow keys do not change the file here')
    await app.run(() => document.activeElement.blur())
  })

  it('understands typed times, and takes back what makes no sense', async () => {
    await type('start', '٠:٠١٫٠')
    await type('end', '0:02.5')
    assert.deepEqual(await part(), [1, 2.5])
    await type('end', 'soon')
    assert.deepEqual(await part(), [1, 2.5])
    assert.equal(await app.run(() => document.getElementById('end').value), '0:02.5')
    await type('end', '0:00.5')
    assert.deepEqual(await part(), [1, 1.05], 'the end stays behind the start')
    // The time one clicked on counts at once, even if the player needs a moment.
    await app.run(() => {
      const position = document.querySelector('[aria-label="Position"]')
      position.value = 2
      for (const type of ['input', 'change']) position.dispatchEvent(new Event(type, { bubbles: true }))
      document.querySelectorAll('.time button')[1].click()
    })
    await app.until(async () => Math.abs((await part())[1] - 2) < 0.05, 'the end')
    near(await time(), 2, 0.05, 'the time')
    await type('end', '2')
  })

  it('plays only the chosen part', async () => {
    await goTo(1.6)
    await app.key(' ')
    await app.waitForText('Plays only the chosen part', '.controls')
    await app.until(async () => !(await plays()), 'the end of the part')
    await app.until(async () => Math.abs((await time()) - 2) < 0.05, 'the end of the part')
    await app.key(' ')
    await app.until(plays, 'the part to start again')
    await app.until(async () => (await time()) < 1.9, 'the start')
    assert.ok((await time()) >= 0.95)
    // Whoever looks for a better end can go on.
    await goTo(3)
    await app.until(async () => (await time()) > 3.2, 'the video to go on behind it')
    await pause()
  })

  it('saves the part as video and as GIF', async () => {
    await app.clickText('Export MP4')
    assert.deepEqual(await saved('1 夏の歌 - part.mp4'), ['1 夏の歌 - part.mp4'])
    near(lengthOf(read('1 夏の歌 - part.mp4')), 1, 0.12, 'the length')
    assert.equal(app.read('1 夏の歌 - part.txt'), 'музыка, 歌')
    await undo()

    await app.clickText('GIF')
    await app.waitForText('Without sound, and larger than MP4.', PANEL)
    await app.run(() => {
      const size = document.getElementById('gif')
      size.value = '320'
      size.dispatchEvent(new Event('change', { bubbles: true }))
    })
    await app.clickText('Export GIF')
    await saved('1 夏の歌 - part.gif')
    const gif = read('1 夏の歌 - part.gif')
    assert.equal(gif.toString('latin1', 0, 6), 'GIF89a')
    assert.deepEqual([gif.readUInt16LE(6), gif.readUInt16LE(8)], [320, 180])
    await undo()
  })

  it('saves its sound', async () => {
    await app.clickText('Sound')
    await app.clickText('WAV')
    await app.clickText('Export WAV')
    await saved('1 夏の歌 - part.wav')
    const sound = read('1 夏の歌 - part.wav')
    const from = sound.indexOf('data') + 8
    near((sound.length - from) / sound.readUInt32LE(28), 1, 0.002, 'the length')
    const loudest = (from, to) => {
      let most = 0
      for (let at = from; at + 1 < to; at += 2) most = Math.max(most, Math.abs(sound.readInt16LE(at)))
      return most
    }
    assert.ok(loudest(from, sound.length) > 10_000, 'the second second is loud')
    await undo()

    for (const [format, start] of [
      ['M4A', /^....ftyp/s],
      ['MP3', /^(ID3|\xff[\xe0-\xff])/]
    ]) {
      await app.clickText(format)
      await app.clickText(`Export ${format}`)
      const file = `1 夏の歌 - part.${format.toLowerCase()}`
      await saved(file)
      assert.match(read(file).toString('latin1', 0, 8), start)
      await undo()
    }
  })

  it('cuts a part out of one picture', async () => {
    await app.clickText('Picture')
    await goTo(2.5)
    await app.waitForText('0:02.5, the picture you see', PANEL)
    await app.run(() => {
      const shape = document.getElementById('shape')
      shape.selectedIndex = [...shape.options].findIndex((o) => o.textContent.trim().startsWith('Square'))
      shape.dispatchEvent(new Event('change', { bubbles: true }))
    })
    await app.until(() => app.has(FRAME), 'the frame')
    const size = () => app.run(() => document.querySelector('#share option').textContent.trim())
    assert.equal(await size(), 'Full, 180 × 180')
    assert.equal(await app.run(() => document.querySelector('.controls button').disabled), true)
    const drag = app.driver.actions()
    const frame = await app.driver.findElement(By.css(FRAME))
    // As far to the left as it goes, where everything has the colour of that second.
    const x = await app.run((frame) => -20 - document.querySelector(frame).offsetLeft, FRAME)
    await drag.move({ origin: frame }).press().move({ origin: frame, x, y: 0 }).release().perform()
    await app.clickText('Export PNG')
    await saved('1 夏の歌 - 0m02.5s')
    const [file] = added()
    const picture = readPng(read(file))
    assert.deepEqual([picture.width, picture.height], [180, 180])
    looksLike(picture.at(0.1, 0.5), COLOURS[2])
    looksLike(picture.at(0.8, 0.5), COLOURS[2])
    looksLike(picture.at(0.95, 0.5), [255, 255, 255])
    await undo()
    await app.key(Key.ESCAPE)
  })

  it('saves a sound with a click', async () => {
    await app.key(Key.ARROW_RIGHT)
    await app.waitForFile('2 صوت.wav')
    await app.click('.screen', { right: true })
    await app.waitForText('Save as M4A', '.menu')
    assert.doesNotMatch(await app.text('.menu'), /Copy/)
    await app.clickText('Save as M4A\nCtrl+S', '.item')
    await saved('2 صوت - copy.m4a')
    near(lengthOf(read('2 صوت - copy.m4a')), 4, 0.12, 'the length')
    await undo()
  })

  it('exports many at once, each in the format for its kind', async () => {
    await app.key('g')
    await app.until(() => app.has('.tile'), 'the grid')
    await app.key(Key.CONTROL, 'a')
    await app.key(Key.CONTROL, 'e')
    await app.waitForText('2 videos', PANEL)
    await app.waitForText('1 sound', PANEL)
    await app.waitForText('1 picture', PANEL)
    await app.clickText('Export 4 files')
    await saved('Saved 4 files')
    // The formats of the last time.
    assert.deepEqual(added(), [
      '1 夏の歌 - copy.gif',
      '2 صوت - copy.mp3',
      '3 second - copy.gif',
      '4 picture - copy.jpg'
    ])
    await undo()
  })
})
