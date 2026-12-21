# PDF 2 Audio

Turns documents into audiobooks, entirely in your browser. Your files are never uploaded anywhere.

> **Rewrite in progress.** The original Django version is preserved under the `v1-django` tag.
> The plan for the new version is in [docs/design](docs/design/2026-12-21-browser-audiobook-design.md).

## Build it yourself

You need [Rust](https://rustup.rs), [wasm-pack](https://github.com/rustwasm/wasm-pack), Node 24+ and pnpm.

```sh
pnpm install
pnpm build        # compiles the core and writes the finished site to web/dist
pnpm preview      # serves web/dist at http://localhost:4173
pnpm test
```

`pnpm dev` starts a development server instead.

## More

- [Architecture decisions](docs/adr/README.md)
- [Contributing](CONTRIBUTING.md)
- [Security](SECURITY.md)

## License

[GPL-3.0-or-later](LICENSE)
