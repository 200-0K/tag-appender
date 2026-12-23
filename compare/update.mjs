// node compare/update.mjs <package of the next version>   with APP set to the installed app
import http from 'node:http'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { execFileSync } from 'node:child_process'
import { openApp } from '../e2e/app.js'
import { png } from '../e2e/samples.js'

const windows = process.platform === 'win32'
const file = process.argv[2]
const good = fs.readFileSync(file)
const signature = fs.readFileSync(file + '.sig', 'utf8')
const bad = Buffer.from(good)
bad[bad.length >> 1] ^= 1
let body = bad
const wait = (ms) => new Promise((r) => setTimeout(r, ms))
const platforms = Object.fromEntries(
  ['linux-x86_64', 'linux-x86_64-deb', 'windows-x86_64'].map((k) => [k, { signature, url: 'http://127.0.0.1:8123/package' }])
)
http
  .createServer((q, r) =>
    r.end(q.url === '/latest.json' ? JSON.stringify({ version: '3.0.1', platforms, pub_date: new Date().toISOString() }) : body)
  )
  .listen(8123)

const shell = (script) => execFileSync('powershell', ['-NoProfile', '-Command', script]).toString().trim()
const apps = () =>
  windows
    ? shell(`Get-CimInstance Win32_Process -Filter "Name='tag-appender.exe'" | ForEach-Object { "$($_.ProcessId) $($_.CommandLine)" }`)
    : execFileSync('sh', ['-c', 'ps -eo pid,args | grep "[/]tag-appender " | grep -v node || true']).toString().trim()
const players = () => (windows ? shell('@(Get-Process mpv -ErrorAction SilentlyContinue).Count') : '-')

const home = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'update ')), 'with space')
const video = fs.readFileSync(path.join(import.meta.dirname, '../e2e/media/old.avi'))
const app = await openApp({ home, files: { 'a.png': png() } })
const other = path.join(home, 'other folder')
fs.mkdirSync(other)
fs.writeFileSync(path.join(other, 'video.avi'), video)
try {
  await app.openFolder(other)
  await app.waitForFile('video.avi')
  await app.addTags('kept')
  await wait(1500)
  console.log('players while it plays:', players())
  await app.click('[title="Settings"]')
  await app.waitForText('3.0.1 is available', 'dialog')
  await app.clickText('Update and restart')
  await app.waitForText('signature', '.toast')
  console.log('changed package:', (await app.text('.toast')).trim())
  body = good
  const before = apps()
  console.log('before:', before)
  await app.clickText('Update and restart')
  for (let i = 0; i < 120; i++) {
    await wait(500)
    const now = apps()
    if (now && now.split(' ')[0] !== before.split(' ')[0]) break
  }
  await wait(6000)
  console.log('after: ', apps())
  console.log('players:', players())
  if (windows) {
    console.log('version:', shell(`(Get-Item '${process.env.APP}').VersionInfo.ProductVersion`))
    shell(`Add-Type -AssemblyName System.Windows.Forms, System.Drawing
      $a = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
      $p = New-Object System.Drawing.Bitmap $a.Width, $a.Height
      [System.Drawing.Graphics]::FromImage($p).CopyFromScreen($a.Location, [System.Drawing.Point]::Empty, $a.Size)
      $p.Save('${path.resolve('update.png')}')`)
  }
  console.log('data folder:', fs.readdirSync(path.join(home, 'data')).join(' '))
  const where = path.dirname(path.resolve(process.env.APP))
  console.log('data next to the app:', fs.readdirSync(where).filter((f) => /\.(db|lock)/.test(f)).join(' ') || 'none')
} catch (e) {
  console.log(String(e).slice(0, 800))
  process.exitCode = 1
} finally {
  const pid = apps().split(' ')[0]
  if (pid) process.kill(Number(pid))
  await wait(800)
  const { DatabaseSync } = await import('node:sqlite')
  const db = new DatabaseSync(path.join(home, 'data', 'tag-appender.db'))
  console.log('workspaces:', JSON.stringify(db.prepare('SELECT * FROM workspace').all()))
  await app.close({ keep: true })
  process.exit()
}
