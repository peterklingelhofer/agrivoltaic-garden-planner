import { describe, expect, it } from 'bun:test'
import type { Trapezoid } from '../types/crop'
import { trapezoidMembership } from './membership'

const shape = (a: number, b: number, c: number, d: number): Trapezoid<number> => ({
  absoluteMin: a,
  optimumMin: b,
  optimumMax: c,
  absoluteMax: d,
})

// the cycle, Koppen and ECOCROP memberships are the Rust's, tested in
// crates/agv-agro/tests/gates_spec.rs with the six cases this file held for them
describe('trapezoid membership', () => {
  it('is zero outside the absolute bounds and one across the optimum', () => {
    const shape10 = shape(10, 20, 30, 40)
    expect(trapezoidMembership(5, shape10)).toBe(0)
    expect(trapezoidMembership(45, shape10)).toBe(0)
    expect(trapezoidMembership(25, shape10)).toBe(1)
  })

  it('ramps linearly on both shoulders', () => {
    const shape10 = shape(10, 20, 30, 40)
    expect(trapezoidMembership(15, shape10)).toBeCloseTo(0.5)
    expect(trapezoidMembership(35, shape10)).toBeCloseTo(0.5)
  })

  it('always lands inside the unit interval', () => {
    const shape10 = shape(10, 20, 30, 40)
    for (let value = -20; value <= 60; value += 0.5) {
      const membership = trapezoidMembership(value, shape10)
      expect(membership).toBeGreaterThanOrEqual(0)
      expect(membership).toBeLessThanOrEqual(1)
    }
  })

  it('tolerates a degenerate shoulder', () => {
    expect(trapezoidMembership(15, shape(10, 10, 30, 40))).toBe(1)
    // a zero-width upper shoulder collapses to the plateau edge
    expect(trapezoidMembership(35, shape(10, 20, 40, 40))).toBe(1)
    expect(trapezoidMembership(40, shape(10, 20, 40, 40))).toBe(0)
  })
})
