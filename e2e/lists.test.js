import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { isDeepStrictEqual } from 'node:util'
import { By, Key, openApp } from './app.js'
import { png } from './samples.js'

/** The groups with their tags, as shown. */
const listed = (app) =>
  app.run(() => {
    const groups = {}
    let current
    for (const row of document.querySelectorAll('.tags > *')) {
      if (row.classList.contains('group')) groups[(current = row.innerText.trim())] = []
      else if (row.classList.contains('tag')) groups[current].push(row.querySelector('.name').textContent)
    }
    return groups
  })

/** Waits for the list to look like this, and shows the difference if it does not. */
async function same(app, wanted) {
  const matches = async () => isDeepStrictEqual(await listed(app), wanted)
  await app.until(matches, 'the list').catch(async () => assert.deepEqual(await listed(app), wanted))
}

describe('tag lists', () => {
  let app
  before(async () => {
    app = await openApp({ files: { 'a.png': png(), 'a.txt': 'extra', 'b.png': png() } })
    await app.waitForFile('a.png')
  })
  after(() => app.close())

  it('adds many tags at once and skips those already there', async () => {
    await app.addTags('red, green, blue')
    await app.waitForText('Added 3 tags')
    await app.run(() => {
      const data = new DataTransfer()
      data.setData('text/plain', 'red\nyellow\r\npink, white\n')
      document
        .querySelector('#tags')
        .dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }))
    })
    await app.waitForText('Enter adds 3 tags, 1 already in the list')
    await app.driver.findElement(By.css('#tags')).sendKeys(Key.ENTER)
    await same(app, { Ungrouped: ['red', 'green', 'blue', 'yellow', 'pink', 'white', 'extra'] })
  })

  it('finds a tag while typing, and Enter selects it', async () => {
    await app.type('#tags', 'yell')
    await same(app, { Ungrouped: ['yellow'] })
    await app.driver.findElement(By.css('#tags')).sendKeys('ow', Key.ENTER)
    await app.until(async () => (await app.marks()).yellow === 'new', 'yellow to be selected')
    await app.driver.findElement(By.css('#tags')).sendKeys(Key.ESCAPE)
  })

  it('adds a tag from the file to the list', async () => {
    const row = await app.tagRow('extra')
    await app.clickOn(await row.findElement(By.css('.side')))
    await app.until(async () => (await app.marks()).extra === 'all', 'extra to be listed')
  })

  it('groups and deletes many tags at once', async () => {
    await app.click('[title="Edit the tag list"]')
    await app.clickText('Group')
    await app.until(() => app.has('dialog input'), 'the name dialog')
    await app.driver.findElement(By.css('dialog input')).sendKeys('Colours', Key.ENTER)
    await app.waitForText('Colours', '.tags')
    await app.clickTag('red')
    await app.clickTag('blue', { shift: true })
    await app.clickTag('pink', { ctrl: true })
    await app.waitForText('4 tags selected', '.foot')
    await app.run(() => {
      const select = document.querySelector('.foot select')
      select.value = [...select.options].find((o) => o.text === 'Colours').value
      select.dispatchEvent(new Event('change', { bubbles: true }))
    })
    await same(app, { Colours: ['red', 'green', 'blue', 'pink'], Ungrouped: ['yellow', 'white', 'extra'] })
    await app.clickTag('yellow')
    await app.clickTag('white', { shift: true })
    await app.clickText('Delete')
    await same(app, { Colours: ['red', 'green', 'blue', 'pink'], Ungrouped: ['extra'] })
    await app.clickText('Undo')
    await same(app, { Colours: ['red', 'green', 'blue', 'pink'], Ungrouped: ['yellow', 'white', 'extra'] })
    await app.clickText('Done')
    assert.equal(app.read('a.txt'), 'extra', 'files keep their tags')
  })

  it('drags a tag into a group', async () => {
    // The driver cannot drag, so this sends the events a drag consists of.
    await app.run(() => {
      const row = (name) =>
        [...document.querySelectorAll('.tag')].find((r) => r.querySelector('.name').textContent === name)
      const send = (node, type, y = 0) =>
        node.dispatchEvent(
          new DragEvent(type, {
            bubbles: true,
            cancelable: true,
            clientY: y,
            dataTransfer: new DataTransfer()
          })
        )
      const target = row('green')
      send(row('white'), 'dragstart')
      send(target, 'dragover', target.getBoundingClientRect().top + 2)
      send(target, 'drop')
    })
    await same(app, { Colours: ['red', 'white', 'green', 'blue', 'pink'], Ungrouped: ['yellow', 'extra'] })
  })

  it('renames and deletes a group, but not its tags', async () => {
    const button = (name) => `[title="Rename or delete ${name}"]`
    await app.click(button('Colours'))
    await app.waitForText('Delete group', '.menu')
    await app.click(button('Colours'))
    await app.until(async () => !(await app.has('.menu')), 'the menu to close')
    await app.click(button('Colours'))
    await app.clickText('Rename')
    await app.until(() => app.has('dialog input'), 'the name dialog')
    const name = await app.driver.findElement(By.css('dialog input'))
    await name.clear()
    await name.sendKeys('Paint', Key.ENTER)
    const colours = ['red', 'white', 'green', 'blue', 'pink']
    await same(app, { Paint: colours, Ungrouped: ['yellow', 'extra'] })
    await app.click(button('Paint'))
    await app.clickText('Delete group, keep its tags')
    await app.until(async () => !(await app.has(button('Paint'))), 'the group to go')
    assert.deepEqual(
      Object.values(await listed(app))
        .flat()
        .sort(),
      [...colours, 'yellow', 'extra'].sort()
    )
    await app.clickText('Undo')
    await same(app, { Paint: colours, Ungrouped: ['yellow', 'extra'] })
  })

  it('keeps several lists, and remembers which one a workspace uses', async () => {
    await app.click('[title="Tag lists"]')
    await app.clickText('New tag list')
    await app.until(() => app.has('dialog input'), 'the name dialog')
    await app.driver.findElement(By.css('dialog input')).sendKeys('Places', Key.ENTER)
    await app.waitForText('Places', 'aside .head')
    await app.addTags('Rome')
    await app.click('[title="Workspace and folder"]')
    await app.clickText('New workspace')
    await app.until(() => app.has('dialog input'), 'the name dialog')
    await app.driver.findElement(By.css('dialog input')).sendKeys('Second', Key.ENTER)
    await app.waitForText('Choose a folder to start tagging')
    await app.click('[title="Workspace and folder"]')
    await app.clickText('Default', '.item')
    await app.waitForText('Places', 'aside .head')
    await app.waitForFile('a.png')
  })
})

describe('coming from version 2', () => {
  it('brings over workspaces, tag lists, locks and the place', async () => {
    const list = {
      tags: [{ name: 'dawn', groupId: 'g1', locked: true }, { name: 'sea' }],
      groups: [{ id: 'g1', name: 'Light' }],
      version: 2
    }
    // The paths in the old settings are absolute, so the folder has to be known first.
    const home = fs.mkdtempSync(path.join(os.tmpdir(), 'tag-appender-'))
    const at = (...parts) => path.join(home, ...parts)
    const workspace = {
      id: 'default',
      name: 'Holidays',
      dir: at('files'),
      currentProfile: at('data', 'Photos.ta'),
      moveLocation: at('done'),
      currentMediaPath: at('files', 'b.png')
    }
    const app = await openApp({
      home,
      args: [],
      files: { 'a.png': png(), 'b.png': png() },
      data: {
        'Photos.ta': JSON.stringify(list),
        'config.json': JSON.stringify({ workspaces: [workspace], activeWorkspaceId: 'default' })
      }
    })
    try {
      await app.waitForFile('b.png')
      assert.deepEqual(await listed(app), { Light: ['dawn'], Ungrouped: ['sea'] })
      assert.deepEqual(await app.marks(), { dawn: 'new' }, 'a locked tag is selected')
      assert.match(await app.text('header'), /Holidays/)
      assert.match(await app.text('.foot'), /Move to done/)
      assert.match(await app.text('body'), /Brought over 1 workspace and 1 tag list from/)
    } finally {
      await app.close()
    }
  })
})
