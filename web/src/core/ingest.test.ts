import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import type { ParsedDocument } from '@pdf2audio/core-wasm'
import { beforeAll, expect, test } from 'vitest'
import { type Core, loadCore } from './loadCore'

const wasmPath = createRequire(import.meta.url).resolve('@pdf2audio/core-wasm/core_bg.wasm')
const encode = (text: string) => new TextEncoder().encode(text)

let core: Core

beforeAll(async () => {
  core = await loadCore(readFileSync(wasmPath))
})

test('turns a file into typed chapters and sentences', () => {
  const document = core.ingest(encode('# Book\n\n## One\n\n"Hi," she said.'), 'book.md')

  expect(document).toEqual({
    title: 'Book',
    language: 'en',
    cover: null,
    chapters: [
      {
        index: 0,
        title: 'One',
        skip: null,
        sentences: [
          { id: 0, text: 'One', kind: 'heading', skip: null },
          { id: 1, text: '"Hi,"', kind: 'dialogue', skip: null },
          { id: 2, text: 'she said.', kind: 'body', skip: null },
        ],
      },
    ],
  } satisfies ParsedDocument)
})

test('explains what is wrong with a file it cannot read', () => {
  expect(() => core.ingest(encode(' '), 'empty.txt')).toThrow(
    expect.objectContaining({ code: 'no_text', message: expect.any(String) }),
  )
})

test('recognizes a PDF so the app can hand it to its own reader', () => {
  expect(core.detectFormat(encode('%PDF-1.7'))).toBe('pdf')
})
