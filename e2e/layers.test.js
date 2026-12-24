import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { Key, openApp } from './app.js'
import { layeredPsd, png, psd } from './samples.js'

const PANEL = '[aria-label="Layers"]'
const SKY = [40, 90, 200]
const SUN = [250, 200, 40]
const HILL = [40, 160, 80]
const poster = layeredPsd(
  80,
  40,
  [
    { name: '空', area: [0, 0, 80, 40], colour: SKY },
    [
      'خلفية',
      { name: 'Солнце', area: [0, 0, 40, 20], colour: SUN, effect: 'DrSh' },
      { name: 'Hügel', area: [0, 20, 80, 40], colour: HILL }
    ],
    { name: 'Notes', area: [0, 0, 80, 40], colour: [0, 0, 0], hidden: true }
  ],
  // Unlike the layers, to tell the two apart.
  [90, 90, 90]
)
const large = layeredPsd(6000, 4000, [
  { name: 'Below', area: [0, 0, 6000, 4000], colour: SKY },
  { name: 'Above', area: [0, 0, 3000, 4000], colour: SUN }
])

describe('layers', () => {
  let app
  before(async () => {
    app = await openApp({
      files: {
        '1 poster.psd': poster,
        '2 photo.png': png(),
        '3 flat.psd': psd(),
        '4 large.psd': large,
        '5 صورة 空.psd': poster
      }
    })
    await app.waitForFile('1 poster.psd')
    await app.waitForText('of 4', PANEL)
  })
  after(() => app.close())

  /** The names as they are listed, with a sign for how each one looks. */
  const list = () =>
    app.run(() =>
      [...document.querySelectorAll('.layer')].map((row) => {
        const hidden = row.querySelector('.eye').ariaLabel.startsWith('Show')
        return `${row.querySelector('.ellipsis').textContent}${hidden ? ' -' : ''}${
          !hidden && row.classList.contains('faint') ? ' (-)' : ''
        }`
      })
    )
  /** The colours at these places of the picture, from 0 to 1, or nothing while it is not drawn yet. */
  const colours = (...places) =>
    app.run((places) => {
      const canvas = document.querySelector('.stage .fitted canvas')
      if (!canvas?.width) return null
      return places.map(([x, y]) => [
        ...canvas.getContext('2d').getImageData(x * canvas.width, y * canvas.height, 1, 1).data
      ])
    }, places)
  const TOP_LEFT = [0.2, 0.2]
  const TOP_RIGHT = [0.8, 0.2]
  const BOTTOM = [0.5, 0.8]
  const look = async (wanted) => {
    const matches = (found) => found?.every((c, i) => c.every((v, j) => Math.abs(v - wanted[i][j]) <= 1))
    let found
    await app
      .until(async () => matches((found = await colours(TOP_LEFT, TOP_RIGHT, BOTTOM))), 'the colours', 4000)
      .catch(() => assert.deepEqual(found, wanted))
  }
  const [sky, sun, hill] = [SKY, SUN, HILL].map((c) => [...c, 255])
  const nothing = [0, 0, 0, 0]
  const layer = (name) =>
    app.run(
      (name) =>
        [...document.querySelectorAll('.layer')].find(
          (row) => row.querySelector('.ellipsis').textContent === name
        ),
      name
    )
  const eye = async (name) => (await layer(name)).findElement({ css: '.eye' })
  const row = async (name, options) =>
    app.clickOn(await (await layer(name)).findElement({ css: '.name' }), options)
  const next = async (name, key = Key.ARROW_RIGHT) => {
    await app.key(key)
    await app.waitForFile(name)
  }
  const grey = [90, 90, 90, 255]

  it('lists them from the top to the bottom, and shows the picture that Photoshop made', async () => {
    assert.deepEqual(await list(), ['Notes -', 'خلفية', 'Hügel', 'Солнце', '空'])
    await app.waitForText('3 of 4', PANEL)
    await look([grey, grey, grey])
    assert.equal(await app.has(`${PANEL} .note`), false, 'it is exact')
  })

  it('has a little picture of each layer', async () => {
    const pictures = () =>
      app.run(() =>
        [...document.querySelectorAll('.layer canvas')].map((c) =>
          [...c.getContext('2d').getImageData(1, 1, 1, 1).data].join()
        )
      )
    const wanted = [[0, 0, 0, 255], hill, sun, sky].map(String)
    await app.until(async () => String(await pictures()) === String(wanted), 'the little pictures')
  })

  it('hides and shows a layer, and says what is missing', async () => {
    await app.clickOn(await eye('空'))
    await look([sun, nothing, hill])
    await app.waitForText('2 of 4', PANEL)
    assert.equal(await app.text(`${PANEL} .note`), 'The shadow of “Солнце” is not drawn.')
    await app.clickOn(await eye('空'))
    await look([grey, grey, grey])
    assert.equal(await app.has(`${PANEL} .note`), false, 'back to what Photoshop made')
  })

  it('hides a group with everything in it, and folds it', async () => {
    await app.clickOn(await eye('خلفية'))
    await look([sky, sky, sky])
    assert.deepEqual(await list(), ['Notes -', 'خلفية -', 'Hügel (-)', 'Солнце (-)', '空'])
    await app.click('[aria-label="Close خلفية"]')
    assert.deepEqual(await list(), ['Notes -', 'خلفية -', '空'])
    await app.click('[aria-label="Open خلفية"]')
    await app.clickText('Reset')
    await look([grey, grey, grey])
  })

  it('changes several at once', async () => {
    await row('Солнце')
    await row('空', { ctrl: true })
    await app.waitForText('2 selected', PANEL)
    const outside = () => {
      const panel = document.querySelector('[aria-label=Layers]').getBoundingClientRect()
      const parts = [...document.querySelectorAll('[aria-label=Layers] footer *')]
      return parts.filter((e) => e.getBoundingClientRect().right > panel.right - 8).map((e) => e.outerHTML)
    }
    assert.deepEqual(await app.run(outside), [], 'everything fits')
    await app.clickText('Show only')
    await look([sun, sky, sky])
    await app.run(() => {
      const slider = document.querySelector('[aria-label=Layers] input')
      slider.value = 20
      slider.dispatchEvent(new Event('input', { bubbles: true }))
    })
    await app.waitForText('20%', `${PANEL} footer`)
    // One fifth of the sun on one fifth of the sky.
    const [[r, g, b, a], right] = await app.until(async () => {
      const found = await colours(TOP_LEFT, TOP_RIGHT)
      return found[1][3] === 51 && found
    }, 'the fainter layers')
    assert.deepEqual([...right], [...SKY, 51])
    assert.equal(a, 92)
    ;[r, g, b].forEach((v, i) => assert.ok(v > Math.min(SKY[i], SUN[i]) && v < Math.max(SKY[i], SUN[i])))
    await app.clickText('Hide')
    await look([nothing, nothing, nothing])
    await app.clickText('Reset')
    await look([grey, grey, grey])
  })

  it('changes every eye the mouse is moved over', async () => {
    const [from, over, to] = [await eye('Hügel'), await eye('Солнце'), await eye('空')]
    const actions = app.driver.actions()
    await actions
      .move({ origin: from })
      .press()
      .move({ origin: over })
      .move({ origin: to })
      .release()
      .perform()
    assert.deepEqual(await list(), ['Notes -', 'خلفية', 'Hügel -', 'Солнце -', '空 -'])
    await app.driver.actions().move({ origin: over }).perform()
    assert.deepEqual((await list()).at(-2), 'Солнце -', 'not without the button')
  })

  it('shows only one layer with Alt', async () => {
    const actions = app.driver.actions()
    await actions
      .keyDown(Key.ALT)
      .click(await eye('Hügel'))
      .keyUp(Key.ALT)
      .perform()
    await look([nothing, nothing, hill])
    assert.deepEqual(await list(), ['Notes -', 'خلفية', 'Hügel', 'Солнце -', '空 -'])
  })

  it('keeps what was changed for the time that the app is open, but never in the file', async () => {
    await next('2 photo.png')
    assert.equal(await app.has(PANEL), false)
    assert.equal(await app.has('[title="Layers (Y)"]'), false)
    await next('1 poster.psd', Key.ARROW_LEFT)
    await look([nothing, nothing, hill])
    await app.waitForText('1 of 4', PANEL)
    assert.deepEqual(fs.readFileSync(path.join(app.root, '1 poster.psd')), poster)
    await app.clickText('Reset')
    await look([grey, grey, grey])
  })

  it('can be closed', async () => {
    await app.key('y')
    await app.until(async () => !(await app.has(PANEL)), 'the closed list')
    await app.key('y')
    await app.waitForText('3 of 4', PANEL)
  })

  it('says when a file has no layers', async () => {
    await next('2 photo.png')
    await next('3 flat.psd')
    await app.waitForText('This file has no layers.', PANEL)
  })

  it('shows every pixel of what was changed', async () => {
    await next('4 large.psd')
    await app.waitForText('2 of 2', PANEL)
    await app.clickOn(await eye('Below'))
    await app.until(async () => (await colours([0.9, 0.5]))[0][3] === 0, 'the hidden layer')
    await app.click('.stage .picture')
    const part = () =>
      app.run(() => {
        const [first] = document.querySelectorAll('.stage .parts canvas')
        return first && [first.width, ...first.getContext('2d').getImageData(0, 0, 1, 1).data]
      })
    const found = await app.until(part, 'a part of the picture')
    assert.equal(found[0], 512)
    assert.ok(String(found.slice(1)) === String(sun) || found[4] === 0, String(found))
    await app.click('.stage .picture')
  })

  it('notices that another program changed the file', async () => {
    const file = '5 صورة 空.psd'
    await next(file)
    await app.waitForText('3 of 4', PANEL)
    fs.writeFileSync(path.join(app.root, file), large)
    await app.clickOn(await eye('空'))
    await app.waitForText('2 of 2', PANEL)
    await app.waitForText('These are not the layers of this file.')
  })
})
