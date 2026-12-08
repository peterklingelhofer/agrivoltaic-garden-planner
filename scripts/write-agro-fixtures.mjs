/**
 * Writes the JSON fixtures that `crates/agv-agro/tests/types_spec.rs` holds the Rust types to.
 * Each one is a value the app itself builds, written as `JSON.stringify` writes it, so the mirrors
 * in `crates/agv-agro/src/types/` are checked against what the TypeScript sends. Derived, never
 * edited by hand: rerun this after a change to a type or to anything it reads
 *
 *     bun scripts/write-agro-fixtures.mjs
 *
 *   site.json          `siteFixture()` from `src/recommend/testkit.ts`
 *   plot.json          the temperate example garden's `design.plot`, through `decodeEnvelope`, the
 *                      restore path `src/state/example.ts` loads it by
 *   bed-light.json     `bedLightFixture('bed-a', 0.72)` from the testkit
 *   season-light.json  `seasonLightFor` over ramps, that bed light, the fixture site and the 20th
 *                      percentile, the pair `src/recommend/suggest.test.ts` builds
 *
 * The restore recomputes each array's derived metrics in the physics core, so the wasm has to be
 * built first, as for the test suite: `bun run rust:wasm`. The crop-science core and its tables
 * go in beside it, as the test preload installs them, so a value this writes from the crop science
 * finds its core
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
// bun, because the app's modules import without file extensions, which plain Node can't resolve
import { loadCropCatalog } from '../src/data/crops.ts'
import { loadStaticTables } from '../src/data/static-tables.ts'
import { seasonLightFor } from '../src/recommend/stages/light-gate.ts'
import { bedLightFixture, siteFixture } from '../src/recommend/testkit.ts'
import { installAgroCore, installPhysicsCore } from '../src/sim/core.ts'
import { rustInstallStatic } from '../src/sim/rust-agro.ts'
import { rustAgroCore, rustCore } from '../src/sim/rust-core.ts'
import { decodeEnvelope } from '../src/state/persist.ts'

const ROOT = new URL('..', import.meta.url)
const OUT = 'crates/agv-agro/tests/fixtures/'
const WASM = 'target/wasm32-unknown-unknown/release/agv_web.wasm'
const AGRO_WASM = 'target/wasm32-unknown-unknown/release/agv_agro_web.wasm'
const EXAMPLE = 'public/data/example-garden-temperate.json'

const read = (path, encoding) => readFileSync(new URL(path, ROOT), encoding)

const instantiate = async (path, what) => {
  let bytes
  try {
    bytes = read(path)
  } catch (cause) {
    throw new Error(`the ${what} core isn't built: ${path} is missing. Run \`bun run rust:wasm\``, {
      cause,
    })
  }
  return WebAssembly.instantiate(await WebAssembly.compile(bytes), {})
}
installPhysicsCore(rustCore(await instantiate(WASM, 'physics')))
installAgroCore(rustAgroCore(await instantiate(AGRO_WASM, 'crop science')))
rustInstallStatic(await loadStaticTables())

const envelope = decodeEnvelope(read(EXAMPLE, 'utf8'))
if (!envelope.ok) throw new Error(`${EXAMPLE} can't be restored: ${envelope.reason}`)
const { design, dropped } = envelope.decoded
if (dropped.length > 0 || design.plot === null) {
  throw new Error(
    `${EXAMPLE} restored without its plot or with fields dropped: ${dropped.join(', ')}`,
  )
}

const ramps = (await loadCropCatalog()).find((crop) => crop.id === 'ramps')
if (ramps === undefined) throw new Error('the catalog has no ramps to build season-light.json for')

const site = siteFixture()
const light = bedLightFixture('bed-a', 0.72)
const fixtures = {
  'site.json': site,
  'plot.json': design.plot,
  'bed-light.json': light,
  'season-light.json': seasonLightFor(ramps, light, site, 20),
}

mkdirSync(new URL(OUT, ROOT), { recursive: true })
for (const [name, value] of Object.entries(fixtures)) {
  writeFileSync(new URL(`${OUT}${name}`, ROOT), `${JSON.stringify(value, null, 2)}\n`)
}
console.log(`${OUT} written: ${Object.keys(fixtures).join(', ')}`)
