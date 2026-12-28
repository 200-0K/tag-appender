import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { By, Key, openApp, photograph } from './app.js'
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
    await app.says('Deleted sea from the list')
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
    await app.says('Could not change 1 file')
    await tag(long)
    await app.says(`Tagged ${long}`)
    await app.until(async () => (await app.status()).includes('Could not change'), 'the problem again', 9000)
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
    await app.until(
      async () => (await app.status()) === 'A group with this name already exists.',
      'the problem'
    )
    await app.key(Key.ESCAPE)

    // A second problem does not hide that there was a first one.
    await choose('z.txt.zip')
    fs.rmSync(path.join(app.root, 'z.txt.zip'))
    await app.click('#tag')
    await app.says('Could not change 1 file')
    await app.clickText('Details', '.status button')
    await app.waitForText('z.txt.zip', 'dialog li')
    await app.clickText('Close', 'dialog button')
    await app.says('A group with this name already exists')

    // A double click is for the size of the window, and not a look at the list.
    await app.driver
      .actions()
      .doubleClick(await app.driver.findElement({ css: '.status .now' }))
      .perform()
    await app.until(async () => !(await app.has('.menu')), 'no list')
    await app.says('A group with this name already exists')

    await app.clickText('Details', '.status button')
    await app.waitForText('A group with this name already exists', '.menu')
    await app.click('.status .now')
    await app.until(async () => !(await app.has('.menu')), 'the list to close')
    await app.says('6 files')
  })
})

describe('undo', () => {
  let app
  before(async () => {
    // It ends when the test says so.
    const program = `import fs from 'node:fs'
      while (!fs.existsSync(new URL('go', import.meta.url))) await new Promise((r) => setTimeout(r, 20))
      fs.writeFileSync(process.argv[2].replace(/\\.png$/, '.txt'), 'auto')`
    app = await openApp({ files: { 'a.png': png() }, data: { 'slow.mjs': program } })
    await app.waitForFile('a.png')
    await app.addTags('sea')
  })
  after(() => app.close())

  it('tells of slow work, also on one file, and what is pressed meanwhile waits', async () => {
    await app.clickText('Auto tag')
    await app.type('dialog textarea', `"${process.execPath}" "${path.join(app.home, 'data', 'slow.mjs')}"`)
    await app.clickText('Save and run')
    await app.says('Auto tagging a.png')
    assert.equal(await app.text('.status .action'), 'Cancel')
    await app.clickTag('sea')
    await app.click('#tag')
    fs.writeFileSync(path.join(app.home, 'data', 'go'), '')
    await app.says('Tagged a.png')
    assert.match(app.read('a.txt'), /sea/)
    await app.clickUndo()
    await app.says('Undone: Tagged a.png')
    assert.equal(app.read('a.txt'), 'auto')
    await app.clickUndo()
    await app.says('Undone: Auto tagged a.png')
    assert.deepEqual(app.files(), ['a.png'])
  })

  it('right after Cancel, it takes back nothing older', async () => {
    await app.click('#tag')
    await app.says('Tagged a.png')
    fs.rmSync(path.join(app.home, 'data', 'go'))
    await app.clickText('Auto tag')
    await app.says('Auto tagging a.png')
    await app.run(() => {
      document.querySelector('.status .action').click()
      document.querySelector('.status .undo').click()
    })
    await app.says('Cancelled, nothing was changed')
    assert.equal(app.read('a.txt'), 'sea')
  })

  it('as soon as it says that nothing was changed, it takes back what was before', async () => {
    // Every answer takes long, so that something may be left to do after the message.
    await app.run(() => {
      window.quick = window.fetch
      window.fetch = async (...request) => {
        const answer = await window.quick(...request)
        await new Promise((done) => setTimeout(done, 300))
        return answer
      }
    })
    await app.clickText('Auto tag')
    await app.says('Auto tagging a.png')
    await app.run(() => {
      const told = new MutationObserver(() => {
        if (!document.querySelector('.status').innerText.includes('Cancelled, nothing was changed')) return
        told.disconnect()
        // The next press there can be.
        setTimeout(() => document.querySelector('.status .undo').click())
      })
      told.observe(document.querySelector('.status'), { subtree: true, childList: true, characterData: true })
      document.querySelector('.status .action').click()
    })
    await app.says('Undone: Tagged a.png')
    assert.deepEqual(app.files(), ['a.png'])
    await app.run(() => (window.fetch = window.quick))
    await app.click('#tag')
    await app.says('Tagged a.png')
  })

  it('tells what was done before the files are shown again', async () => {
    await app.clickUndo()
    await app.says('Undone: Tagged a.png')
    await app.run(() => {
      window.quick = window.fetch
      const shown = new Promise((done) => (window.show = done))
      window.fetch = async (address, ...rest) => {
        if (String(address).endsWith('/go')) await shown
        return window.quick(address, ...rest)
      }
    })
    await app.click('#tag')
    await app.says('Tagged a.png')
    // The next change waits until they are.
    await app.clickUndo()
    assert.deepEqual(app.files(), ['a.png', 'a.txt'])
    await app.run(() => window.show())
    await app.says('Undone: Tagged a.png')
    assert.deepEqual(app.files(), ['a.png'])
    await app.run(() => (window.fetch = window.quick))
    await app.click('#tag')
    await app.says('Tagged a.png')
  })

  it('takes back the last change while something is copied', async () => {
    await app.run(() => {
      const copy = { key: 'c', code: 'KeyC', ctrlKey: true, bubbles: true, cancelable: true }
      document.body.dispatchEvent(new KeyboardEvent('keydown', copy))
      document.querySelector('.status .undo').click()
    })
    await app.says('Undone: Tagged a.png')
    assert.deepEqual(app.files(), ['a.png'])
  })

  it('shows the filter that the list has when another one has to wait', async () => {
    await app.click('#tag')
    await app.says('Tagged a.png')
    await app.clickOn(await app.tagRow('sea'), { right: true })
    await app.clickText('Show files with this tag')
    await app.until(() => app.has('.chip'), 'the filter for the tag')
    await app.clickText('Auto tag')
    await app.says('Auto tagging a.png')
    // The files with the tag cannot be looked for now.
    await app.type('#filter', 'x')
    await app.until(() => app.run(() => document.querySelector('#filter').value === ''), 'the text to go')
    assert.equal(await app.text('.chip'), 'sea')
    assert.equal(await app.title(), 'a.png')
    // Tagging right after that is not about the file that is still on screen.
    await app.clickTag('sea')
    await app.run(() => {
      const field = document.querySelector('#filter')
      field.value = 'x'
      field.dispatchEvent(new InputEvent('input', { bubbles: true }))
      field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }))
      document.querySelector('#tag').click()
    })
    await app.until(() => app.run(() => document.querySelector('#filter').value === ''), 'the text to go')
    await app.click('.status .action')
    await app.says('Nothing was tagged, because the filter changed')
    await app.clickTag('sea')
    assert.equal(app.read('a.txt'), 'sea')
    await app.click('.chip')
    await app.clickUndo()
    await app.says('Undone: Tagged a.png')
  })

  it('brings back a tag that was deleted while something ran that came to nothing', async () => {
    await app.addTags('wood')
    await app.clickText('Auto tag')
    await app.says('Auto tagging a.png')
    await app.click('[title="Edit the tag list"]')
    await app.clickTag('wood')
    await app.clickText('Delete')
    const gone = () =>
      app.run(() => ![...document.querySelectorAll('.tag')].some((t) => /wood/.test(t.innerText)))
    await app.until(gone, 'the tag to go')
    await app.until(() => app.has('.undo[title*="Deleted"]'), 'something to undo')
    await app.run(() => {
      document.querySelector('.status .undo').click()
      document.querySelector('.status .action').click()
    })
    await app.says('Undone: Deleted wood from the list')
    await app.tagRow('wood')
    await app.clickText('Done')
  })

  it('brings deleted tags back, also after a restart', async () => {
    await app.click('[title="Edit the tag list"]')
    await app.clickTag('sea')
    await app.clickText('Delete')
    await app.says('Deleted sea from the list')
    await app.close({ keep: true })
    app = await openApp({ home: app.home, args: [] })
    await app.waitForFile('a.png')
    await app.clickUndo()
    await app.says('Undone: Deleted sea from the list')
    await app.tagRow('sea')
  })

  it('can be tried again after what was in its way is gone', async () => {
    const newGroup = async (name) => {
      await app.click('[title="Tag lists"]')
      await app.clickText('New group', '.menu .item')
      await app.type('dialog input', name + Key.ENTER)
      await app.until(() => app.has(`[title="Rename or delete ${name}"]`), 'the group')
    }
    await newGroup('Light')
    await app.click('[title="Rename or delete Light"]')
    await app.clickText('Delete group, keep its tags')
    await app.says('Deleted the group Light')
    await newGroup('Light')
    await app.clickUndo()
    await app.says('A group with this name already exists')
    await app.click('[title="Rename or delete Light"]')
    await app.clickText('Rename', '.menu .item')
    await app.until(() => app.has('dialog input'), 'the dialog')
    await app.driver.findElement({ css: 'dialog input' }).clear()
    await app.type('dialog input', 'Dark' + Key.ENTER)
    await app.until(() => app.has('[title="Rename or delete Dark"]'), 'the new name')
    await app.clickUndo()
    await app.says('Undone: Deleted the group Light')
    await app.until(() => app.has('[title="Rename or delete Light"]'), 'the group to come back')
  })
})
