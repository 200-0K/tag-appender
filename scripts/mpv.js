/**
 * Downloads the mpv player that the Windows version comes with, to src-tauri/mpv.
 *
 * It is the build that the mpv project attaches to its own release, checked against a fixed hash.
 */

import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import fs from 'node:fs'
import os from 'node:os'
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

const work = fs.mkdtempSync(path.join(os.tmpdir(), 'mpv-'))
try {
  const release = path.join(work, 'release.zip')
  fs.writeFileSync(release, zip)
  // The player is in a second zip inside the first one.
  const [inner] = unpack(release).filter((file) => file.endsWith('.zip'))
  const player = unpack(inner ?? release).find((file) => path.basename(file) === 'mpv.exe')
  if (!player) throw new Error(`There is no mpv.exe in ${FILE}.`)
  fs.cpSync(path.dirname(player), target, { recursive: true })
} finally {
  fs.rmSync(work, { recursive: true })
}
for (const file of files(target)) console.log(fs.statSync(file).size, path.relative(target, file))

/** Opens a zip next to itself and returns the files in it. The tar that comes with Windows can read them. */
function unpack(archive) {
  const to = `${archive}-files`
  fs.mkdirSync(to)
  const tar = path.join(process.env.SystemRoot, 'System32/tar.exe')
  execFileSync(tar, ['-xf', archive, '-C', to], { stdio: 'inherit' })
  return files(to)
}

function files(folder) {
  const all = fs.readdirSync(folder, { recursive: true, withFileTypes: true })
  return all.filter((f) => f.isFile()).map((f) => path.join(f.parentPath, f.name))
}
