/** Starts the real app with its own data and a folder of its own, and drives it like a user would. */

import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import fs from 'node:fs'
import net from 'node:net'
import os from 'node:os'
import path from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { isDeepStrictEqual } from 'node:util'
import { Builder, By, Capabilities, Key } from 'selenium-webdriver'

const windows = process.platform === 'win32'
const binary = path.resolve(process.env.APP ?? `target/debug/tag-appender${windows ? '.exe' : ''}`)

/** Two ports nobody uses, for the driver and for the web view behind it. */
async function freePorts() {
  const servers = await Promise.all(
    [0, 0].map(
      () =>
        new Promise((done) => {
          const server = net.createServer().listen(0, '127.0.0.1', () => done(server))
        })
    )
  )
  const ports = servers.map((s) => s.address().port)
  await Promise.all(servers.map((s) => new Promise((done) => s.close(done))))
  return ports
}

/** For the data of the app and the files it opens. */
export const newHome = () => fs.mkdtempSync(path.join(os.tmpdir(), 'tag-appender-'))

/** @param {{ files?: Record<string, string | Buffer>, folder?: string, data?: Record<string, string>, args?: string[], home?: string, program?: string }} options */
export async function openApp({ files = {}, folder, data = {}, args, home, program = binary } = {}) {
  home ??= newHome()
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

  const [port, nativePort] = await freePorts()
  const driverProcess = spawn(
    'tauri-driver',
    [
      '--port',
      `${port}`,
      '--native-port',
      `${nativePort}`,
      ...(process.env.NATIVE_DRIVER ? ['--native-driver', process.env.NATIVE_DRIVER] : [])
    ],
    // The app is started from here, and with --current this folder holds its data.
    { cwd: own, stdio: process.env.SHOW_LOG ? 'inherit' : 'ignore' }
  )
  const capabilities = new Capabilities()
  // The driver for Windows takes arguments for switches of the browser, which ruins paths.
  const typed = windows && !args
  capabilities.set('tauri:options', {
    application: program,
    args: ['--current', ...(typed ? [] : (args ?? [root]))]
  })
  capabilities.setBrowserName('wry')

  let driver
  for (let tries = 0; !driver; tries++) {
    try {
      driver = await new Builder()
        .withCapabilities(capabilities)
        .usingServer(`http://127.0.0.1:${port}/`)
        .build()
    } catch (e) {
      // The driver starts another one, and hangs up until that one answers.
      if (tries > 40 || !/ECONNREFUSED|ECONNRESET/.test(String(e))) {
        driverProcess.kill()
        throw e
      }
      await sleep(100)
    }
  }
  const app = new Driven(driver, driverProcess, home, root)
  try {
    // A test machine can be busy with other things for a moment.
    await app.until(() => app.has('header'), 'the window', 20000)
    if (typed && !(await app.shows(root))) await app.openFolder(root)
    await app.run(() => {
      window.errors = []
      addEventListener('error', (e) => window.errors.push(e.message))
      addEventListener('unhandledrejection', (e) => window.errors.push(String(e.reason)))
    })
    return app
  } catch (e) {
    if (windows) photograph(`failed-${path.basename(home)}`)
    await app.close({ keep: true })
    throw e
  }
}

/**
 * A picture of the real screen on Windows, for what is outside the web page. Tells about areas of it, which are given as
 * in `CopyFromScreen`: left, top, width, height. For each, these are the number of strong colours, and a text that is
 * another one when anything else is seen there.
 */
export function photograph(name, ...areas) {
  const folder = path.join(import.meta.dirname, 'screens')
  fs.mkdirSync(folder, { recursive: true })
  const file = path.join(folder, `${name}.png`)
  const script = `
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $picture.Save('${file}')
    foreach ($area in ${areas.map((area) => `(,@(${area}))`).join(' + ') || '@()'}) {
      $colours = @{}; $all = New-Object Text.StringBuilder
      for ($x = $area[0]; $x -lt $area[0] + $area[2]; $x += 8) { for ($y = $area[1]; $y -lt $area[1] + $area[3]; $y += 8) {
        $c = $picture.GetPixel($x, $y)
        [void]$all.Append([char]($c.G + 1))
        if ([Math]::Max($c.R, [Math]::Max($c.G, $c.B)) - [Math]::Min($c.R, [Math]::Min($c.G, $c.B)) -gt 100) { $colours["$($c.R -shr 6)$($c.G -shr 6)$($c.B -shr 6)"] = 1 }
      } }
      "$($colours.Count) $($all.ToString().GetHashCode())"
    }`
  const told = execFileSync('powershell', ['-NoProfile', '-Command', script]).toString().trim().split(/\r?\n/)
  return areas.map((_, i) => ({ colours: Number(told[i].split(' ')[0]), look: told[i].split(' ')[1] }))
}

/**
 * Moves the real mouse on Windows to a spot in the window and rests there, clicks with either button, or drags by some
 * pixels. The web driver only simulates a mouse inside of the page.
 */
export function mouse([x, y], action) {
  const button = (what) => `[Mouse]::mouse_event(${what}, 0, 0, 0, [UIntPtr]::Zero)`
  const [down, up] = [button(2), button(4)]
  const wait = (ms) => `Start-Sleep -Milliseconds ${ms}`
  const move = (dx, dy) => `[void][Mouse]::SetCursorPos($p.X + ${dx}, $p.Y + ${dy}); ${wait(40)}`
  const steps = {
    click: [down, wait(30), up],
    double: [down, up, wait(60), down, up],
    right: [button(8), wait(30), button(16)]
  }
  const drag = Array.isArray(action)
    ? [down, ...[0.2, 0.4, 0.6, 0.8, 1].map((part) => move(action[0] * part, action[1] * part)), up]
    : [wait(1500)]
  inWindow([x, y], [move(-3, 0), move(0, 0), ...(steps[action] ?? drag)].join('\n    '))
}

/** Which part of the web view Windows finds at a spot. What moves the window is another one than what can be clicked. */
export const under = (spot) =>
  inWindow(
    spot,
    '$name = New-Object Text.StringBuilder 80; [void][Mouse]::GetClassName([Mouse]::WindowFromPoint($p), $name, 80); "$name"'
  )

/** Brings the window back if it is minimized, and tells whether it was. */
export const restore = () =>
  inWindow(
    [0, 0],
    '[Mouse]::IsIconic($window); if ([Mouse]::IsIconic($window)) { [void][Mouse]::ShowWindow($window, 9) }'
  ) === 'True'

/** Runs PowerShell that knows the window of the app as `$window` and a spot in it as `$p`. */
function inWindow([x, y], commands) {
  const script = `
    Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition 'using System; using System.Runtime.InteropServices;
      public static class Mouse {
        [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
        [DllImport("user32.dll")] public static extern void mouse_event(uint what, uint x, uint y, uint data, UIntPtr extra);
        [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref System.Drawing.Point point);
        [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(System.Drawing.Point point);
        [DllImport("user32.dll")] public static extern int GetClassName(IntPtr window, System.Text.StringBuilder name, int size);
        [DllImport("user32.dll")] public static extern IntPtr FindWindow(IntPtr anyClass, string title);
        [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
        [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int how);
      }'
    $window = [Mouse]::FindWindow(0, 'Tag Appender')
    $p = New-Object System.Drawing.Point ${Math.round(x)}, ${Math.round(y)}
    [void][Mouse]::ClientToScreen($window, [ref]$p)
    ${commands}`
  return execFileSync('powershell', ['-NoProfile', '-Command', script]).toString().trim()
}

function rightClick(element) {
  const { x, y, width, height } = element.getBoundingClientRect()
  const [clientX, clientY] = [x + width / 2, y + height / 2]
  const target = document.elementFromPoint(clientX, clientY)
  const about = { bubbles: true, cancelable: true, button: 2, clientX, clientY }
  target.dispatchEvent(new PointerEvent('pointerdown', about))
  target.dispatchEvent(new MouseEvent('contextmenu', about))
}

class Driven {
  constructor(driver, driverProcess, home, root) {
    Object.assign(this, { driver, driverProcess, home, root })
    this.start = this.files()
  }

  /** Also makes the test fail if something went wrong in the page without being seen. */
  async close({ keep = false } = {}) {
    const errors = await this.run(() => window.errors ?? []).catch(() => [])
    // Like a user. The driver alone can leave the app running, and the next one would wait for its data.
    await this.click('.window-buttons [title="Close"]').catch(() => {})
    await this.untilEnded().finally(() => this.driver.quit().catch(() => {}))
    this.driverProcess.kill()
    await sleep(windows ? 500 : 100)
    if (!keep) fs.rmSync(this.home, { recursive: true, force: true, maxRetries: 5 })
    assert.deepEqual(errors, [], 'errors in the page')
  }

  // Looking

  /** Runs a function inside the window. */
  run(fn, ...args) {
    return this.driver.executeScript(`return (${fn})(...arguments)`, ...args)
  }

  /** The middle of an element in real pixels, for `mouse`. */
  middle(selector) {
    return this.run((selector) => {
      const { x, y, width, height } = document.querySelector(selector).getBoundingClientRect()
      return [(x + width / 2) * devicePixelRatio, (y + height / 2) * devicePixelRatio]
    }, selector)
  }

  async until(check, what, timeout = 8000) {
    const end = Date.now() + timeout
    for (;;) {
      const value = await check()
      if (value) return value
      if (Date.now() > end) {
        if (windows) photograph(`failed-${what.replace(/\W+/g, '-').slice(-40)}`)
        throw new Error(`Waited too long for ${what}. The window shows:\n${await this.text('body')}`)
      }
      await sleep(20)
    }
  }

  untilEnded(timeout) {
    const ended = () =>
      this.run(() => true).then(
        () => false,
        () => true
      )
    return this.until(ended, 'the app to end', timeout)
  }

  has(selector) {
    return this.run((s) => document.querySelector(s) !== null, selector)
  }

  text(selector) {
    return this.run((s) => document.querySelector(s)?.innerText.trim() ?? null, selector)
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

  /** What the line at the top says. */
  status() {
    return this.run(() => document.querySelector('.status .now').textContent.trim())
  }

  says(text) {
    // "Undone: Tagged a.png" does not say that it is tagged.
    const says = (status) => status.includes(text) && status.includes('Undone') === text.startsWith('Undone')
    return this.until(async () => says(await this.status()), `the status "${text}"`)
  }

  /** The entries of the menu, each with its key. */
  menu() {
    return this.run(() =>
      [...document.querySelectorAll('.menu .item')].map((e) => e.innerText.replace(/\s+/g, ' ').trim())
    )
  }

  /** What the Export panel calls the new file. */
  newName() {
    return this.run(() => document.querySelector('[aria-label="Name of the new file"]').value)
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

  /** The colours that are really seen at these spots of the page. What an element holds may never be painted. */
  async painted(...spots) {
    return this.run(
      async (screen, spots) => {
        const bytes = Uint8Array.from(atob(screen), (c) => c.charCodeAt(0))
        const image = await createImageBitmap(new Blob([bytes]))
        const canvas = new OffscreenCanvas(image.width, image.height).getContext('2d')
        canvas.drawImage(image, 0, 0)
        const scale = image.width / innerWidth
        return spots.map(([x, y]) => [...canvas.getImageData(x * scale, y * scale, 1, 1).data.slice(0, 3)])
      },
      await this.driver.takeScreenshot(),
      spots
    )
  }

  /** Waits until this colour is painted in the middle of an element. */
  async waitForColour(wanted, selector) {
    let found
    const right = async () => {
      const middle = await this.run((s) => {
        const { left, top, width, height } = document.querySelector(s).getBoundingClientRect()
        return [left + width / 2, top + height / 2]
      }, selector)
      ;[found] = await this.painted(middle)
      return alike(found, wanted)
    }
    await this.until(right, 'the colour', 4000).catch(() => assert.deepEqual(found, wanted))
  }

  // Doing

  async click(selector, options = {}) {
    await this.#clickFound(() => this.driver.findElement(By.css(selector)), options)
  }

  /** A list that is just being read again can replace the element while it is looked for, or before it is clicked. */
  async #clickFound(find, options) {
    const click = async () => this.clickOn(await find(), options)
    await click().catch((e) => {
      if (e.name !== 'StaleElementReferenceError') throw e
      return click()
    })
  }

  async clickText(text, selector = 'button', options = {}) {
    const find = () =>
      this.run(
        (s, t) => [...document.querySelectorAll(s)].find((e) => e.innerText.trim() === t) ?? null,
        selector,
        text
      )
    await this.#clickFound(() => this.until(find, `the button "${text}"`), options)
  }

  async clickOn(element, { ctrl = false, shift = false, double = false, right = false } = {}) {
    // The driver for WebKit lets go of the left button after a right click, and then holds the right one for good.
    if (right && !windows) return this.run(rightClick, element)
    const actions = this.driver.actions()
    if (ctrl) actions.keyDown(Key.CONTROL)
    if (shift) actions.keyDown(Key.SHIFT)
    if (double) actions.doubleClick(element)
    else if (right) actions.contextClick(element)
    else actions.click(element)
    if (shift) actions.keyUp(Key.SHIFT)
    if (ctrl) actions.keyUp(Key.CONTROL)
    await this.until(
      () =>
        actions.perform().then(
          () => true,
          // It has only just appeared and has no place on the screen yet.
          (e) => {
            if (e.name !== 'ElementNotInteractableError') throw e
          }
        ),
      'something to click on'
    )
  }

  /** Chooses from the menu, whose entries may name a key too. */
  async choose(text) {
    const entry = (text) =>
      [...document.querySelectorAll('.menu .item')].find((e) => e.innerText.trim().startsWith(text)) ?? null
    await this.clickOn(await this.until(() => this.run(entry, text), text))
  }

  /** Opens the list of a setting and chooses from it. */
  async select(id, text) {
    await this.click(`#${id}`)
    await this.choose(text)
    await this.until(async () => !(await this.has('.menu')), 'the list to close')
  }

  /** What can be chosen for a setting. */
  async options(id) {
    await this.click(`#${id}`)
    await this.until(() => this.has('.menu'), `the options of ${id}`)
    const options = await this.menu()
    await this.closeMenu()
    return options
  }

  async closeMenu() {
    await this.key(Key.ESCAPE)
    await this.until(async () => !(await this.has('.menu')), 'the menu to close')
  }

  async openGrid() {
    await this.key('g')
    await this.until(() => this.has('.tile'), 'the grid')
  }

  /** Opens one of the pages of the settings. */
  async settings(page) {
    await this.click('[title="Settings"]')
    await this.clickText(page, 'dialog button')
  }

  async next(name, key = Key.ARROW_RIGHT) {
    await this.key(key)
    await this.waitForFile(name)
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
    await this.until(() => this.has(selector), selector)
    await this.click(selector)
    await this.driver.findElement(By.css(selector)).sendKeys(text)
  }

  async addTags(text) {
    await this.type('#tags', text + Key.ENTER)
    const last = text.split(',').at(-1).trim()
    const listed = (name) =>
      [...document.querySelectorAll('.tag')].some(
        (r) => r.querySelector('.name').textContent === name && /ock/.test(r.querySelector('.side').title)
      )
    await this.until(() => this.run(listed, last), `the tag ${last} in the list`)
    // Back to the shortcuts.
    await this.run(() => document.activeElement.blur())
  }

  // The folder

  /** Opens a folder like someone who pastes its path. */
  async openFolder(folder) {
    await this.click('[title="Workspace and folder"]')
    const field = await this.driver.findElement(By.css('[aria-label="Folder path"]'))
    await field.clear()
    await field.sendKeys(folder, Key.ENTER)
    await this.until(() => this.shows(folder), folder)
  }

  /** Whether this folder is open. The path itself can be shortened. */
  shows(folder) {
    return this.run((folder) => document.querySelector('header .path').title.startsWith(folder), folder)
  }

  /** Turns moving on. The folder chooser belongs to the system, so this sets it the way the app does. */
  async moveTo(folder) {
    await this.run(async (moveTo) => {
      const { invoke } = window.__TAURI_INTERNALS__
      const { workspace } = await invoke('boot')
      await invoke('save_workspace', { workspace: { ...workspace, moveTo, moveOn: true } })
    }, folder)
    await this.driver.navigate().refresh()
    await this.waitForText(`Move to ${path.basename(folder)}`)
  }

  read(name) {
    try {
      return fs.readFileSync(path.join(this.root, name), 'utf8')
    } catch (error) {
      if (error.code === 'ENOENT') return null
      // Windows is still removing it.
      if (error.code === 'EPERM' && windows) return undefined
      throw error
    }
  }

  bytes(name) {
    return fs.readFileSync(path.join(this.root, name))
  }

  files(folder = this.root) {
    return fs.readdirSync(folder, { recursive: true }).map(String).sort()
  }

  /** The files that were not there in the beginning. */
  added() {
    return this.files().filter((name) => !this.start.includes(name))
  }

  /** Waits until this has been saved. While it is written, the status has its name too. */
  async saved(what) {
    await this.says(`Saved ${what}`)
    return this.added()
  }

  async clickUndo() {
    await this.until(() => this.has('.status .undo:not(:disabled)'), 'something to undo')
    await this.click('.status .undo')
  }

  /** Takes back the only change. */
  async undo() {
    await this.clickUndo()
    await this.says('Undone')
    assert.deepEqual(this.files(), this.start)
  }

  async screenshot(file) {
    fs.writeFileSync(file, await this.driver.takeScreenshot(), 'base64')
  }
}

export { By, Key }

/** Whether two colours are the same to the eye. Screens and web views change them a little. */
export const alike = (a, b) => a.every((part, i) => Math.abs(part - b[i]) < 8)

/** The groups with their tags, as shown. */
export const listed = (app) =>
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
export async function same(app, wanted, read = listed) {
  const matches = async () => isDeepStrictEqual(await read(app), wanted)
  await app.until(matches, 'the list').catch(async () => assert.deepEqual(await read(app), wanted))
}
