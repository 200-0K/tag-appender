import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { describe, it } from 'node:test'
import { Key, openApp } from './app.js'
import { png } from './samples.js'

/** Opens the app with a folder to move to that already holds `there`. */
async function withDestination(files, there) {
  const app = await openApp({ files })
  app.done = path.join(app.home, 'done')
  fs.mkdirSync(app.done)
  for (const [name, content] of Object.entries(there)) fs.writeFileSync(path.join(app.done, name), content)
  await app.moveTo(app.done)
  return app
}

const there = (app, name) => {
  try {
    return fs.readFileSync(path.join(app.done, name), 'utf8')
  } catch (error) {
    if (error.code === 'ENOENT') return null
    throw error
  }
}

describe('files are safe', () => {
  it('writes no tags for a file that was deleted by another program', async () => {
    const app = await openApp({ files: { 'a.png': png(), 'b.png': png() } })
    try {
      await app.waitForFile('a.png')
      await app.addTags('red')
      await app.clickTag('red')
      fs.rmSync(path.join(app.root, 'a.png'))
      await app.click('#tag')
      await app.waitForText('1 file could not be changed', '.toast')
      assert.deepEqual(app.files(), ['b.png'])
    } finally {
      await app.close()
    }
  })

  it('moving asks when the name is taken, keeps both, and can be undone', async () => {
    const app = await withDestination(
      { 'a.png': png(), 'b.png': png() },
      { 'a.png': 'old picture', 'a.txt': 'old' }
    )
    try {
      await app.addTags('new tag')
      await app.clickTag('new tag')
      await app.click('#tag')
      await app.waitForText('This name is already taken', 'dialog')
      assert.match(await app.text('dialog'), /The moved file becomes a \(2\)\.png/)
      assert.deepEqual(app.files(), ['a.png', 'b.png'], 'nothing happens before the answer')
      await app.clickText('Continue')
      await app.waitForFile('b.png')
      assert.equal(there(app, 'a.png'), 'old picture')
      assert.equal(there(app, 'a.txt'), 'old')
      assert.equal(there(app, 'a (2).txt'), 'new tag')
      assert.deepEqual(app.files(), ['b.png'])
      await app.clickText('Undo')
      await app.until(() => app.files().join() === 'a.png,b.png', 'the file to come back')
      assert.deepEqual(app.files(app.done), ['a.png', 'a.txt'])
    } finally {
      await app.close()
    }
  })

  it('"Always do this" is remembered and shown in Settings', async () => {
    const app = await withDestination({ 'a.png': png(), 'b.png': png() }, { 'a.png': '1', 'b.png': '2' })
    try {
      await app.addTags('x')
      await app.clickTag('x')
      await app.click('#tag')
      await app.waitForText('This name is already taken', 'dialog')
      await app.click('dialog input[value="skip"]')
      await app.click('dialog input[type="checkbox"]')
      await app.clickText('Continue')
      await app.until(() => app.read('a.txt') === 'x', 'the tags')
      assert.ok(app.files().includes('a.png'), 'the file stays')
      await app.waitForFile('b.png')
      await app.key(Key.ENTER)
      await app.until(() => app.read('b.txt') === 'x', 'the second file, without a question')
      await app.click('[title="Settings"]')
      assert.equal(
        await app.run(() => document.querySelector('#set-clash').selectedOptions[0].text),
        'Do not move'
      )
    } finally {
      await app.close()
    }
  })

  it('files with the same name are renamed after asking, and only their own tags move', async () => {
    const files = { 'cat.png': png(), 'cat.gif': png(), 'cat.txt': 'pet', 'dog.png': png() }
    const app = await openApp({ files })
    try {
      await app.waitForFile('cat.gif')
      await app.addTags('pet, funny')
      await app.clickTag('funny', { ctrl: true })
      await app.key(Key.ENTER)
      await app.waitForText('These files need their own names', 'dialog')
      assert.match(await app.text('dialog'), /cat\.gif\s+becomes\s+cat \(1\)\.gif/)
      await app.clickText('Cancel')
      await app.until(async () => !(await app.has('dialog')), 'the dialog to close')
      assert.equal(app.read('cat.txt'), 'pet')
      await app.key(Key.ENTER)
      await app.waitForText('These files need their own names', 'dialog')
      await app.key(Key.ENTER)
      await app.until(() => app.read('cat (1).txt') === 'funny,pet', 'the new names')
      assert.equal(app.read('cat (2).txt'), 'pet')
      assert.equal(app.read('cat.txt'), null)
      await app.waitForFile('cat (2).png')
      await app.key(Key.CONTROL, 'z')
      await app.until(() => app.files().join() === 'cat.gif,cat.png,cat.txt,dog.png', 'the old names')
      assert.equal(app.read('cat.txt'), 'pet')
    } finally {
      await app.close()
    }
  })

  it('text of your own is never overwritten', async () => {
    const notes = 'Shot at the lake.\nBring the long lens next time, the light was poor.'
    const app = await openApp({ files: { 'lake.png': png(), 'lake.txt': notes, 'z.png': png() } })
    try {
      await app.waitForFile('lake.png')
      await app.addTags('water')
      await app.clickTag('water')
      await app.key(Key.ENTER)
      await app.waitForText('holds text of your own', 'dialog')
      await app.clickText('Continue')
      await app.until(() => app.read('lake (2).txt') === 'water', 'the renamed file')
      assert.equal(app.read('lake.txt'), notes)
    } finally {
      await app.close()
    }
  })

  it('a file name cannot run a command', async () => {
    const bad =
      process.platform === 'win32'
        ? 'a & echo > hacked & b.png'.replace('>', '^')
        : 'a; touch hacked; $(touch hacked).png'
    const app = await openApp({
      files: { [bad]: png() },
      data: {
        'my tagger.mjs':
          'import fs from "node:fs"\nfs.writeFileSync(process.argv[2].replace(/\\.png$/, ".txt"), "auto")'
      }
    })
    try {
      await app.waitForFile(bad)
      await app.clickText('Auto tag')
      await app.until(() => app.has('dialog textarea'), 'the command dialog')
      const script = path.join(app.home, 'data', 'my tagger.mjs')
      await app.driver.findElement({ css: 'dialog textarea' }).sendKeys(`"${process.execPath}" "${script}"`)
      await app.clickText('Save and run')
      await app.until(async () => Object.keys(await app.marks()).includes('auto'), 'the tag from the program')
      assert.deepEqual(app.files(), [bad, bad.replace('.png', '.txt')])
      assert.ok(!app.files(app.home).some((f) => path.basename(f) === 'hacked'))
    } finally {
      await app.close()
    }
  })

  it('keeps its data in the folder of your choice', async () => {
    const home = fs.mkdtempSync(path.join(os.tmpdir(), 'tag-appender-'))
    const own = path.join(home, 'my data')
    const app = await openApp({ home, args: [`--data=${own}`] })
    try {
      await app.click('[title="Settings"]')
      await app.waitForText(path.join(own, 'tag-appender.db'), 'dialog')
      assert.ok(fs.existsSync(path.join(own, 'tag-appender.db')))
      assert.deepEqual(fs.readdirSync(path.join(home, 'data')), [], 'nothing where it was started')
    } finally {
      await app.close()
    }
  })

  it('undo still works after a restart', async () => {
    let app = await openApp({ files: { 'a.png': png(), 'b.png': png() } })
    await app.addTags('one')
    await app.clickTag('one')
    await app.key(Key.ENTER)
    await app.waitForFile('b.png')
    await app.close({ keep: true })
    app = await openApp({ home: app.home, args: [] })
    try {
      await app.waitForFile('b.png')
      assert.equal(app.read('a.txt'), 'one')
      await app.key(Key.CONTROL, 'z')
      await app.until(() => app.read('a.txt') === null, 'the undo')
    } finally {
      await app.close()
    }
  })
})
