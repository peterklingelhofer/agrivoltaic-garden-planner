import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'
import App from './App.tsx'
import { loadStaticTables } from './data/static-tables'
import { ensureAgroCore, ensurePhysicsCore, RUST_AGRO_URL } from './sim/rust-core-load'
import { useAppStore } from './state/store'
import { ErrorBoundary, Failed } from './ui/ErrorBoundary'

/*
  The physics is awaited, because nothing can compute physics while the fetch is in flight, so a
  frame rendered before this resolves is a frame whose scene asks `spaPosition` where the sun is
  and gets a refusal. The cost is one fetch of about 31 kB compressed, in parallel with the
  JavaScript that is already loading.

  The crop science is the second file, `/agv-agro.wasm`, fetched right after the first render and
  never awaited here: it's about 266 kB compressed, and the first paint waits on the physics and
  nothing else. Its tables go in after it. Nothing computes crop science ahead of it: every
  crop-science figure the page shows reads a resolved site, `resolveSite` holds each lookup on the
  core (`awaitAgroCore`), and the two readers that need no site, the sources ledger and the water
  panel's standing notes, wait on the core themselves.

  The worker installs its own physics, because a Worker has its own module graph and can't be
  handed a `WebAssembly.Instance` through `postMessage`, and never the crop science, since the
  bake needs none. See `src/sim/core.ts`
*/
// the store, for a probe script or a devtools console on a local build: the e2e suite and the
// persona driver can only read the DOM, and a question like "how long are the previewed rows"
// has no element to ask
if (import.meta.env.DEV || location.hostname === 'localhost') {
  Object.assign(globalThis, { __agvStore: useAppStore })
}
const host = document.getElementById('root')
if (host) {
  void ensurePhysicsCore(import.meta.env).then(
    () => {
      // the boundaries inside `App` cover the canvas and each panel. This one covers the toolbar, the
      // plan strip, the print sheet and the app's own hooks, which would otherwise fail to a blank
      // page
      createRoot(host).render(
        <StrictMode>
          <ErrorBoundary label="Agrivoltaic garden planner" testId="panel-app-failed">
            <App />
          </ErrorBoundary>
        </StrictMode>,
      )
      void ensureAgroCore(import.meta.env, RUST_AGRO_URL, loadStaticTables)
    },
    // a core from another build than this page: the boundary says to reload, and why behind its fold
    (error: unknown) => {
      createRoot(host).render(
        <ErrorBoundary label="Agrivoltaic garden planner" testId="panel-app-failed">
          <Failed error={error} />
        </ErrorBoundary>,
      )
    },
  )
}
