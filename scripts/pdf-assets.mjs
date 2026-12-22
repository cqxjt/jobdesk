import { cpSync, mkdirSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { join, dirname } from 'node:path'
const root = dirname(dirname(fileURLToPath(import.meta.url)))
const src = join(root, 'node_modules', 'pdfjs-dist')
const dest = join(root, 'public', 'pdf')
mkdirSync(dest, { recursive: true })
for (const folder of ['cmaps', 'standard_fonts', 'wasm', 'iccs', 'LICENSE']) {
  cpSync(join(src, folder), join(dest, folder), { recursive: true })
}
