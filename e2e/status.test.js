import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { Key, openApp, photograph } from './app.js'
import { png } from './samples.js'

const long =
  '2024-08-17 Family trip to the mountains, second day, over the lake before sunset (final edit) v3.png'
const names = {
  english: long,
  german: `${'Donaudampfschifffahrtsgesellschaftskapitän'.repeat(4)}.png`,
  japanese: `${'夏の思い出花火大会家族みんなで見に行った日'.repeat(3)} 最終版.png`,
  arabic: 'رحلة إلى البحر مع العائلة في الصيف الماضي قبل غروب الشمس بقليل ثم العودة إلى البيت ليلا.png'
}

/** Where the line and its parts are, and what of it can be seen. */
const measure = (app) =>
  app.run(() => {
    const box = (e) => {
      const { left, right, top, bottom } = e.getBoundingClientRect()
      return { left, right, top, bottom }
    }
    const line = document.querySelector('.status')
    return {
      window: innerWidth,
      line: box(line),
      parts: [...line.querySelectorAll('.now, .words, bdi, bdi span, .undo')].map((e) => {
        // Even a part of a pixel is enough for the browser to cut a letter off.
        const text = document.createRange()
        text.selectNodeContents(e)
        const cut = text.getBoundingClientRect().width > e.getBoundingClientRect().width + 0.01
        return { ...box(e), text: e.textContent, cut }
      })
    }
  })

describe('the status', () => {
  let app
  before(async () => {
    const files = Object.fromEntries(
      [...Object.values(names), 'a.png', 'z.txt.zip'].map((name) => [name, png()])
    )
    app = await openApp({ files })
    await app.until(() => app.has('.row'), 'the files')
    await app.addTags('sea')
  })
  after(() => app.close())

  /** Changes one tag of a file, but does not save it yet. */
  async function choose(name, tag = 'sea') {
    await app.clickText(name, '.row')
    await app.waitForFile(name)
    // What was chosen for the file before is still chosen.
    if (/No tag changes/.test(await app.text('body'))) await app.clickTag(tag)
  }

  async function tag(name) {
    await choose(name)
    await app.click('#tag')
  }

  it('counts the files when nothing happens, also with a filter', async () => {
    await app.says('6 files')
    await app.type('#filter', 'a.png')
    await app.says('1 of 6 files')
    await app.type('#filter', Key.chord(Key.CONTROL, 'a') + Key.BACK_SPACE)
    await app.key(Key.ESCAPE)
    await app.until(async () => (await app.status()) === '6 files', 'all files')
  })

  it('says what was done without covering anything, and is quiet again by itself', async () => {
    const quiet = await measure(app)
    await tag('a.png')
    await app.says('Tagged a.png')
    assert.deepEqual((await measure(app)).line, quiet.line, 'the line stays where it is')
    assert.equal(await app.run(() => document.querySelectorAll('.toast, [role=alert]').length), 0)
    await app.until(async () => (await app.status()) === '6 files', 'the quiet line', 9000)
  })

  it('stays in the middle, and keeps both ends of a long name in any language in sight', async () => {
    try {
      for (const [width, height] of [
        [880, 560],
        [1300, 760]
      ]) {
        await app.driver.manage().window().setRect({ x: 0, y: 0, width, height })
        await app.until(() => app.run((w) => Math.abs(innerWidth - w) < 20, width), `${width} pixels`)
        for (const [language, name] of Object.entries(names)) {
          await tag(name)
          await app.says(`Tagged ${name}`)
          const { window, line, parts } = await measure(app)
          assert.ok(Math.abs((line.left + line.right) / 2 - window / 2) < 1, `${language}: in the middle`)
          for (const { left, right, top, bottom, text } of parts) {
            const inside =
              left >= line.left && right <= line.right + 0.5 && top >= line.top && bottom <= line.bottom
            assert.ok(inside, `${language} at ${width}: "${text}" is inside`)
          }
          const [verb, , start, end] = parts.slice(1)
          assert.equal(verb.text, 'Tagged ')
          assert.equal(verb.cut, false, 'the verb is there in full')
          assert.ok(start.cut && start.right - start.left > 40, `${language}: the beginning is in sight`)
          assert.ok(end.text.endsWith('.png') && !end.cut, `${language}: the end is there in full`)
          if (process.platform === 'win32') photograph(`status-${language}-${width}`)
        }
      }
    } finally {
      await app.driver.manage().window().setRect({ x: 0, y: 0, width: 1200, height: 760 })
    }
  })

  it('shows on a click how far one is and what happened, with the whole names', async () => {
    await app.click('.status .now')
    await app.waitForText('tagged', '.menu p')
    const past = await app.run(() =>
      [...document.querySelectorAll('.past')].map((e) => e.innerText.replace(/[\u2068\u2069]/g, ''))
    )
    assert.equal(past.length, 8, 'only the last ones')
    assert.ok(past[0].includes(`Tagged ${names.arabic}`) && past[0].includes('just now'), past[0])
    assert.ok(past[3].includes(`Tagged ${long}`), past[3])
    assert.ok(
      await app.run(
        () => document.querySelector('.menu').scrollWidth <= document.querySelector('.menu').clientWidth
      )
    )
    await app.click('.status .now')
    await app.until(async () => !(await app.has('.menu')), 'the list to close')
  })

  it('takes back changes of files and of the tag list, always the last one first', async () => {
    await app.click('[title^="Edit"]')
    await app.clickTag('sea')
    await app.clickText('Delete')
    await app.says('Deleted sea from the list. Files keep their tags')
    await app.clickText('Done')
    await app.addTags('land')
    await app.clickText('a.png', '.row')
    await app.waitForFile('a.png')
    await app.clickTag('land')
    await app.click('#tag')
    await app.says('Tagged a.png')
    assert.equal(app.read('a.txt'), 'land')
    await app.clickUndo()
    await app.says('Undone: Tagged a.png')
    assert.equal(app.read('a.txt'), 'sea')
    await app.clickUndo()
    await app.says('Undone: Deleted sea from the list')
    await app.tagRow('sea')
  })

  it('keeps a problem until someone has looked at it', async () => {
    await choose('a.png', 'land')
    fs.rmSync(path.join(app.root, 'a.png'))
    await app.click('#tag')
    await app.says('1 file could not be changed')
    await tag(long)
    await app.says(`Tagged ${long}`)
    await app.until(
      async () => (await app.status()).includes('could not be changed'),
      'the problem again',
      9000
    )
    await app.clickText('Details', '.status button')
    await app.waitForText('a.png', 'dialog li')
    await app.clickText('Close', 'dialog button')
    await app.says('6 files')
    await app.click('.status .now')
    await app.clickText('Details', '.menu button')
    await app.waitForText('a.png', 'dialog li')
    await app.clickText('Close', 'dialog button')
  })

  it('shows a problem without more details in full', async () => {
    const newGroup = async () => {
      await app.click('[title="Tag lists"]')
      await app.clickText('New group', '.menu .item')
    }
    await newGroup()
    await app.type('dialog input', 'Light' + Key.ENTER)
    await app.until(async () => !(await app.has('dialog')), 'the dialog to close')
    await newGroup()
    await app.type('dialog input', 'Light' + Key.ENTER)
    await app.says('A group with this name already exists')
    await app.key(Key.ESCAPE)
    await app.clickText('Details', '.status button')
    await app.waitForText('A group with this name already exists', '.menu')
    await app.says('6 files')
    await app.click('.status .now')
    await app.until(async () => !(await app.has('.menu')), 'the list to close')
  })
})
