import { describe, expect, it } from 'bun:test'
import { glassReflectance } from './glass'
import { cosDeg } from './math'

// the angle of incidence in degrees and the share the glass sends back there, from the `GLASS`
// table of `crates/agv-sim/src/pv/glass.rs`
const GLASS: readonly (readonly [number, number])[] = [
  [0, 0.023193612302699],
  [15, 0.023247531994982],
  [30, 0.024228472230843],
  [45, 0.030423466396761],
  [60, 0.060573897051576],
  [70, 0.130922360904877],
  [80, 0.340103113589012],
  [85, 0.575542857736107],
  [89, 0.893573149768508],
]

describe('glassReflectance', () => {
  it("sends back what the electricity chain's glass does", () => {
    for (const [angleDeg, sentBack] of GLASS) {
      expect(Math.abs(glassReflectance(cosDeg(angleDeg)) - sentBack), `${angleDeg}`).toBeLessThan(
        1e-12,
      )
    }
    // edge-on, everything goes back
    expect(glassReflectance(0)).toBe(1)
  })
})
