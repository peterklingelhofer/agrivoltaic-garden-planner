import { describe, expect, it } from 'bun:test'
import { hourlySeriesOf, rustWaterConstants, rustWindSpeedAt2m } from '../sim/rust-agro'
import type { TmySeries } from '../types/weather'
import { measuredYearFixture } from './testkit'
import { TMY_WIND_HEIGHT_M, windSpeedAt2m } from './water'

/**
 * `windSpeedAt2m` goes through `ln`, which the wasm takes from compiler-builtins' libm and Bun from
 * the platform's, so the two can part in the last bits. Measured at a tolerance of zero it came out
 * exact on every speed and height below. The figure is the one pinned when the module's other libm
 * calls were held here too, the smallest power of ten above their worst gap
 */
const TOLERANCE = 1e-14

/** A year on a clock that keeps a zone, as `resolveSite` stamps it */
const zoned = (weather: TmySeries, timezone: string, utcOffsetHours: number): TmySeries => ({
  ...weather,
  timezone,
  utcOffsetHours,
})

const NEW_YORK_YEAR = zoned(measuredYearFixture().weather, 'America/New_York', -5)

const plain = (value: unknown): unknown => JSON.parse(JSON.stringify(value))

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

interface Gap {
  readonly worst: number
  readonly at: string
}

/**
 * The largest gap between two answers' numbers, relative above a magnitude of 1 and absolute
 * below it, over every pair. A string, a flag, a key or a length that differs fails on the spot,
 * because a tolerance only covers the last digits of a number
 */
const worstGap = (pairs: Iterable<readonly [string, unknown, unknown]>): Gap => {
  let worst = 0
  let at = 'nowhere'
  const walk = (a: unknown, b: unknown, path: string): void => {
    if (typeof a === 'number' && typeof b === 'number') {
      const gap = Math.abs(a - b) / Math.max(1, Math.abs(a), Math.abs(b))
      if (!(gap <= worst)) {
        worst = Number.isNaN(gap) ? Number.POSITIVE_INFINITY : gap
        at = `${path}: TypeScript ${String(a)}, Rust ${String(b)}`
      }
      return
    }
    if (Array.isArray(a) && Array.isArray(b)) {
      expect(b.length, path).toBe(a.length)
      a.forEach((value, index) => {
        walk(value, b[index], `${path}[${String(index)}]`)
      })
      return
    }
    if (isRecord(a) && isRecord(b)) {
      expect(Object.keys(b).sort(), path).toEqual(Object.keys(a).sort())
      for (const key of Object.keys(a)) walk(a[key], b[key], `${path}.${key}`)
      return
    }
    expect(b, path).toBe(a)
  }
  for (const [label, typescript, rust] of pairs) walk(plain(typescript), rust, label)
  return { worst, at }
}

/** One function's answers on both sides held to `tolerance`, naming the worst gap if it fails */
const holds = (
  name: string,
  pairs: Iterable<readonly [string, unknown, unknown]>,
  tolerance: number,
): void => {
  const gap = worstGap(pairs)
  expect(gap.worst, `${name} at ${gap.at}`).toBeLessThanOrEqual(tolerance)
}

/**
 * The wind profile exists twice, `windSpeedAt2m` in `src/data/water.ts` and `wind_speed_at_2m` in
 * `crates/agv-agro/src/water/` reached through `src/sim/rust-agro.ts`, and this holds the two to
 * the same answer, with the height they read, until the rain stage's port takes the TypeScript
 * with its loop. The hours a year crosses with are checked here too, since every water call that
 * reads a year sends them.
 *
 * The sweeps of every other water function left with the TypeScript bodies they checked.
 * `src/data/water.ts` now calls the Rust, so each sweep would compare the Rust with itself and pass
 * for the wrong reason, the point `src/sim/rust-geometry-parity.test.ts` makes about
 * `runAnnualChain`. Their last run held the daily weather, both reference ET methods, the balance,
 * the limitation, the calendar, the crop coefficient, the bands and every sentence and constant to
 * the bit, but for five calls through libm that parted by at most 2.2e-15, on extraterrestrial
 * radiation at latitude 64. The crate's spec tests in `crates/agv-agro/tests/water_spec.rs` and the
 * call tests in `json.rs` pin the numbers now, `src/recommend/water.test.ts` and
 * `src/ui/water.test.tsx` read them through the wrappers, and `src/sim/core-wiring.test.ts` proves
 * `runWaterBalance` reaches the core
 */
describe('the water boundary, TypeScript against Rust', () => {
  it('sends each hour with its clock offset, daylight saving included', () => {
    const offsets = new Set(hourlySeriesOf(NEW_YORK_YEAR).offsetMinutes)
    expect([...offsets].sort((a, b) => a - b)).toEqual([-300, -240])
  })

  it('agrees on the wind profile and the height it reads', () => {
    expect(TMY_WIND_HEIGHT_M).toBe(rustWaterConstants().tmyWindHeightM)
    holds(
      'windSpeedAt2m',
      [0, 0.5, 2, 3.7, 12.25].flatMap((speed) =>
        [2, 2.5, 10, 50].map(
          (height) =>
            [
              `${String(speed)} m/s at ${String(height)} m`,
              windSpeedAt2m(speed, height),
              rustWindSpeedAt2m(speed, height),
            ] as const,
        ),
      ),
      TOLERANCE,
    )
  })
})
