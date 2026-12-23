/**
 * Downloads the mpv player that the Windows version comes with, to src-tauri/mpv.
 *
 * It is the build that the mpv project attaches to its own release, checked against a fixed hash.
 */

import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'

const VERSION = 'v0.41.0'
const FILE = `mpv-${VERSION}-x86_64-w64-mingw32.zip`
const SHA256 = 'a49811c0752c108b8260636f9c6f6fcb97406641c98b30f1e7b500dfb20177de'

const target = path.resolve(import.meta.dirname, '../src-tauri/mpv')
if (fs.existsSync(path.join(target, 'mpv.exe'))) process.exit()

const response = await fetch(`https://github.com/mpv-player/mpv/releases/download/${VERSION}/${FILE}`)
if (!response.ok) throw new Error(`Could not download ${FILE}: ${response.status}`)
const zip = Buffer.from(await response.arrayBuffer())
const hash = createHash('sha256').update(zip).digest('hex')
if (hash !== SHA256) throw new Error(`${FILE} is not the expected file. Its SHA-256 is ${hash}.`)

fs.mkdirSync(target, { recursive: true })
const archive = path.join(target, FILE)
fs.writeFileSync(archive, zip)
// The tar that comes with Windows opens zip files too.
execFileSync(path.join(process.env.SystemRoot, 'System32/tar.exe'), ['-xf', archive, '-C', target], {
  stdio: 'inherit'
})
fs.rmSync(archive)
console.log(fs.readdirSync(target, { recursive: true }).join('\n'))
