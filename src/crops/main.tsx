import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import '../index.css'
import './crops.css'
import { loadStaticTables } from '../data/static-tables'
import { ensureAgroCore, RUST_AGRO_URL } from '../sim/rust-core-load'
import { ErrorBoundary } from '../ui/ErrorBoundary'
import { CropFinder } from './CropFinder'

/*
  The finder ranks crops and looks places up, both of them crop science, and draws no scene, so it
  loads the crop-science core the way the planner's page does, right after the first render with
  its tables after it, and never the physics. `resolveSite` holds the lookup on the core
  (`awaitAgroCore`), and the ranking reads the site the lookup resolved
*/
const host = document.getElementById('crops-root')
if (host) {
  createRoot(host).render(
    <StrictMode>
      <ErrorBoundary
        label="Crop finder"
        testId="panel-crops-failed"
        note="Reload the page: the address bar holds your place and your answers."
      >
        <CropFinder />
      </ErrorBoundary>
    </StrictMode>,
  )
  void ensureAgroCore(import.meta.env, RUST_AGRO_URL, loadStaticTables)
}
