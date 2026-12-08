import { describe, expect, it } from 'bun:test'
import { LAUB_GROUPS } from '../data/catalog/laub.generated'
import { laubCurve } from '../data/crops'
import { SEASONAL_PAR_HALF_WIDTH } from '../sim/pipeline'
import { rustLaubCurve, rustYieldConstants } from '../sim/rust-agro'
import type { LaubCropGroup, LaubCurve } from '../types/crop'

const GROUPS = Object.keys(LAUB_GROUPS) as LaubCropGroup[]

/** Written with a typographic apostrophe so a character outside ASCII crosses both ways */
const GROUP_NOTE =
  'No group in the meta-analysis holds this crop’s family, so it reads the nearest curve'

const plain = (value: unknown): unknown => JSON.parse(JSON.stringify(value))

const curves = (note: string | null): readonly (readonly [LaubCropGroup, LaubCurve])[] =>
  GROUPS.map((group) => [group, laubCurve(group, note)] as const)

/**
 * The Laub curve exists twice, `laubCurve` in `src/data/crops.ts` and `laub_curve` in
 * `crates/agv-agro/src/laub.rs` reached through `src/sim/rust-agro.ts`, and this holds the two to
 * the same curve until the catalog moves to the Rust and takes `laubCurve` with it.
 *
 * The band, central yield, estimate and land equivalent ratio sweeps that stood here left with
 * the TypeScript bodies they checked. `src/recommend/yield.ts` now calls the Rust, so each sweep
 * would compare the Rust with itself and pass for the wrong reason, the point
 * `src/sim/rust-geometry-parity.test.ts` makes about `runAnnualChain`. Their last run held the two
 * within 1e-15, the worst case 4.44e-16 on an estimate's upper bound, and the ratio exactly. The
 * crate's spec tests pin the numbers now, `yield.test.ts` and `shade-validation.test.ts` read them
 * through the wrappers, and `src/sim/core-wiring.test.ts` proves `estimateYield` reaches the core
 */
describe('the Laub curve, TypeScript against Rust', () => {
  it('names all nine groups', () => {
    expect(GROUPS).toHaveLength(9)
  })

  it('builds the same curve for every group, with and without a note', () => {
    for (const note of [null, GROUP_NOTE]) {
      for (const [group, curve] of curves(note)) {
        expect(rustLaubCurve(group, note), `${group} with note ${String(note)}`).toEqual(
          plain(curve) as LaubCurve,
        )
      }
    }
  })
})

/**
 * The bake writes the seasonal PAR band's half width into the raster's quality record from a copy
 * in `src/sim/pipeline.ts`, because its worker loads the physics alone, and this holds the copy to
 * the crate's `SEASONAL_PAR_HALF_WIDTH` as `yield_constants` answers it
 */
describe("the bake's seasonal PAR half width, TypeScript against Rust", () => {
  it("matches the crate's constant", () => {
    expect(SEASONAL_PAR_HALF_WIDTH).toBe(rustYieldConstants().seasonalParHalfWidth)
  })
})
