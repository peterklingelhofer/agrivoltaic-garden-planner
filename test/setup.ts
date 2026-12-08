/**
 * Preloaded before every test file, by the `preload` key in `bunfig.toml`.
 *
 * This is the bun replacement for what `vitest.setup.ts` and the `define` block in
 * `vitest.config.ts` did between them: install the compiled physics and crop-science cores, and
 * put the agent flag in place. Bun runs a preload once per isolated test file, which is the same
 * guarantee vitest's `setupFiles` gave, so nothing here may assume it runs only once.
 *
 * Every numeric path in `src/sim` goes through the physics core and every crop-science figure
 * through the crop-science core, with no TypeScript implementation behind either, and
 * `requirePhysicsCore` and `requireAgroCore` refuse outright. So a suite without the wasm can't test
 * either at all, and this fails loudly, all at once, so three hundred tests don't each report a
 * missing core as one confusing assertion at a time. The page loads the crop science after its
 * first paint, and a suite has no paint to wait for, so both go in here, before any test module
 * is imported.
 *
 * Running the tests needs a Rust toolchain. `bun run rust:wasm` is the whole of it, it takes under
 * a second after the first build, and `bun run test` runs it first so nobody has to know
 */
import { readFileSync } from 'node:fs'
import { mock } from 'bun:test'
import { agentEnabled } from '../src/agent/flag'
import { HAVE_MODEL } from '../src/agent/model-presence'
import { loadStaticTables } from '../src/data/static-tables'
import { installAgroCore, installPhysicsCore } from '../src/sim/core'
import { rustInstallStatic } from '../src/sim/rust-agro'
import { rustAgroCore, rustCore } from '../src/sim/rust-core'

/*
  Keeps the native ONNX runtime out of the test process when there's nothing for it to run.

  `src/agent/embedding.ts` does `await import('@huggingface/transformers')`. That package exports a
  `node` condition and a `default` one. Bun takes `node`, which `dlopen`s `onnxruntime-node` and
  `sharp`. Vite takes `default`, which is `transformers.web.js` on WASM, and the web build is what
  ships. So the native runtime was loaded only by the test process, and it's what crashed it: a
  test worker segfaulted at the same address in `agent-waiting.test.tsx` on two of seventeen full
  runs, taking every unfinished file with it, and bun's own crash report names a native addon.

  Without the weights there is no model to run either way, so the web build is a strictly better
  thing to load: it matches production and it opens no native library. With them the native build
  stays, because that is what `holdout-two` and `holdout-three` embed against.

  Note what this does NOT cover. Both builders have the weights: GitHub CI fetches them, and so
  does Cloudflare Workers Builds, because `build:deploy` runs `fetch-agent-model` before the suite
  and that script writes to `models/` at the repo root, which is the path `HAVE_MODEL` reads. So
  the redirect below is a local-clone convenience, and what actually protects the deploy gate is
  the other half of the fix: `agent-waiting.test.tsx` and `agent-composer.test.tsx` refusing the
  module outright, which holds whether the weights are there or not. The twenty clean runs that
  measured the fix were made on a machine that HAS the weights, so they speak to the builders'
  configuration directly.

  A resolver plugin was tried first and doesn't work: its `setup` runs and its `onResolve` is
  never called for a bare node_modules specifier. `mock.module` is what bun honors here
*/
if (!HAVE_MODEL) {
  /*
    Awaited here, outside the factory: a factory that returns a promise isn't honored,
    and the native build loads anyway. This one was measured directly
  */
  const web = await import(
    `${process.cwd()}/node_modules/@huggingface/transformers/dist/transformers.web.js`
  )
  mock.module('@huggingface/transformers', () => web)
}
/*
  The same literal the app build injects, so a component test sees the flag the browser would.
  Vite substitutes `__AGENT_ENABLED__` textually. There's no bundler here, so it has to be a real
  global, which is what the bare identifier resolves to anyway. Unit tests of the RULE itself call
  `agentEnabled` directly and ignore this
*/
;(globalThis as { __AGENT_ENABLED__?: boolean }).__AGENT_ENABLED__ = agentEnabled({
  VITE_AGENT: process.env.VITE_AGENT,
  DEV: true,
})

/*
  React reports an error a boundary has ALREADY caught to `reportError`, so that a browser's error
  console still shows it. Bun treats an unhandled report as a failed test, and jsdom absorbs it into
  a window error event, which is why only the DOM-less scene run trips over this. `SceneBoundary`
  swallowing an IBL subtree that the fake WebGL context can't draw is the behavior
  `scene.test.tsx` exists to check, so the report always prints. It's not thrown

  Unconditional, so both halves of the suite behave the same way. Bun ships a `reportError` that
  rethrows and jsdom ships one that doesn't, and which of the two a file got would otherwise
  depend on whether it ran under `test:dom` or `test:scene`
*/
globalThis.reportError = (error: unknown): void => {
  process.stderr.write(`caught by an error boundary: ${String(error)}\n`)
}

const WASM = 'target/wasm32-unknown-unknown/release/agv_web.wasm'
const AGRO_WASM = 'target/wasm32-unknown-unknown/release/agv_agro_web.wasm'

/** A built core's instance, or the refusal that names the file and the command that builds it */
const instantiate = async (path: string, what: string): Promise<WebAssembly.Instance> => {
  let bytes: Buffer
  try {
    bytes = readFileSync(path)
  } catch (cause) {
    throw new Error(
      `the ${what} core isn't built: ${path} is missing. Run \`bun run rust:wasm\`, which builds both cores. There's no TypeScript ${what} for the suite to fall back to`,
      { cause },
    )
  }
  return WebAssembly.instantiate(await WebAssembly.compile(bytes), {})
}

/*
  This is a top-level await. It's meaningfully different from `beforeAll`: a preload is
  evaluated before the test module is imported, but `beforeAll` hooks run after that import.
  Several suites compute physics at module scope to build a fixture, so with a hook they failed on
  the import line with a missing core, before a single test had run
*/
installPhysicsCore(rustCore(await instantiate(WASM, 'physics')))
installAgroCore(rustAgroCore(await instantiate(AGRO_WASM, 'crop science')))
/*
  The tables the plan, the season and the ranking's fine calls read, from the app's own modules,
  installed after the crop-science core as `ensureAgroCore` installs them when it's given its
  `tables`. They live in the core's memory, so a test that installs a core of its own and asks it
  for a plan installs them into that one too, and a test that ranks another catalog installs that
*/
rustInstallStatic(await loadStaticTables())
