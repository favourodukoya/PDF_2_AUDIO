import { useEffect, useState } from 'react'
import { loadCore } from './core/loadCore'

type CoreStatus =
  | { state: 'loading' }
  | { state: 'ready'; version: string }
  | { state: 'failed'; message: string }

export default function App() {
  const [core, setCore] = useState<CoreStatus>({ state: 'loading' })

  useEffect(() => {
    loadCore().then(
      (module) => setCore({ state: 'ready', version: module.coreVersion() }),
      (error: unknown) =>
        setCore({ state: 'failed', message: error instanceof Error ? error.message : String(error) }),
    )
  }, [])

  return (
    <main>
      <h1>PDF 2 Audio</h1>
      <p role="status">
        {core.state === 'loading' && 'Loading the core…'}
        {core.state === 'ready' && `Core v${core.version} is running`}
        {core.state === 'failed' && `The core failed to load: ${core.message}`}
      </p>
      <p>Multithreading: {window.crossOriginIsolated ? 'available' : 'unavailable'}</p>
    </main>
  )
}
