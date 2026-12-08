import { describe, expect, it } from 'bun:test'
import { approxKwh, approxPercent, money } from './coach'

// the number words stay TypeScript, held to the Rust's by `constants-parity.test.ts`. A season's
// line is the Rust's `season_line`, tested in `crates/agv-agro/tests/season_spec.rs` with the five
// cases this file held for it

/**
 * Money is the one figure in this mode nobody can check against their own garden, so it says only
 * as much as the benchmark behind it supports and rounds where it stops supporting it
 */
describe("money, said as loosely as it's known", () => {
  // the runtime's own en-US format, which is what the suite and the browsers under test run in
  it('rounds to two figures so a guess never reads as a quote', () => {
    expect(money(4712, 'USD')).toBe('$4,700')
    expect(money(5981.44, 'USD')).toBe('$6,000')
    expect(money(365.76, 'USD')).toBe('$370')
    expect(money(14.3, 'USD')).toBe('$14')
  })

  it('separates thousands and never shows cents', () => {
    expect(money(1_234_567, 'USD')).toBe('$1,200,000')
    expect(money(0, 'USD')).toBe('$0')
    expect(money(Number.NaN, 'USD')).toBe('$0')
  })

  it('writes a typed currency in its own symbol, to the same two figures', () => {
    expect(money(4712, 'EUR')).toBe('€4,700')
    expect(money(365.76, 'GBP')).toBe('£370')
  })

  it('falls back to the code before the figure when the runtime has no format for it', () => {
    expect(money(1234, 'XX')).toBe('XX 1,200')
    expect(money(0, 'XX')).toBe('XX 0')
  })

  it('says a harvest share to the nearest five, with about', () => {
    expect(approxPercent(0.62)).toBe('about 60%')
    expect(approxPercent(0.42)).toBe('about 40%')
  })

  it('says a year of electricity to the same two figures, with about', () => {
    expect(approxKwh(37_850)).toBe('about 38,000 kWh')
    expect(approxKwh(4_120)).toBe('about 4,100 kWh')
    expect(approxKwh(985)).toBe('about 990 kWh')
    expect(approxKwh(0)).toBe('about 0 kWh')
  })
})
