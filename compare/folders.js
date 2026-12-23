// Real photos up front and many empty files behind them, so that both the pictures and the numbers count.
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
const [, , root, ...sizes] = process.argv
const kinds = ['jpg', 'jpg', 'mp3', 'pdf', 'psd', 'jpg', 'jpg', 'webp', 'mp4', 'png']
fs.mkdirSync(root, { recursive: true })
execFileSync('magick', ['-size', '4000x3000', 'plasma:fractal', '-quality', '90', `${root}/photo.jpg`], { stdio: 'inherit' })
for (const size of sizes.map(Number)) {
  const folder = `${root}/${size}`
  fs.mkdirSync(folder)
  for (let i = 0; i < 40; i++) fs.copyFileSync(`${root}/photo.jpg`, `${folder}/A_${String(i).padStart(3, '0')}.jpg`)
  for (let i = 40; i < size; i++) fs.closeSync(fs.openSync(`${folder}/IMG_${String(i).padStart(7, '0')}.${kinds[i % 10]}`, 'w'))
  console.log(folder, fs.readdirSync(folder).length)
}
