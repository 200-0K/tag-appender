import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { openApp, photograph } from './app.js'
import { japanesePdf, media, png, wav } from './samples.js'

/** For people to look at. Other systems have other fonts. */
const look = (name) => process.platform === 'win32' && photograph(name)

// As a Mac and as Windows write the same name.
const [mac, windows] = ['NFD', 'NFC'].map((form) => 'ガギグ.png'.normalize(form))
const long = {
  japanese: 'とても長い日本語の名前がここに入ります'.repeat(3),
  german: 'Donaudampfschifffahrtsgesellschaftskapitän'.repeat(3)
}

/** Presses a key as a keyboard in another language does. */
const press = (app, key, code, more = {}) =>
  app.run(
    (init) =>
      (document.activeElement ?? document.body).dispatchEvent(
        new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init })
      ),
    { key, code, ...more }
  )

/** Fills a field at once, because the driver cannot type every script. */
const fill = (app, selector, text, send = false) =>
  app.run(
    (selector, text, send) => {
      const field = document.querySelector(selector)
      field.focus()
      field.value = text
      field.dispatchEvent(new Event('input', { bubbles: true }))
      if (send) field.form.requestSubmit()
    },
    selector,
    text,
    send
  )

describe('any language', () => {
  let app
  before(async () => {
    app = await openApp({
      files: {
        '1 請求書.pdf': japanesePdf(),
        '2 字幕.srt': Buffer.from(
          '82a8914f82cd82e082a48e8082f182c582a282e981420a8da193fa82cd82a282a293568b4382c582b782cb81420a',
          'hex'
        ),
        'Café.png': png(),
        'İstanbul.png': png(),
        'Привет.png': png(),
        'صورة.png': png(),
        '한국어 사진.png': png(),
        'ﾊﾝｶｸ ﾃｽﾄ.png': png(),
        '旅行 第１０話.png': png(),
        [mac]: png()
      }
    })
  })
  after(() => app?.close())

  it('shows the text of a Japanese PDF that only names its font', async () => {
    await app.waitForFile('1 請求書.pdf')
    await app.waitForText('1 page', '.stage')
    const ink = () =>
      app.run(() => {
        const canvas = document.querySelector('.stage canvas')
        const { data } = canvas.getContext('2d').getImageData(0, 0, canvas.width, canvas.height)
        return data.some((value, i) => i % 4 === 0 && data[i + 3] && value < 100)
      })
    await app.until(ink, 'the text on the page')
    look('language-pdf')
  })

  it('shows subtitles in an old Japanese encoding', async () => {
    await app.clickText('2 字幕.srt', '.row')
    await app.waitForText('お前はもう死んでいる。\n今日はいい天気ですね。', '.stage')
    look('language-text')
  })

  it('finds files however their names are written', async () => {
    const found = () =>
      app.run(() => [...document.querySelectorAll('.row .ellipsis')].map((e) => e.textContent))
    for (const [text, name] of [
      ['cafe', 'Café.png'],
      ['istanbul', 'İstanbul.png'],
      ['ПРИВЕТ', 'Привет.png'],
      ['صورة', 'صورة.png'],
      ['사진', '한국어 사진.png'],
      ['テスト', 'ﾊﾝｶｸ ﾃｽﾄ.png'],
      ['第10', '旅行 第１０話.png'],
      ['ガギ', mac]
    ]) {
      await fill(app, '#filter', text)
      await app.until(async () => (await found()).join() === name, `only ${name} for ${text}`)
    }
    await fill(app, '#filter', '')
    await app.until(async () => (await found()).length === 10, 'all files')
    await app.run(() => document.activeElement.blur())
  })

  it('takes shortcuts from keyboards with other letters', async () => {
    for (const key of ['п', 'ل', 'γ', 'ㅎ', 'き']) {
      await press(app, key, 'KeyG')
      await app.until(() => app.has('.tile'), `the grid after ${key}`)
      if (key === 'п') look('language-grid')
      await press(app, 'g', 'KeyG')
      await app.until(async () => !(await app.has('.tile')), 'one file again')
    }
  })

  it('separates tags by the commas of every script, and leaves unfinished words alone', async () => {
    await fill(app, '#tags', `猫、犬，قطة، ${windows.slice(0, 3)}`, true)
    const names = () => app.run(() => [...document.querySelectorAll('.tag .name')].map((e) => e.textContent))
    await app.until(async () => (await names()).join() === '猫,犬,قطة,ガギグ', 'four tags')
    await fill(app, '#tags', 'とり')
    await press(app, 'Escape', 'Escape', { isComposing: true })
    assert.equal(await app.run(() => document.querySelector('#tags').value), 'とり')
    await press(app, 'Escape', 'Escape')
    assert.equal(await app.run(() => document.querySelector('#tags').value), '')
    await app.run(() => document.activeElement.blur())
  })

  it('knows a tag that a Mac wrote', async () => {
    fs.writeFileSync(path.join(app.root, mac.replace('png', 'txt')), `${mac.slice(0, -4)},猫`)
    await app.clickText(mac, '.row')
    await app.waitForFile(mac)
    // The file may be open already. Then its tags follow a moment after the click.
    await app.until(async () => Object.keys(await app.marks()).length === 2, 'its tags')
    assert.deepEqual(await app.marks(), { 猫: 'all', ガギグ: 'all' })
  })

  it('moves to a Japanese folder where the name is taken', async () => {
    const to = path.join(app.home, '移動先 フォルダ（写真）')
    fs.mkdirSync(to)
    fs.writeFileSync(path.join(to, '旅行 第１０話.png'), 'other')
    await app.moveTo(to)
    await app.clickText('旅行 第１０話.png', '.row')
    await app.waitForFile('旅行 第１０話.png')
    await app.clickTag('犬')
    await app.click('#tag')
    await app.waitForText('旅行 第１０話 (2).png', 'dialog')
    look('language-move')
    await app.clickText('Continue')
    await app.says('移動先 フォルダ（写真）')
    assert.deepEqual(app.files(to), ['旅行 第１０話 (2).png', '旅行 第１０話 (2).txt', '旅行 第１０話.png'])
    assert.equal(fs.readFileSync(path.join(to, '旅行 第１０話 (2).txt'), 'utf8'), '犬')
  })
})

it('long names stay in their place, also in the smallest window', async () => {
  const app = await openApp({ files: { [`${long.japanese}.png`]: png(), [`${long.german}.png`]: png() } })
  /** Texts that lie over each other or stick out of their menu. */
  const faults = () =>
    app.run(() => {
      const box = (e) => e.getBoundingClientRect()
      const faults = []
      const row = [
        ...document.querySelectorAll(
          'header .where > button, header .status, header .tools button, .buttons button'
        )
      ]
        // The path is out of sight where there is no room for it.
        .filter((e) => box(e).top < box(document.querySelector('header .where')).bottom)
        .map((e) => [e, box(e)])
      for (const [i, [a, left]] of row.entries())
        for (const [b, right] of row.slice(i + 1))
          if (!a.contains(b) && left.right > right.left + 1) faults.push(`${a.className} over ${b.className}`)
      const menu = document.querySelector('.menu')
      if (menu && menu.scrollWidth > menu.clientWidth) faults.push('the menu scrolls sideways')
      return faults
    })
  /** Whether the name of the workspace is cut off, even by a part of a pixel. */
  const cut = () =>
    app.run(() => {
      const name = document.querySelector('header .name b')
      const text = document.createRange()
      text.selectNodeContents(name)
      return text.getBoundingClientRect().width > name.getBoundingClientRect().width + 0.01
    })
  const resize = async (width, height) => {
    await app.driver.manage().window().setRect({ x: 0, y: 0, width, height })
    await app.until(() => app.run((w) => Math.abs(innerWidth - w) < 20, width), `${width} pixels`)
  }
  try {
    await resize(880, 560)
    assert.equal(await cut(), false, 'a short name is there in full')
    await app.click('[title="Workspace and folder"]')
    await app.clickText('Rename Default', '.menu .item')
    await fill(app, 'dialog input', long.german, true)
    await app.waitForText(long.german, 'header')
    for (const [width, height] of [
      [1200, 760],
      [880, 560]
    ]) {
      await resize(width, height)
      assert.deepEqual(await faults(), [])
      await app.click('[title="Workspace and folder"]')
      await app.until(() => app.has('.menu'), 'the menu')
      assert.deepEqual(await faults(), [])
      await app.click('[title="Workspace and folder"]')
    }
  } finally {
    await app.close()
  }
})

it('works with files so deep in folders that Windows needs a special path for them', async () => {
  const app = await openApp({ files: { 'x.png': png() } })
  const deep = path.join(
    app.home,
    ...Array(6).fill('とても長いフォルダの名前 with many words, 2026年の夏休み')
  )
  const done = path.join(deep, '完了')
  const read = (name) => fs.readFileSync(path.join(done, name))
  assert.ok(deep.length > 260)
  fs.mkdirSync(done, { recursive: true })
  for (const [name, content] of Object.entries({
    '1 写真.png': png(120, 60),
    '2 音.wav': wav(4),
    '3 動画.avi': media('old.avi'),
    '4 請求書.pdf': japanesePdf()
  }))
    fs.writeFileSync(path.join(deep, name), content)
  fs.writeFileSync(path.join(done, '1 写真.png'), 'old picture')
  try {
    await app.openFolder(deep)
    await app.waitForFile('1 写真.png')
    await app.waitForText('120 × 60', '.title')
    await app.moveTo(done)
    await app.addTags('夏')
    await app.clickTag('夏')
    await app.click('#tag')
    await app.waitForText('This name is already taken', 'dialog')
    await app.run(() => document.querySelector('dialog input[value=replace]').click())
    await app.clickText('Continue')
    await app.waitForFile('2 音.wav')
    assert.deepEqual([read('1 写真.png'), `${read('1 写真.txt')}`], [png(120, 60), '夏'])
    const length = () =>
      app.run(() => {
        const media = document.querySelector('.stage video')
        return media ? media.duration : Number(document.querySelector('[aria-label="Position"]')?.max)
      })
    await app.until(async () => (await length()) > 3.9, 'the length of the sound')
    await app.click('#tag')
    await app.waitForFile('3 動画.avi')
    assert.deepEqual(app.files(done), ['1 写真.png', '1 写真.txt', '2 音.txt', '2 音.wav'])
    // Only the bundled player of Windows plays this one.
    if (process.platform === 'win32') await app.until(async () => (await length()) > 0.5, 'the video')
    look('language-deep')
    await app.clickText('4 請求書.pdf', '.row')
    await app.waitForText('1 page', '.stage')
    await app.clickUndo()
    await app.until(() => fs.existsSync(path.join(deep, '2 音.wav')), 'the sound to come back')
  } finally {
    await app.close()
  }
})
