import { describe, expect, it } from 'bun:test'
import { PEST_YIELD_LOSS_AT_FULL_PRESSURE, pestYieldLoss } from './pests'

// the pressure, the dilution and the suppression a rule gives are the Rust's, tested in
// crates/agv-agro/tests/simulation_spec.rs with the ten cases this file held for them
describe('pests press on what is planted around a bed', () => {
  it('takes a declared, unsourced share of the harvest at full pressure', () => {
    expect(PEST_YIELD_LOSS_AT_FULL_PRESSURE.provenance).toBe('unsourced')
    expect(pestYieldLoss(1 as never)).toBeCloseTo(PEST_YIELD_LOSS_AT_FULL_PRESSURE.value, 5)
    expect(pestYieldLoss(0 as never)).toBe(0)
  })
})
