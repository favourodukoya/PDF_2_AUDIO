# 0003: Link the generated WebAssembly package

**Status:** accepted, 2026-12-21

## Context

`wasm-pack` writes an npm package to `crates/core-wasm/pkg`, which is not committed. As a pnpm workspace
member it broke fresh clones: pnpm installs dependencies before running any script, so the install
failed looking for a package that only the build script could create.

## Decision

Depend on it with `link:../crates/core-wasm/pkg`. A link can be created before its target exists.

## Consequences

- `pnpm install` and `pnpm build` work on a fresh clone, in that order.
- Type checking and web tests still need `pnpm build:wasm` to have run once.
