import type { Trapezoid } from '../types/crop'
import type { Fraction } from '../types/units'

/**
 * The ECOCROP membership functions the climate gate scores a crop with are
 * `crates/agv-agro/src/stages/membership.rs`, tested in `crates/agv-agro/tests/gates_spec.rs`. The
 * trapezoid stays here as well, because the pair engine (`compatibility.ts`) reads two crops' pH
 * windows through it, and ports with that engine
 */

/**
 * Classic ECOCROP piecewise-linear trapezoid: 0 outside the absolute bounds,
 * ramping to 1 across the optimum plateau
 */
export const trapezoidMembership = <T extends number>(value: T, shape: Trapezoid<T>): Fraction => {
  const { absoluteMin, optimumMin, optimumMax, absoluteMax } = shape
  if (value <= absoluteMin || value >= absoluteMax) return 0 as Fraction
  if (value >= optimumMin && value <= optimumMax) return 1 as Fraction
  if (value < optimumMin) {
    const span = optimumMin - absoluteMin
    return (span <= 0 ? 1 : (value - absoluteMin) / span) as Fraction
  }
  const span = absoluteMax - optimumMax
  return (span <= 0 ? 1 : (absoluteMax - value) / span) as Fraction
}
