/** A server in the place of GitHub offers a new version. Only builds for tests ask it. */

import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import fs from 'node:fs'
import http from 'node:http'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { setTimeout as sleep } from 'node:timers/promises'
import { openApp, photograph } from './app.js'
import { png } from './samples.js'

const windows = process.platform === 'win32'
const files = { 'a.png': png(64, 48) }

/** Offers this version with this file, which can arrive as something else. */
async function offer(version, file, arrives = file) {
  const server = http.createServer((request, answer) => {
    if (request.url === '/file') return answer.end(arrives)
    const address = `http://${request.headers.host}/file`
    const digest = `sha256:${createHash('sha256').update(file).digest('hex')}`
    const name = `Tag.Appender_${version}_x64-setup.exe`
    const assets = [{ name, size: file.length, digest, browser_download_url: address }]
    answer.end(JSON.stringify({ tag_name: `v${version}`, assets }))
  })
  await new Promise((done) => server.listen(0, '127.0.0.1', done))
  process.env.TAG_APPENDER_RELEASES = `http://127.0.0.1:${server.address().port}/newest`
  return server
}

const button = (app, text) =>
  app.run((text) => [...document.querySelectorAll('button')].some((b) => b.textContent.trim() === text), text)

describe('a new version', () => {
  let app, server
  before(async () => {
    server = await offer('99.0.0', Buffer.from('the new version'), Buffer.from('something else!'))
    app = await openApp({ files })
  })
  after(async () => {
    await app.close()
    server.close()
  })

  it('is offered at the start', async () => {
    await app.until(() => button(app, 'Update to 99.0.0'), 'the offer')
  })

  it('is installed by the app, or by hand where the app cannot do it', async () => {
    await app.clickText('Update to 99.0.0')
    await app.until(
      () => button(app, windows ? 'Update and restart' : 'Open the download page'),
      'the button'
    )
  })

  it('is refused if the download is not what was published', { skip: !windows }, async () => {
    await app.clickText('Update and restart')
    await app.until(
      async () => (await app.text('body')).includes('The download arrived damaged.'),
      'the message'
    )
    await app.until(() => button(app, 'Update and restart'), 'the button to come back')
  })
})

describe('an older version', () => {
  it('is not offered', async () => {
    const server = await offer('2.3.2', Buffer.from('old'))
    const app = await openApp({ files })
    try {
      await app.click('[title^="Settings"]')
      await app.clickText('Check for updates')
      await app.until(
        async () => (await app.text('body')).includes('This is the newest version.'),
        'the answer'
      )
    } finally {
      await app.close()
      server.close()
    }
  })
})

/** Installs the app on this computer, so it only runs with SETUP, the path of an installer. */
describe('an installed copy', { skip: !windows || !process.env.SETUP }, () => {
  it('installs the new version and opens it with the same data', { timeout: 240000 }, async () => {
    const folder = path.join(process.env.LOCALAPPDATA, 'Tag Appender')
    const program = path.join(folder, 'tag-appender.exe')
    const player = path.join(folder, 'mpv', 'mpv.exe')
    execFileSync(process.env.SETUP, ['/S'])
    const size = fs.statSync(player).size

    const server = await offer('99.0.0', fs.readFileSync(process.env.SETUP))
    const app = await openApp({ files, program })
    const running = () => {
      const query = `Get-CimInstance Win32_Process -Filter "Name = 'tag-appender.exe'" | Select-Object ProcessId, ExecutablePath, CommandLine | ConvertTo-Json -Compress`
      const text = execFileSync('powershell', ['-NoProfile', '-Command', query]).toString().trim()
      return text ? [JSON.parse(text)].flat() : []
    }
    const [old] = running()
    // Something that only the installer can bring back.
    fs.writeFileSync(player, 'old')

    await app.until(() => button(app, 'Update to 99.0.0'), 'the offer')
    await app.clickText('Update to 99.0.0')
    await app.until(() => button(app, 'Update and restart'), 'the button')
    await app.clickText('Update and restart')
    await app.untilEnded(120000)
    photograph('updating')

    let now
    for (const end = Date.now() + 90000; Date.now() < end; await sleep(500)) {
      now = running().find((p) => p.ProcessId !== old.ProcessId)
      if (now) break
    }
    assert.ok(now, 'the new version runs')
    await sleep(5000)
    photograph('updated')
    process.kill(now.ProcessId)
    server.close()
    app.driverProcess.kill()

    assert.equal(now.ExecutablePath.toLowerCase(), program.toLowerCase())
    assert.ok(now.CommandLine.includes(`--data=${path.join(app.home, 'data')}`), now.CommandLine)
    assert.equal(fs.statSync(player).size, size, 'the installer has put its files there')
  })
})
