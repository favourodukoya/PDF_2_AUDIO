# Contributing

## Setup

Follow the build steps in the [README](README.md). After changing anything under `crates/`, run
`pnpm build:wasm` so the web app picks it up.

## Before opening a pull request

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
pnpm build
pnpm --filter web lint
pnpm test
```

CI runs the same checks, along with WebAssembly tests, coverage, dependency audits and a minute of
fuzzing per target. Fuzzing needs Linux or macOS and a nightly compiler:

```sh
cargo install cargo-fuzz
cd crates/core
cargo +nightly fuzz run any_file     # or: archives
```

If it finds a crash, add the input as a test in `crates/core/tests/formats/hostile.rs` with the fix.

## Conventions

- Write the failing test first. Every bug fix comes with a test that reproduces the bug.
- Comments explain why the code is the way it is, not what it does.
- Document parsing belongs in `crates/core`, where it can be tested without a browser.
- Decisions that are expensive to reverse get a short record in [docs/adr](docs/adr/README.md).
