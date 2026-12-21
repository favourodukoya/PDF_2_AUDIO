export type Core = typeof import('@pdf2audio/core-wasm')

let loading: Promise<Core> | undefined

/**
 * Loads the Rust core. Every caller shares one instance.
 *
 * `wasmSource` is only needed outside a browser, where the .wasm file can't be fetched by URL.
 */
export function loadCore(wasmSource?: BufferSource | URL): Promise<Core> {
  loading ??= initialize(wasmSource).catch((error: unknown) => {
    // Forget the failure so a dropped connection doesn't break the app until reload.
    loading = undefined
    throw error
  })
  return loading
}

async function initialize(wasmSource?: BufferSource | URL): Promise<Core> {
  const core = await import('@pdf2audio/core-wasm')
  await core.default(wasmSource && { module_or_path: wasmSource })
  return core
}
