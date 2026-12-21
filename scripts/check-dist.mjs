// Fails the build when web/dist could not be served correctly by Cloudflare Pages.
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { join, relative, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

/** Cloudflare Pages rejects a deployment containing any file larger than this. */
export const MAX_FILE_BYTES = 25 * 1024 * 1024

const REQUIRED_HEADERS = [
  'Cross-Origin-Opener-Policy: same-origin',
  'Cross-Origin-Embedder-Policy: credentialless',
]

export function checkDist(dir) {
  if (!existsSync(dir)) return { problems: [`${dir} does not exist`], largest: undefined }

  const files = readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => {
      const full = join(entry.parentPath, entry.name)
      return { path: relative(dir, full).split(sep).join('/'), bytes: statSync(full).size }
    })
    .sort((a, b) => b.bytes - a.bytes)
  const paths = new Set(files.map((file) => file.path))
  const problems = []

  if (!paths.has('index.html')) problems.push('index.html is missing')
  if (!files.some((file) => file.path.endsWith('.wasm'))) problems.push('no .wasm file was emitted')

  if (paths.has('_headers')) {
    const headers = readFileSync(join(dir, '_headers'), 'utf8')
    for (const header of REQUIRED_HEADERS) {
      if (!headers.includes(header)) problems.push(`_headers does not set "${header}"`)
    }
  } else {
    problems.push('_headers is missing')
  }

  for (const file of files) {
    if (file.bytes > MAX_FILE_BYTES) {
      problems.push(`${file.path} is ${file.bytes} bytes, over the ${MAX_FILE_BYTES} byte limit`)
    }
  }

  return { problems, largest: files[0] }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { problems, largest } = checkDist(fileURLToPath(new URL('../web/dist', import.meta.url)))
  if (problems.length > 0) {
    for (const problem of problems) console.error(`dist: ${problem}`)
    process.exit(1)
  }
  console.log(`dist OK, largest file: ${largest.path} (${(largest.bytes / 1024).toFixed(1)} KiB)`)
}
