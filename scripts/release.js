/**
 * Used by the release workflow.
 *
 * `configure` checks the version and writes release.json, the settings that only releases have.
 * `collect <from> <to>` gathers the installers and writes latest.json, where the app looks for updates.
 */

import fs from 'node:fs'
import path from 'node:path'

const { GITHUB_REPOSITORY, GITHUB_REF_NAME, GITHUB_REF_TYPE, PUBLIC_KEY, TAURI_SIGNING_PRIVATE_KEY } =
  process.env
const releases = `https://github.com/${GITHUB_REPOSITORY}/releases`

/** Which systems an installer updates. The first match counts. */
const PLATFORMS = [
  [/\.exe$/, ['windows-x86_64']],
  [/\.AppImage$/, ['linux-x86_64', 'linux-x86_64-appimage']],
  [/\.deb$/, ['linux-x86_64-deb']],
  [/\.app\.tar\.gz$/, ['darwin-aarch64', 'darwin-x86_64']]
]

function configure() {
  const version = fs.readFileSync('src-tauri/Cargo.toml', 'utf8').match(/^version = "(.+)"$/m)[1]
  if (GITHUB_REF_TYPE === 'tag' && GITHUB_REF_NAME !== `v${version}`) {
    throw new Error(`The tag is ${GITHUB_REF_NAME}, but src-tauri/Cargo.toml says ${version}.`)
  }
  const signed = PUBLIC_KEY && TAURI_SIGNING_PRIVATE_KEY
  if (!signed) console.log('::warning::There is no signing key, so this version will not update itself.')
  const updater = { pubkey: PUBLIC_KEY, endpoints: [`${releases}/latest/download/latest.json`] }
  const config = signed ? { bundle: { createUpdaterArtifacts: true }, plugins: { updater } } : {}
  fs.writeFileSync('release.json', JSON.stringify(config))
}

function collect(from, to) {
  fs.mkdirSync(to, { recursive: true })
  const found = fs.readdirSync(from, { recursive: true, withFileTypes: true }).filter((f) => f.isFile())
  const platforms = {}
  for (const file of found) {
    const source = path.join(file.parentPath, file.name)
    if (file.name.endsWith('.sig')) {
      const signature = fs.readFileSync(source, 'utf8')
      const signed = file.name.slice(0, -4)
      // GitHub replaces spaces in file names with dots.
      const url = `${releases}/download/${GITHUB_REF_NAME}/${signed.replaceAll(' ', '.')}`
      const [, names] = PLATFORMS.find(([pattern]) => pattern.test(signed)) ?? [null, []]
      for (const name of names) platforms[name] = { signature, url }
    } else {
      fs.copyFileSync(source, path.join(to, file.name.replaceAll(' ', '.')))
    }
  }
  if (Object.keys(platforms).length > 0) {
    const latest = { version: GITHUB_REF_NAME.slice(1), pub_date: new Date().toISOString(), platforms }
    fs.writeFileSync(path.join(to, 'latest.json'), JSON.stringify(latest, null, 2))
  }
  console.log(fs.readdirSync(to).join('\n'))
}

const [, , command, ...args] = process.argv
if (command === 'configure') configure()
else if (command === 'collect') collect(...args)
else throw new Error('Use configure or collect.')
