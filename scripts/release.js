/**
 * Publishes a version once it is on master, see .github/workflows/ci.yml.
 *
 * `check` tells whether this commit is a new version. `publish <folder>` makes its page on GitHub, with the installers
 * that are somewhere in the folder.
 *
 * The version is the one in src-tauri/Cargo.toml, and its part of CHANGELOG.md says what is new.
 */

import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'

const { GITHUB_REF, GITHUB_REPOSITORY, GITHUB_SHA } = process.env
const version = fs.readFileSync('src-tauri/Cargo.toml', 'utf8').match(/^version = "(.+)"$/m)[1]
const tag = `v${version}`

/** What each system needs, and what to do with it. */
const DOWNLOADS = [
  [
    /-setup\.exe$/,
    'Windows 10 or 11',
    'Run it. If Windows warns, choose **More info**, then **Run anyway**.'
  ],
  [/\.AppImage$/, 'Linux', 'Allow it to run as a program, then open it.'],
  [/\.deb$/, 'Debian, Ubuntu', 'Install it with your package manager.'],
  [/\.dmg$/, 'macOS', 'Open it. Allow the first start in System Settings, under **Privacy & Security**.']
]

function changes() {
  const parts = fs.readFileSync('CHANGELOG.md', 'utf8').split(/^## /m)
  const own = parts.find((part) => part.split(/\r?\n/, 1)[0] === version)
  const text = own?.slice(version.length).trim()
  if (!text) throw new Error(`CHANGELOG.md does not say what is new in ${version}.`)
  return text
}

function check() {
  changes()
  const isOut = () => execFileSync('git', ['ls-remote', '--tags', 'origin', `refs/tags/${tag}`]).length > 0
  console.log(`release=${GITHUB_REF === 'refs/heads/master' && !isOut()}`)
}

/** Where version 2 for Windows looks for a new version. */
function forVersion2(file) {
  const content = fs.readFileSync(file)
  const sha512 = createHash('sha512').update(content).digest('base64')
  const name = path.basename(file)
  return `version: ${version}
files:
  - url: ${name}
    sha512: ${sha512}
    size: ${content.length}
path: ${name}
sha512: ${sha512}
releaseDate: '${new Date().toISOString()}'
`
}

/** Gathers what belongs to the release in a new folder, and returns the files with the text for the page. */
export function collect(from, to) {
  fs.mkdirSync(to)
  const found = fs.readdirSync(from, { recursive: true }).map((name) => path.join(from, name))
  const rows = DOWNLOADS.map(([pattern, system, how]) => {
    const [file, ...more] = found.filter((f) => pattern.test(f))
    if (!file || more.length > 0)
      throw new Error(`There must be one file for ${system}, not ${more.length + !!file}.`)
    // GitHub does not keep spaces in names.
    const name = path.basename(file).replaceAll(' ', '.')
    fs.copyFileSync(file, path.join(to, name))
    if (name.endsWith('.exe')) fs.writeFileSync(path.join(to, 'latest.yml'), forVersion2(path.join(to, name)))
    return `| ${system} | [${name}](https://github.com/${GITHUB_REPOSITORY}/releases/download/${tag}/${name}) | ${how} |`
  })
  const page = `${changes()}

## Download

Have version 3 already? It shows a button when this version is there.

| System | File | To install |
| --- | --- | --- |
${rows.join('\n')}

The Windows version comes with the video player [mpv](https://github.com/mpv-player/mpv/releases), which has its source there.
`
  return { page, files: fs.readdirSync(to).map((name) => path.join(to, name)) }
}

function publish(from) {
  const { page, files } = collect(from, 'release')
  // It stays a draft, which nobody sees, until every file is there.
  const args = [
    'release',
    'create',
    tag,
    ...files,
    '--target',
    GITHUB_SHA,
    '--title',
    `Tag Appender ${version}`
  ]
  execFileSync('gh', [...args, '--notes-file', '-'], { input: page, stdio: ['pipe', 'inherit', 'inherit'] })
}

const [, script, command, ...args] = process.argv
if (script && path.resolve(script) === import.meta.filename) {
  if (command === 'check') check()
  else if (command === 'publish') publish(...args)
  else throw new Error('Use check or publish.')
}
