import assert from 'node:assert/strict'
import { after, before, describe, it } from 'node:test'
import { Key, openApp } from './app.js'
import { gif, pdf, png, psd, wav } from './samples.js'

/** The size of the picture on screen, once it is there. */
const picture = (app, kind = 'img') =>
  app.until(
    () =>
      app.run((kind) => {
        const shown = document.querySelector(`.stage .picture:not([data-quick]) ${kind}`)
        const size = shown && [shown.naturalWidth ?? shown.width, shown.naturalHeight ?? shown.height]
        return size?.[0] ? size : null
      }, kind),
    'a picture'
  )

// Larger than what the app sends at once.
const moving = gif(1600, 1200, [
  [200, 30, 30],
  [30, 160, 30],
  [30, 30, 200]
])

describe('previews', () => {
  let app
  before(async () => {
    app = await openApp({
      files: {
        '1 photo.png': png(200, 100),
        '2 [2024] #50% é.png': png(120, 60),
        '3 design.psd': psd(1200, 900),
        '4 paper.pdf': pdf(),
        '5 sound.wav': wav(),
        '6 readme.md': '# Title\nSome text',
        '7 drawing.svg':
          '<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"><rect width="80" height="40"/></svg>',
        '8 broken.png': 'not a picture',
        '9 unknown.xyz': 'data',
        '91 large.png': png(6000, 4000),
        '92 moving.gif': moving,
        '93 empty.md': ''
      }
    })
    await app.waitForFile('1 photo.png')
  })
  after(() => app.close())

  it('shows a picture with its size', async () => {
    assert.deepEqual(await picture(app), [200, 100])
    await app.waitForText('200 × 100', '.title')
  })

  it('shows a picture whose name has special characters', async () => {
    await app.next('2 [2024] #50% é.png')
    await app.waitForText('120 × 60', '.title')
  })

  it('shows a Photoshop file', async () => {
    await app.next('3 design.psd')
    await app.waitForText('1200 × 900', '.title')
  })

  it('paints a picture again after another one was on screen', async () => {
    const stage = '.stage .picture'
    await app.waitForColour([200, 90, 60], stage)
    await app.next('2 [2024] #50% é.png', Key.ARROW_LEFT)
    await app.waitForColour([80, 140, 220], stage)
    await app.next('3 design.psd')
    await app.waitForColour([200, 90, 60], stage)
  })

  it('shows a PDF', async () => {
    await app.next('4 paper.pdf')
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
    await app.next('5 sound.wav')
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
    await app.next('6 readme.md')
    await app.waitForText('Some text', '.stage')
  })

  it('shows a drawing', async () => {
    await app.next('7 drawing.svg')
    assert.deepEqual(await picture(app), [80, 40])
  })

  it('says so when a file cannot be shown, and offers to open it', async () => {
    await app.next('8 broken.png')
    await app.waitForText('This picture cannot be shown.', '.stage')
    await app.next('9 unknown.xyz')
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

  it('shows a large picture in the size of the screen, and every pixel after a click', async () => {
    await app.next('91 large.png')
    await app.waitForText('6000 × 4000', '.title')
    const [width, height] = await picture(app, 'canvas')
    assert.ok(width < 6000 && height < 4000 && Math.abs(width / height - 1.5) < 0.01, `${width} × ${height}`)
    const colour = await app.run(() => [
      ...document.querySelector('.stage canvas').getContext('2d').getImageData(9, 9, 1, 1).data
    ])
    assert.deepEqual(colour, [80, 140, 220, 255])

    await app.click('.stage .picture')
    // The square under the pointer, which is in the middle of the picture.
    const square = () =>
      app.run(() => {
        const { x, y, width, height } = document.querySelector('.stage').getBoundingClientRect()
        const found = document.elementFromPoint(x + width / 2, y + height / 2)
        if (!found.matches('.parts canvas')) return null
        const box = found.getBoundingClientRect()
        const [left, top] = [x + width / 2 - box.x, y + height / 2 - box.y]
        const pixel = found.getContext('2d').getImageData(left, top, 1, 1).data
        return [found.width, box.width, ...pixel]
      })
    assert.deepEqual(await app.until(square, 'every pixel'), [512, 512, 80, 140, 220, 255])
    const middle = await app.run(() => {
      const { scrollLeft, scrollWidth, clientWidth } = document.querySelector('.stage .picture')
      return (scrollLeft + clientWidth / 2) / scrollWidth
    })
    assert.ok(Math.abs(middle - 0.5) < 0.02, `the clicked spot stays where it is, ${middle}`)
    await app.click('.stage .picture')
    assert.deepEqual(await picture(app, 'canvas'), [width, height])
    assert.equal(await app.run(() => document.querySelectorAll('.stage canvas').length), 1)
  })

  it('has something to show at once when a picture is large', async () => {
    // Its small version is known from the list by now.
    await app.until(
      () =>
        app.run(async () => {
          const path = document.querySelector('.stage .picture').dataset.path
          const base = document.querySelector('.row img').src.split('thumb')[0]
          const answer = await fetch(`${base}quick%2F${encodeURIComponent(path)}?screen=1000,1000`)
          return answer.headers.get('X-Whole') === '6000,4000'
        }),
      'a quick picture'
    )
  })

  it('starts a large animation with its first picture, and then plays all of it', async () => {
    assert.ok(moving.length > 5e6)
    // Writes down what is on screen from the first moment on, and how much of the file arrives.
    await app.run(() => {
      window.seen = []
      const make = URL.createObjectURL
      URL.createObjectURL = (data) => {
        window.size = data.size
        URL.createObjectURL = make
        return make(data)
      }
      const look = () => {
        const shown = document.querySelector('.stage .picture[data-path$="moving.gif"] .fitted > *')
        const now =
          shown?.localName === 'canvas'
            ? `${shown.getContext('2d').getImageData(9, 9, 1, 1).data.slice(0, 3)}`
            : shown?.localName
        if (now && window.seen.at(-1) !== now) window.seen.push(now)
        if (now !== 'img' && window.seen.length < 4) requestAnimationFrame(look)
      }
      look()
    })
    const [red, green, blue] = ['200,30,30', '30,160,30', '30,30,200']
    await app.next('92 moving.gif')
    await app.waitForText('1600 × 1200', '.title')
    if (await app.run(() => 'ImageDecoder' in window)) {
      await app.until(() => app.run(() => window.seen.length === 4), 'the second round')
      assert.deepEqual(await app.run(() => window.seen), [red, green, blue, red])
    } else {
      await app.until(() => app.run(() => window.seen.at(-1) === 'img'), 'the animation')
      assert.deepEqual(await picture(app), [1600, 1200])
      // On a quick machine, the whole file can be there before its first picture is.
      const seen = await app.run(() => window.seen)
      assert.ok(['img', `${red} img`].includes(seen.join(' ')), seen.join(' '))
      assert.equal(await app.run(() => window.size), moving.length, 'the whole file')
    }
  })

  it('says so when a text file is empty', async () => {
    await app.next('93 empty.md')
    await app.waitForText('This file is empty.', '.stage')
  })
})
