import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { Key, openApp } from './app.js'
import { media, wav } from './samples.js'

describe('playing', () => {
  let app
  before(async () => {
    app = await openApp({ files: { 'a.wav': wav(1), 'b.wav': wav(4), 'c.wav': wav(30) } })
  })
  after(() => app.close())

  /** What the controls show, once there are any. */
  const now = () =>
    app.run(() => {
      const position = document.querySelector('[aria-label="Position"]')
      return (
        position && {
          name: document.querySelector('.title b').textContent,
          time: Number(position.value),
          length: Number(position.max),
          left: Number(position.max) - Number(position.value),
          plays: document.querySelector('.controls button').title.startsWith('Pause')
        }
      )
    })
  const until = (check, what) =>
    app.until(async () => {
      const state = await now()
      return state && check(state) && state
    }, what)
  const open = async (name) => {
    await app.click(`.row:nth-child(${'abc'.indexOf(name) + 1}) button[role=option]`)
    await app.waitForFile(`${name}.wav`)
  }

  it('shows the end when it is over', async () => {
    await until((s) => s.name === 'a.wav' && s.length > 0.9 && s.time > 0, 'the sound to play')
    const end = await until((s) => !s.plays && s.time > 0.5, 'the end')
    assert.equal(end.time, end.length)
    assert.doesNotMatch(await app.text('.title'), /×/, 'a sound has no size')
  })

  it('starts the next file every time, also after one that has ended', async () => {
    for (let i = 0; i < 6; i++) {
      await open('b')
      await until(
        (s) => s.name === 'b.wav' && s.length > 3 && s.time > 0.1 && s.plays,
        'the next file to play'
      )
      await open('a')
      await until((s) => s.name === 'a.wav' && !s.plays && s.left === 0 && s.length < 2, 'the end')
    }
  })

  it('plays again from the start, and stops with a click', async () => {
    await app.click('.screen')
    await until((s) => s.plays && s.time < 0.9, 'the sound to start again')
    await open('c')
    await until((s) => s.name === 'c.wav' && s.time > 0.1, 'the long one')
    await app.click('.screen')
    const { time } = await until((s) => !s.plays, 'the pause')
    await app.key(Key.SHIFT, Key.ARROW_RIGHT)
    await until((s) => Math.abs(s.time - time - 5) < 0.3, '5 seconds more')
    await app.key(Key.SHIFT, Key.ARROW_LEFT)
    const back = await until((s) => Math.abs(s.time - time) < 0.3, '5 seconds less')
    assert.equal(back.name, 'c.wav', 'these keys do not change the file')
    await app.key(' ')
    await until((s) => s.plays, 'the space bar to work')
  })

  it('does what was pressed last, also after a longer pause', async () => {
    const press = (times) =>
      app.run((n) => {
        const space = { key: ' ', code: 'Space', bubbles: true, cancelable: true }
        for (let i = 0; i < n; i++) document.body.dispatchEvent(new KeyboardEvent('keydown', space))
      }, times)
    const later = () => new Promise((done) => setTimeout(done, 800))
    await press(1)
    await until((s) => !s.plays, 'the pause')
    await later()
    await press(2)
    await later()
    assert.equal((await now()).plays, false)
    await press(1)
    await until((s) => s.plays, 'the sound to go on')
  })

  it('starts every video, however fast one goes through them', async () => {
    const colours = media('colours.webm')
    const names = [...Array(9).keys()].map((i) => `v${i + 1}.webm`)
    // Something without a meaning at the end, so that not all of it is loaded at once.
    const nothing = Buffer.alloc(15 << 20)
    nothing.writeBigUInt64BE((1n << 56n) + BigInt(nothing.length - 9), 1)
    nothing[0] = 0xec
    const large = Buffer.concat([colours, nothing])
    names.forEach((name) => fs.writeFileSync(path.join(app.root, name), large))
    await app.key(Key.F5)
    await app.waitForText('of 12', '.title')
    for (let nth = 0; nth < 27; nth++) {
      const name = names[(nth * 4) % 9]
      await app.click(`.row:nth-child(${4 + ((nth * 4) % 9)}) button[role=option]`)
      await until((s) => s.name === name && s.time > 0.05 && s.time < 3, `${name} to play`)
    }
    await open('c')
  })

  it('fits into a small window', async () => {
    const small = app.driver.manage().window()
    const before = await small.getRect()
    for (const width of [880, 1024, 1280]) {
      await small.setRect({ width, height: 560 })
      await app.until(() => app.run((w) => Math.abs(innerWidth - w) < 20, width), `${width} pixels`)
      const [player, room, timeline] = await app.run(() => {
        const box = (selector) => document.querySelector(selector).getBoundingClientRect()
        const inside = [...document.querySelectorAll('.player, .player *')].map(
          (e) => e.getBoundingClientRect().right
        )
        return [Math.max(...inside), box('.stage').right, box('.timeline').width]
      })
      assert.ok(player <= room + 1, `${width}: ${player} of ${room}`)
      assert.ok(timeline > 150, `${width}: a timeline of ${timeline}`)
    }
    await small.setRect(before)
  })

  it('goes on while the file gets a bookmark', async () => {
    const { time } = await until((s) => s.time > 1, 'some time')
    await app.key('b')
    await app.until(() => app.has('.row:nth-child(3) [title="Bookmarked"]'), 'the bookmark')
    await new Promise((done) => setTimeout(done, 300))
    assert.ok((await now()).time > time)
  })

  it('loops and changes the speed, also for the next file', async () => {
    await app.key('r')
    await app.until(() => app.has('.controls [title^="Loop"][aria-pressed=true]'), 'the loop')
    const { time } = await now()
    await until((s) => s.name === 'c.wav' && s.plays && s.time > time + 0.2, 'it to go on meanwhile')
    await app.click('[aria-label^="Speed"]')
    const [button, menu] = await app.run(() =>
      ['[aria-label^="Speed"]', '.menu'].map((s) =>
        document.querySelector(s).getBoundingClientRect().toJSON()
      )
    )
    assert.ok(Math.abs(menu.left - button.left) < 2 && menu.bottom <= button.top, 'the menu is at its button')
    await app.choose('2×')
    await open('b')
    await until((s) => s.name === 'b.wav' && s.plays && s.time > 2, 'the first round')
    for (let i = 0; i < 2; i++) {
      await until((s) => s.plays && s.time < 1.5, 'the start')
      await until((s) => s.plays && s.time > 2, 'the next round')
    }
    await open('c')
    const from = await until((s) => s.name === 'c.wav' && s.time > 0.2, 'the long one')
    await new Promise((done) => setTimeout(done, 1000))
    const passed = (await now()).time - from.time
    assert.ok(passed > 1.5, `${passed} seconds in one`)
    await app.key('r')
    await app.until(() => app.has('.controls [title^="Loop"][aria-pressed=false]'), 'the loop to be off')
  })
})
