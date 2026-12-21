# 0002: Put the text engine in Rust, compiled to WebAssembly

**Status:** accepted, 2026-12-21

## Context

Reading untrusted documents and splitting them into speakable sentences is the part most likely to
meet hostile input, and the part with the most edge cases.

## Decision

Write it as `crates/core`, a plain Rust library that knows nothing about browsers. `crates/core-wasm`
is a thin wrapper that exposes it to JavaScript.

## Consequences

- The core can be unit tested, property tested and fuzzed natively, without a browser.
- The same code could run on a server later.
- Contributors need a Rust toolchain, and the wrapper has to be rebuilt when the core changes.
