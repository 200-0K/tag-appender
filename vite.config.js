import { svelte } from '@sveltejs/vite-plugin-svelte'
import fs from 'node:fs'
import path from 'node:path'
import { defineConfig } from 'vite'

/**
 * What the PDF reader fetches while it runs: the character tables of East Asian fonts, the standard fonts, and the
 * decoders for scanned pages. Without them, such pages stay empty. Scripts in a PDF never run, so their engine is
 * left out, like the slow decoders for old web views.
 */
function pdfFiles() {
  const from = path.join(import.meta.dirname, 'node_modules/pdfjs-dist')
  return {
    name: 'pdf-files',
    apply: 'build',
    generateBundle() {
      for (const folder of ['cmaps', 'standard_fonts', 'wasm', 'iccs']) {
        for (const name of fs.readdirSync(path.join(from, folder))) {
          if (/^quickjs|nowasm/.test(name)) continue
          const source = fs.readFileSync(path.join(from, folder, name))
          this.emitFile({ type: 'asset', fileName: `pdf/${folder}/${name}`, source })
        }
      }
    }
  }
}

export default defineConfig({
  plugins: [svelte(), pdfFiles()],
  clearScreen: false,
  server: { port: 5173, strictPort: true, watch: { ignored: ['**/target/**'] } },
  build: { target: 'es2023', chunkSizeWarningLimit: 2500 }
})
