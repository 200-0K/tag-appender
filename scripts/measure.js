/**
 * Measures the real app with a folder: node scripts/measure.js <folder> [more folders]
 * Set APP to a release build. Prints one line of JSON per folder.
 */

import { execFileSync } from 'node:child_process'
import path from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { openApp } from '../e2e/app.js'

const windows = process.platform === 'win32'
const middle = (numbers) => numbers.sort((a, b) => a - b)[numbers.length >> 1]
const number = (text) => Number(text.replaceAll(',', ''))

/** Memory of the app and every process it started, in MB. Shared memory counts once per process. */
function memory(app) {
  const parts = {}
  if (windows) {
    const script =
      'Get-CimInstance Win32_Process | ForEach-Object { "$($_.ProcessId) $($_.ParentProcessId) $($_.WorkingSetSize) $($_.PrivatePageCount) $($_.Name)" }'
    const all = execFileSync('powershell', ['-NoProfile', '-Command', script])
      .toString()
      .trim()
      .split(/\r?\n/)
    const list = all.map((l) => l.match(/^(\d+) (\d+) (\d+) (\d+) (.*)$/).slice(1))
    const mine = new Set(list.filter((p) => p[4] === 'tag-appender.exe').map((p) => p[0]))
    for (let grown = true; grown;) {
      grown = false
      for (const [id, parent] of list) if (mine.has(parent) && !mine.has(id)) grown = !!mine.add(id)
    }
    for (const [id, , , own, name] of list) if (mine.has(id)) parts[name] = (parts[name] ?? 0) + own / 2 ** 20
  } else {
    const all = execFileSync('ps', ['-eo', 'rss,comm']).toString().split('\n')
    for (const line of all) {
      const [, rss, name] = line.match(/^\s*(\d+) (tag-appender|WebKit(?:Web|Network)Process?.*)$/) ?? []
      if (name) parts[name] = (parts[name] ?? 0) + rss / 1024
    }
  }
  return Object.fromEntries(Object.entries(parts).map(([name, mb]) => [name, Math.round(mb)]))
}

for (const folder of process.argv.slice(2)) {
  const tags = Array.from({ length: 40 }, (_, i) => ({ name: `tag${i}` }))
  const workspaces = [{ id: 'default', name: 'Default', dir: path.resolve(folder), currentProfile: null }]
  const started = Date.now()
  const app = await openApp({
    folder,
    args: [],
    data: {
      'tags.ta': JSON.stringify({ tags, groups: [], version: 2 }),
      'config.json': JSON.stringify({ workspaces, activeWorkspaceId: 'default' })
    }
  })
  const result = { folder: path.basename(folder), window_ms: Date.now() - started }
  try {
    const status = () => app.text('.progress')
    await app.until(() => app.title(), 'the first file', 60000)
    result.usable_ms = Date.now() - started
    await app.until(async () => /left|All done/.test(await status()), 'the whole folder', 60000)
    result.all_ms = Date.now() - started
    result.files = number((await status()).match(/of ([\d,]+) tagged/)[1])

    await sleep(1500)
    const next = []
    for (let i = 0; i < 12; i++) {
      next.push(
        await app.run(
          () =>
            new Promise((done) => {
              const name = () => document.querySelector('.title b').textContent
              const before = name()
              const start = performance.now()
              document.querySelector('[aria-label="Next"]').click()
              const look = () =>
                name() !== before ? done(performance.now() - start) : requestAnimationFrame(look)
              requestAnimationFrame(look)
            })
        )
      )
      await sleep(80)
    }
    result.next_ms = { median: Math.round(middle(next)), max: Math.round(Math.max(...next)) }

    // From one end of the list to the other, until the rows are on the screen.
    result.jump_ms = Math.round(
      await app.run(
        () =>
          new Promise((done) => {
            const list = document.querySelector('.files')
            const start = performance.now()
            const first = document.querySelector('.row')?.textContent
            list.scrollTop = list.scrollHeight
            const look = () =>
              document.querySelector('.row')?.textContent !== first
                ? done(performance.now() - start)
                : requestAnimationFrame(look)
            requestAnimationFrame(look)
          })
      )
    )
    await sleep(400)
    result.last = await app.run(() => [...document.querySelectorAll('.row .text')].at(-1).innerText.trim())
    result.memory_mb = memory(app)
  } finally {
    await app.close()
  }
  console.log(JSON.stringify(result))
}
