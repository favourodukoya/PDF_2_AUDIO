import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { beforeEach, expect, test, vi } from 'vitest'

const wasmPath = createRequire(import.meta.url).resolve('@pdf2audio/core-wasm/core_bg.wasm')
const wasmBytes = readFileSync(wasmPath)

beforeEach(() => {
  vi.resetModules()
})

test('exposes the version of the Rust core', async () => {
  const { loadCore } = await import('./loadCore')

  const core = await loadCore(wasmBytes)

  expect(core.coreVersion()).toMatch(/^\d+\.\d+\.\d+$/)
})

test('initializes the module once, however many callers ask for it', async () => {
  const { loadCore } = await import('./loadCore')

  const first = loadCore(wasmBytes)
  const second = loadCore(wasmBytes)

  expect(second).toBe(first)
  await first
})

test('allows a retry after a failed load', async () => {
  const { loadCore } = await import('./loadCore')
  const corrupt = new Uint8Array([0, 1, 2, 3])

  await expect(loadCore(corrupt)).rejects.toThrow()

  const core = await loadCore(wasmBytes)
  expect(core.coreVersion()).toBeTruthy()
})
