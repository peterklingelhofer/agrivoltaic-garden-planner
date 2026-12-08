/**
 * Fetching and instantiating the compiled cores, in a browser or a worker.
 *
 * Two files for the planner: the physics (`/agv-sim.wasm`), which the page's first paint waits on,
 * and the crop science (`/agv-agro.wasm`), which the page loads after that paint. Two, because the
 * first paint waits on the physics and nothing else: a single file carried the crop science's JSON
 * boundary too, which is most of its bytes. The bake's worker loads the physics alone. A third,
 * the game's rules (`/agv-game.wasm`), loads only when the game's page asks for it.
 *
 * On unless `VITE_RUST_CORE` is `off` (`rust-core-flag.ts`), which turns both off. Every loader
 * here resolves where a core is missing or broken, and what a null means is the caller's decision.
 * `awaitAgroCore` is the one exception, because it's the wait a computation holds on. A core that
 * loads and reports another build than this page's rejects, with a sentence that says to reload:
 *
 * - The fetch doesn't happen at all when the flag is off, because a 404 writes a console error
 *   on every page load and several e2e specs assert there are none. `stubUpstreams` learned that
 *   lesson for the example garden. This is the same lesson.
 * - The wasm is fetched from a URL, so the app's module graph never depends
 *   on a Rust toolchain having run. `bun run rust:wasm` puts both files in `public/`, and `bun run
 *   build` runs it first.
 * - A failure of any kind resolves to null, and null is no implementation at all: the TypeScript
 *   physics and crop science are gone, so `requirePhysicsCore` and `requireAgroCore` in `core.ts`
 *   refuse every computation until a core is installed.
 *
 * Each promise is cached, so a worker that runs twenty simulations instantiates once
 */

import {
  agroCore,
  type GameCore,
  installAgroCore,
  installGameCore,
  installPhysicsCore,
  requireAgroCore,
} from './core'
import { rustInstallStatic, type StaticTables } from './rust-agro'
import { type AgroCore, rustAgroCore, rustCore, type RustCore } from './rust-core'
import { rustCoreEnabled, type RustCoreEnv } from './rust-core-flag'

export { rustCoreEnabled, type RustCoreEnv }

/** Where `bun run rust:wasm` leaves the physics, relative to the served root */
export const RUST_CORE_URL = '/agv-sim.wasm'

/** And the crop science, the file the page fetches after its first paint */
export const RUST_AGRO_URL = '/agv-agro.wasm'

/** And the game's rules, which only the game's page fetches */
export const RUST_GAME_URL = '/agv-game.wasm'

let pending: Promise<RustCore | null> | null = null
let pendingAgro: Promise<AgroCore | null> | null = null
let pendingGame: Promise<GameCore | null> | null = null
/** The install of the tables an entry handed `ensureAgroCore`, which `awaitAgroCore` waits on too */
let pendingTables: Promise<void> | null = null

/**
 * The version of every export and every JSON field the three cores share with this bundle, which
 * each core answers through `agv_abi_version` (`WASM_ABI_VERSION` in `crates/agv-sim/src/lib.rs`).
 * Raise both with any change the other side would meet as stale or zeroed memory: an export that
 * gained a parameter, a field a core requires.
 *
 * The files keep their names across deploys while the bundle is content-hashed, and a page loaded
 * before a deploy can fetch a core built after it (the crop science after the first paint, the
 * bake's worker on its first simulation). A core from another build is refused here, with a
 * sentence the page can show, where the call would otherwise answer from the wrong layout
 */
export const WASM_ABI_VERSION = 1

/** Throws where `instance` reports another version than this bundle's, or none: a core older than the check */
export const requireMatchingBuild = (instance: WebAssembly.Instance, url: string): void => {
  const report = instance.exports.agv_abi_version
  const found = typeof report === 'function' ? Number(report()) : null
  if (found === WASM_ABI_VERSION) return
  const reports = found === null ? 'no version' : `version ${String(found)}`
  throw new Error(
    `${url} is from another build than this page: it reports ${reports} and the page needs version ${String(WASM_ABI_VERSION)}. Reload the page to load a matching pair.`,
  )
}

const instantiate = async (url: string): Promise<WebAssembly.Instance | null> => {
  let instance: WebAssembly.Instance
  try {
    const response = await fetch(url)
    if (!response.ok) return null
    /*
      `instantiateStreaming` needs `application/wasm`, and a dev server or a static host that
      guesses the type wrongly makes it throw something that reads like a compile failure. The
      buffer route is a byte or two slower and never lies about why it failed
    */
    const module = await WebAssembly.compile(await response.arrayBuffer())
    instance = await WebAssembly.instantiate(module, {})
  } catch {
    return null
  }
  requireMatchingBuild(instance, url)
  return instance
}

/**
 * The physics core, or null. Never retries, and rejects only for a core from another build than the
 * page's (`requireMatchingBuild`).
 *
 * Not retried because the two ways this returns null are a build without the wasm and a build
 * with a broken one, and neither improves on a second attempt within a session
 */
export const loadRustCore = (
  env: RustCoreEnv,
  url: string = RUST_CORE_URL,
): Promise<RustCore | null> => {
  if (!rustCoreEnabled(env)) return Promise.resolve(null)
  pending ??= instantiate(url).then((instance) => (instance === null ? null : rustCore(instance)))
  return pending
}

/** For tests, which need each case to start from nothing */
export const forgetRustCore = (): void => {
  pending = null
}

/** The crop-science core, or null, on the same terms as `loadRustCore` */
export const loadAgroCore = (
  env: RustCoreEnv,
  url: string = RUST_AGRO_URL,
): Promise<AgroCore | null> => {
  if (!rustCoreEnabled(env)) return Promise.resolve(null)
  pendingAgro ??= instantiate(url).then((instance) =>
    instance === null ? null : rustAgroCore(instance),
  )
  return pendingAgro
}

/** For tests, as `forgetRustCore` is */
export const forgetAgroCore = (): void => {
  pendingAgro = null
  pendingTables = null
}

/**
 * Load the physics core if this build asks for one, and install it for the rest of this module
 * graph.
 *
 * Called from two places, because there are two module graphs: `src/main.tsx` for the page and
 * `runSimulation` for the worker the bake runs in. A worker gets its own instance of every module
 * this one imports, so an install on the page is invisible inside it.
 *
 * Installs only on success, so a core a test put in place by hand is never quietly replaced with
 * nothing by a later call
 */
export const ensurePhysicsCore = async (
  env: RustCoreEnv,
  url: string = RUST_CORE_URL,
): Promise<void> => {
  const core = await loadRustCore(env, url)
  if (core !== null) installPhysicsCore(core)
}

/**
 * Load the crop-science core if this build asks for one, and install it for the rest of this
 * module graph, on the terms `ensurePhysicsCore` keeps. The page's two entries call it after their
 * first paint, and the bake's worker never does.
 *
 * `tables` loads what the coarse calls read, and they're installed into the core right after it,
 * each time this is given them. It's a parameter because the catalog and the rules come from
 * `src/data`, which `src/sim` may not import, so the entry that ranks crops passes its own
 * loaders. A failure here still resolves, because the crop science stands without the tables:
 * every coarse call then refuses, by name
 */
export const ensureAgroCore = (
  env: RustCoreEnv,
  url: string = RUST_AGRO_URL,
  tables?: () => Promise<StaticTables>,
): Promise<void> => {
  const installed = (async (): Promise<void> => {
    const core = await loadAgroCore(env, url)
    if (core === null) return
    installAgroCore(core)
    if (tables === undefined) return
    try {
      rustInstallStatic(await tables())
    } catch {
      // a loader that failed reports itself where the app reads it, and "install_static first"
      // names what a coarse call is missing
    }
  })()
  // held from the call on, so a wait that starts while the core is still on its way waits for
  // these tables too
  if (tables !== undefined) pendingTables = installed
  return installed
}

/**
 * The crop-science core, once it's installed: at once where it already is, after the load in
 * flight where an entry started one, and after a load of its own where none did. Rejects with
 * `requireAgroCore`'s refusal where the core never loads.
 *
 * What a computation holds on where it can run before the page's load lands. `resolveSite` in
 * `src/data/site.ts` holds every site lookup on it beside the lookup's requests, so the water index
 * never runs ahead of the core, and every ranking, season and balance reads a resolved site. The
 * sources ledger and the water panel's standing notes need no site, so they hold on it themselves.
 * It waits for the tables an entry handed `ensureAgroCore` as well, installed or refused, so a
 * resolved site means a core with its tables and a coarse call never meets an empty install. A
 * core a test or a script installed by hand is used as it is and nothing is fetched
 */
export const awaitAgroCore = async (
  env: RustCoreEnv,
  url: string = RUST_AGRO_URL,
): Promise<AgroCore> => {
  if (agroCore() === null) await ensureAgroCore(env, url)
  await pendingTables
  return requireAgroCore()
}

/**
 * The game core, or null, on the same terms as `loadRustCore`. Its exports are the crop
 * science's three, so `rustAgroCore` reads it
 */
export const loadGameCore = (
  env: RustCoreEnv,
  url: string = RUST_GAME_URL,
): Promise<GameCore | null> => {
  if (!rustCoreEnabled(env)) return Promise.resolve(null)
  pendingGame ??= instantiate(url).then((instance) =>
    instance === null ? null : rustAgroCore(instance),
  )
  return pendingGame
}

/** For tests, as `forgetRustCore` is */
export const forgetGameCore = (): void => {
  pendingGame = null
}

/**
 * Load the game core if this build asks for one, and install it for the rest of this module graph,
 * on the terms `ensurePhysicsCore` keeps. Only the game's page calls it, so the planner never
 * fetches the file and its first paint waits on nothing here
 */
export const ensureGameCore = async (
  env: RustCoreEnv,
  url: string = RUST_GAME_URL,
): Promise<void> => {
  const core = await loadGameCore(env, url)
  if (core !== null) installGameCore(core)
}
