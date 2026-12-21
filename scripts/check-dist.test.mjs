import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, rmSync, truncateSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { afterEach, beforeEach, test } from 'node:test'
import { MAX_FILE_BYTES, checkDist } from './check-dist.mjs'

const HEADERS = `/*
  Cross-Origin-Opener-Policy: same-origin
  Cross-Origin-Embedder-Policy: credentialless
`

let dir

function write(path, content = 'x') {
  const full = join(dir, path)
  mkdirSync(dirname(full), { recursive: true })
  writeFileSync(full, content)
  return full
}

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'check-dist-'))
  write('index.html')
  write('_headers', HEADERS)
  write('assets/core.wasm', 'xx')
})

afterEach(() => rmSync(dir, { recursive: true, force: true }))

test('accepts a complete build and reports its largest file', () => {
  const report = checkDist(dir)
  assert.deepEqual(report.problems, [])
  assert.equal(report.largest.path, '_headers')
})

test('reports a missing build folder', () => {
  assert.match(checkDist(join(dir, 'nope')).problems[0], /does not exist/)
})

test('reports each required file that is missing', () => {
  rmSync(join(dir, 'index.html'))
  rmSync(join(dir, 'assets/core.wasm'))
  const { problems } = checkDist(dir)
  assert.equal(problems.length, 2)
  assert.match(problems.join('\n'), /index\.html/)
  assert.match(problems.join('\n'), /\.wasm/)
})

test('reports a headers file without cross-origin isolation', () => {
  write('_headers', '/*\n  X-Content-Type-Options: nosniff\n')
  assert.equal(checkDist(dir).problems.length, 2)
})

test('allows a file at the size limit and rejects one byte more', () => {
  const big = write('assets/big.bin')
  truncateSync(big, MAX_FILE_BYTES)
  assert.deepEqual(checkDist(dir).problems, [])
  truncateSync(big, MAX_FILE_BYTES + 1)
  assert.match(checkDist(dir).problems[0], /assets\/big\.bin/)
})
