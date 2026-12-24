// Temporary: the real version 2.3.2 gets this version through its own update button.
import { execFileSync, spawn } from 'node:child_process'
import fs from 'node:fs'
import http from 'node:http'
import path from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { photograph } from './app.js'
import { collect } from '../scripts/release.js'

const { LOCALAPPDATA, APPDATA, SETUP } = process.env
const ps = (script) => execFileSync('powershell', ['-NoProfile', '-Command', script]).toString().trim()
const until = async (check, what, seconds = 120) => {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(500)) {
    const value = await check()
    if (value) return value
  }
  photograph(`failed-${what}`)
  throw new Error(`Waited too long for ${what}`)
}

// The files as the release has them.
fs.mkdirSync('fake', { recursive: true })
fs.copyFileSync(SETUP, path.join('fake', path.basename(SETUP)))
for (const name of ['x.AppImage', 'x.deb', 'x.dmg']) fs.writeFileSync(`fake/${name}`, 'x')
fs.rmSync('served', { recursive: true, force: true })
collect('fake', 'served')
console.log(fs.readFileSync('served/latest.yml', 'utf8'))
const server = http.createServer((request, answer) => {
  const file = path.join('served', decodeURIComponent(request.url.split('?')[0]))
  console.log('asked for', request.url, fs.existsSync(file))
  if (!fs.existsSync(file)) return answer.writeHead(404).end()
  answer.writeHead(200, { 'Content-Length': fs.statSync(file).size })
  fs.createReadStream(file).pipe(answer)
})
await new Promise((done) => server.listen(8123, '127.0.0.1', done))

execFileSync('v2-setup.exe', ['/S'])
const v2 = path.join(LOCALAPPDATA, 'Programs', 'tag-appender')
console.log('version 2 is in', v2, fs.existsSync(path.join(v2, 'tag-appender.exe')))
console.log('it asks:', fs.readFileSync(path.join(v2, 'resources', 'app-update.yml'), 'utf8'))
fs.writeFileSync(
  path.join(v2, 'resources', 'app-update.yml'),
  'provider: generic\nurl: http://127.0.0.1:8123\nupdaterCacheDirName: tag-appender-updater\n'
)
// Settings of version 2, with a workspace and a list.
const pictures = path.resolve('v2-pictures')
fs.mkdirSync(pictures, { recursive: true })
fs.writeFileSync(path.join(pictures, 'a.txt'), 'cat, dog')

const old = spawn(path.join(v2, 'tag-appender.exe'), ['--remote-debugging-port=9333'], {
  detached: true,
  stdio: 'ignore'
})
old.unref()
const page = await until(
  () =>
    fetch('http://127.0.0.1:9333/json')
      .then((r) => r.json())
      .then((all) => all.find((p) => p.type === 'page'))
      .catch(() => null),
  'version 2'
)
const socket = new WebSocket(page.webSocketDebuggerUrl)
await new Promise((done) => (socket.onopen = done))
let id = 0
const run = (expression) =>
  new Promise((done) => {
    const own = ++id
    const listen = (e) => {
      const m = JSON.parse(e.data)
      if (m.id !== own) return
      socket.removeEventListener('message', listen)
      done(m.result?.result?.value)
    }
    socket.addEventListener('message', listen)
    socket.send(
      JSON.stringify({ id: own, method: 'Runtime.evaluate', params: { expression, returnByValue: true } })
    )
  })
await sleep(4000)
console.log('its settings:', fs.readdirSync(path.join(APPDATA, 'tag-appender')).join(', '))
const config = path.join(APPDATA, 'tag-appender', 'config.json')
console.log('config.json:', fs.existsSync(config) ? fs.readFileSync(config, 'utf8').slice(0, 600) : 'none')
await run(
  `window.seen = []; window.api.onUpdateStatus((s, d) => window.seen.push(s + ' ' + (d?.error ?? '')))`
)
await run(`document.querySelector('[title^="Check for updates"]').click()`)
await until(async () => /downloaded|error/.test((await run(`window.seen.join('|')`)) ?? ''), 'the download')
console.log(
  'version 2 says:',
  await run(`window.seen.filter((s) => !s.startsWith('download-progress')).join('|')`)
)
photograph('v2-downloaded')
console.log(
  'its message:',
  await run(`document.body.innerText.match(/Update Downloaded[^]*?(?=\\n\\n|$)/)?.[0]`)
)
await run(`window.api.quitAndInstall()`)
await sleep(8000)
photograph('v2-installer')
console.log(
  ps(
    `Get-CimInstance Win32_Process | Where-Object { $_.Name -like '*etup*' -or $_.Name -like '*tag*appender*' } | Select-Object Name, CommandLine | Format-List`
  )
)
// Through the installer like a user, with Enter.
ps(
  `Add-Type -AssemblyName System.Windows.Forms; $w = New-Object -ComObject WScript.Shell; foreach ($i in 1..6) { [void]$w.AppActivate('Tag Appender Setup'); Start-Sleep -Milliseconds 400; [System.Windows.Forms.SendKeys]::SendWait('{ENTER}'); Start-Sleep 5 }`
)
photograph('v2-after')
const program = path.join(LOCALAPPDATA, 'Tag Appender', 'tag-appender.exe')
console.log(
  'version 3 is there:',
  fs.existsSync(program),
  ' version 2 still there:',
  fs.existsSync(path.join(v2, 'tag-appender.exe'))
)
if (
  !ps(
    `Get-Process tag-appender -ErrorAction SilentlyContinue | Where-Object Path -eq '${program}' | Select-Object -ExpandProperty Id`
  )
) {
  console.log('(it was not started by the installer)')
  spawn(program, { detached: true, stdio: 'ignore' }).unref()
}
await sleep(8000)
photograph('v3-first-start')
console.log(ps(`Get-Process tag-appender | Select-Object Id, MainWindowTitle, Path | Format-List`))
console.log(
  'shortcuts:',
  ps(
    `Get-ChildItem ([Environment]::GetFolderPath('Desktop')), "$env:APPDATA/Microsoft/Windows/Start Menu/Programs" -Recurse -Filter *ppender*.lnk | Select-Object -ExpandProperty FullName`
  )
)
console.log('config.json unchanged:', fs.existsSync(config))
process.exit()
