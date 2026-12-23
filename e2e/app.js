/** Starts the real app with its own data and a folder of its own, and drives it like a user would. */

import { spawn } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { Builder, By, Capabilities, Key } from 'selenium-webdriver'

const windows = process.platform === 'win32'
const binary = path.resolve(process.env.APP ?? `target/debug/tag-appender${windows ? '.exe' : ''}`)
let port = 4700 + (process.pid % 500) * 2

/** @param {{ files?: Record<string, string | Buffer>, folder?: string, data?: Record<string, string>, args?: string[], home?: string }} options */
export async function openApp({ files = {}, folder, data = {}, args, home } = {}) {
  home ??= fs.mkdtempSync(path.join(os.tmpdir(), 'tag-appender-'))
  const root = folder ?? path.join(home, 'files')
  const own = path.join(home, 'data')
  const write = (base, all) => {
    for (const [name, content] of Object.entries(all)) {
      fs.mkdirSync(path.dirname(path.join(base, name)), { recursive: true })
      fs.writeFileSync(path.join(base, name), content)
    }
  }
  fs.mkdirSync(root, { recursive: true })
  fs.mkdirSync(own, { recursive: true })
  write(root, files)
  write(own, data)

  port += 2
  const driverProcess = spawn(
    'tauri-driver',
    [
      '--port',
      `${port}`,
      '--native-port',
      `${port + 1}`,
      ...(process.env.NATIVE_DRIVER ? ['--native-driver', process.env.NATIVE_DRIVER] : [])
    ],
    // The app is started from here, and with --current this folder holds its data.
    { cwd: own, stdio: process.env.SHOW_LOG ? 'inherit' : 'ignore' }
  )
  const capabilities = new Capabilities()
  capabilities.set('tauri:options', { application: binary, args: ['--current', ...(args ?? [root])] })
  capabilities.setBrowserName('wry')

  let driver
  for (let tries = 0; !driver; tries++) {
    try {
      driver = await new Builder()
        .withCapabilities(capabilities)
        .usingServer(`http://127.0.0.1:${port}/`)
        .build()
    } catch (e) {
      if (tries > 40 || !/ECONNREFUSED/.test(String(e))) {
        driverProcess.kill()
        throw e
      }
      await sleep(100)
    }
  }
  const app = new Driven(driver, driverProcess, home, root)
  await app.until(() => app.has('header'), 'the window')
  return app
}

class Driven {
  constructor(driver, driverProcess, home, root) {
    Object.assign(this, { driver, driverProcess, home, root })
  }

  async close({ keep = false } = {}) {
    await this.driver.quit().catch(() => {})
    this.driverProcess.kill()
    await sleep(windows ? 500 : 100)
    if (!keep) fs.rmSync(this.home, { recursive: true, force: true, maxRetries: 5 })
  }

  // Looking

  /** Runs a function inside the window. */
  run(fn, ...args) {
    return this.driver.executeScript(`return (${fn})(...arguments)`, ...args)
  }

  async until(check, what, timeout = 8000) {
    const end = Date.now() + timeout
    for (;;) {
      const value = await check()
      if (value) return value
      if (Date.now() > end)
        throw new Error(`Waited too long for ${what}. The window shows:\n${await this.text('body')}`)
      await sleep(20)
    }
  }

  has(selector) {
    return this.run((s) => document.querySelector(s) !== null, selector)
  }

  text(selector) {
    return this.run((s) => document.querySelector(s)?.innerText ?? null, selector)
  }

  /** The name of the file that is open. */
  title() {
    return this.run(() => document.querySelector('.title b')?.textContent ?? null)
  }

  waitForFile(name) {
    return this.until(
      async () => (await this.title()) === name && !/Reading/.test(await this.text('.foot')),
      `the file ${name}`
    )
  }

  waitForText(text, selector = 'body') {
    return this.until(async () => (await this.text(selector))?.includes(text), `"${text}"`)
  }

  /** Every tag that is not off, with its state. */
  marks() {
    return this.run(() =>
      Object.fromEntries(
        [...document.querySelectorAll('.tag')]
          .map((row) => [
            row.querySelector('.name').textContent,
            ['all', 'some', 'new', 'gone'].find((c) => row.classList.contains(c)) +
              (row.classList.contains('other') ? ' other' : '')
          ])
          .filter(([, state]) => !state.startsWith('undefined'))
      )
    )
  }

  // Doing

  async click(selector, { ctrl = false, shift = false, double = false, right = false } = {}) {
    const element = await this.driver.findElement(By.css(selector))
    await this.clickOn(element, { ctrl, shift, double, right })
  }

  async clickText(text, selector = 'button', options = {}) {
    const element = await this.until(
      () =>
        this.run(
          (s, t) => [...document.querySelectorAll(s)].find((e) => e.innerText.trim() === t) ?? null,
          selector,
          text
        ),
      `the button "${text}"`
    )
    await this.clickOn(element, options)
  }

  async clickOn(element, { ctrl = false, shift = false, double = false, right = false } = {}) {
    const actions = this.driver.actions()
    if (ctrl) actions.keyDown(Key.CONTROL)
    if (shift) actions.keyDown(Key.SHIFT)
    if (double) actions.doubleClick(element)
    else if (right) actions.contextClick(element)
    else actions.click(element)
    if (shift) actions.keyUp(Key.SHIFT)
    if (ctrl) actions.keyUp(Key.CONTROL)
    await actions.perform()
  }

  async tagRow(name) {
    return this.until(
      () =>
        this.run(
          (n) =>
            [...document.querySelectorAll('.tag')].find((r) => r.querySelector('.name').textContent === n) ??
            null,
          name
        ),
      `the tag ${name}`
    )
  }

  async clickTag(name, options) {
    const row = await this.tagRow(name)
    await this.clickOn(await row.findElement(By.css('.pick')), options)
  }

  async key(...keys) {
    const actions = this.driver.actions()
    for (const key of keys.slice(0, -1)) actions.keyDown(key)
    actions.keyDown(keys.at(-1)).keyUp(keys.at(-1))
    for (const key of keys.slice(0, -1).reverse()) actions.keyUp(key)
    await actions.perform()
  }

  async type(selector, text) {
    await this.click(selector)
    await this.driver.findElement(By.css(selector)).sendKeys(text)
  }

  async addTags(text) {
    await this.type('#tags', text + Key.ENTER)
    await this.until(
      () => this.run(() => document.querySelector('#tags').value === ''),
      'the tags to be added'
    )
    // Back to the shortcuts.
    await this.run(() => document.activeElement.blur())
  }

  // The folder

  read(name) {
    const file = path.join(this.root, name)
    return fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : null
  }

  files(folder = this.root) {
    return fs.readdirSync(folder, { recursive: true }).map(String).sort()
  }

  async screenshot(file) {
    fs.writeFileSync(file, await this.driver.takeScreenshot(), 'base64')
  }
}

export { Key }
