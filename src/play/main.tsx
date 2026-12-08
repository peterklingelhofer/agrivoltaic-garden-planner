import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import '../index.css'
import './play.css'
import { loadStaticTables } from '../data/static-tables'
import {
  ensureAgroCore,
  ensureGameCore,
  ensurePhysicsCore,
  RUST_AGRO_URL,
} from '../sim/rust-core-load'
import { resetAppStore, stopPersisting, useAppStore } from '../state/store'
import { ErrorBoundary, Failed } from '../ui/ErrorBoundary'
import { gameEnabled } from './flag'
import { PlayPage } from './PlayPage'

/*
  The planner's store keeps its design in this origin's localStorage, under the planner's key, and
  writes it back after every edit. This page draws the game's garden through that store, so the
  store's writes are turned off here before anything touches it: the garden a visitor keeps in the
  planner is never replaced by the game's plot. The game's own save has keys of its own, in `save.ts`
*/
stopPersisting()

/*
  The scene asks the physics where the sun is, so the page waits on it before it renders, as the
  planner's page does. The crop science, the game's rules and the crop catalog the scene's plants
  take their shapes from load right after the first render. The lookup holds on the crop science,
  and the garden on the rules
*/
const host = document.getElementById('play-root')
if (host && !gameEnabled(import.meta.env)) {
  // a build without the flag has no such page, and the dev server serves every page there is
  createRoot(host).render(
    <main className="play-column">
      <p className="notice notice-idle">
        The garden game runs in builds made with VITE_GAME=on. Start the dev server with bun run
        dev:game to play it.
      </p>
    </main>,
  )
} else if (host) {
  // the store as the planner starts it, without the planner's garden it read from this browser
  resetAppStore()
  void ensurePhysicsCore(import.meta.env).then(
    () => {
      createRoot(host).render(
        <StrictMode>
          <ErrorBoundary
            label="Garden game"
            testId="panel-play-failed"
            note="Reload the page: the garden is saved after every morning."
          >
            <PlayPage />
          </ErrorBoundary>
        </StrictMode>,
      )
      void ensureAgroCore(import.meta.env, RUST_AGRO_URL, loadStaticTables)
      void ensureGameCore(import.meta.env)
      void useAppStore.getState().loadCatalog()
    },
    // a core from another build than this page: the boundary says to reload, and why behind its fold
    (error: unknown) => {
      createRoot(host).render(
        <ErrorBoundary
          label="Garden game"
          testId="panel-play-failed"
          note="Reload the page: the garden is saved after every morning."
        >
          <Failed error={error} />
        </ErrorBoundary>,
      )
    },
  )
}
