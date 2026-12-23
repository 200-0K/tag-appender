import assert from 'node:assert/strict'
import { after, before, describe, it } from 'node:test'
import { Key, openApp } from './app.js'
import { pdf, png, psd, wav } from './samples.js'

/** The size of the picture on screen, once it is there. */
const picture = (app) =>
  app.until(
    () =>
      app.run(() => {
        const image = document.querySelector('.stage img')
        return image?.complete && image.naturalWidth ? [image.naturalWidth, image.naturalHeight] : null
      }),
    'a picture'
  )

describe('previews', () => {
  let app
  before(async () => {
    app = await openApp({
      files: {
        '1 photo.png': png(200, 100),
        '2 [2024] #50% é.png': png(120, 60),
        '3 design.psd': psd(120, 90),
        '4 paper.pdf': pdf(),
        '5 sound.wav': wav(),
        '6 readme.md': '# Title\nSome text',
        '7 drawing.svg':
          '<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"><rect width="80" height="40"/></svg>',
        '8 broken.png': 'not a picture',
        '9 unknown.xyz': 'data'
      }
    })
    await app.waitForFile('1 photo.png')
  })
  after(() => app.close())

  const next = async (name) => {
    await app.key(Key.ARROW_RIGHT)
    await app.waitForFile(name)
  }

  it('shows a picture with its size', async () => {
    assert.deepEqual(await picture(app), [200, 100])
    await app.waitForText('200 × 100', '.title')
  })

  it('shows a picture whose name has special characters', async () => {
    await next('2 [2024] #50% é.png')
    await app.waitForText('120 × 60', '.title')
  })

  it('shows a Photoshop file', async () => {
    await next('3 design.psd')
    await app.waitForText('120 × 90', '.title')
  })

  it('shows a PDF', async () => {
    await next('4 paper.pdf')
    await app.waitForText('1 page', '.stage')
    const ink = () =>
      app.run(() => {
        const canvas = document.querySelector('.stage canvas')
        const { data } = canvas.getContext('2d').getImageData(0, 0, canvas.width, canvas.height)
        let dark = 0
        for (let i = 0; i < data.length; i += 4) if (data[i + 3] && data[i] < 100) dark++
        return dark
      })
    await app.until(async () => (await ink()) > 100, 'the text on the page')
  })

  it('plays sound', async () => {
    await next('5 sound.wav')
    const playing = () =>
      app.run(() => {
        const media = document.querySelector('.stage video')
        return media
          ? media.duration > 0.9
          : /0:01/.test(document.querySelector('.stage .controls')?.innerText)
      })
    await app.until(playing, 'the length of the sound')
  })

  it('shows text', async () => {
    await next('6 readme.md')
    await app.waitForText('Some text', '.stage')
  })

  it('shows a drawing', async () => {
    await next('7 drawing.svg')
    assert.deepEqual(await picture(app), [80, 40])
  })

  it('says so when a file cannot be shown, and offers to open it', async () => {
    await next('8 broken.png')
    await app.waitForText('This picture cannot be shown.', '.stage')
    await next('9 unknown.xyz')
    await app.waitForText('Open in its own app', '.stage')
  })

  it('makes small pictures for the list', async () => {
    const loaded = () =>
      app.run(() =>
        [...document.querySelectorAll('.row')]
          .slice(0, 3)
          .every((r) => r.querySelector('img')?.naturalWidth > 0)
      )
    await app.until(loaded, 'the small pictures')
  })

  it('enlarges a picture on a click', async () => {
    await app.click('.row:nth-child(1) button[role=option]')
    await app.waitForFile('1 photo.png')
    await picture(app)
    await app.click('.stage .picture')
    await app.until(() => app.has('.stage .picture.actual'), 'the full size')
  })
})
