import { keptPerCore, rustSeasonLine } from '../sim/rust-agro'
import type { OutcomeKind, SeasonReport } from '../types/simulation'

/**
 * The coach's sentences, a season's line and the advice after it, are `season_line` and `advise` in
 * `crates/agv-agro/src/simulation/coach.rs`, tested in `crates/agv-agro/tests/season_spec.rs`. The
 * words for an outcome and the number words stay here as well, because the panels say them too,
 * the scene's hover among them, which can run on a saved season before the crop science lands.
 * `src/simulation/constants-parity.test.ts` holds each of them to the Rust's own
 */

/** What happened to a planting, in two or three words, for every surface that names it */
export const OUTCOME_LABEL: Readonly<Record<OutcomeKind, string>> = {
  refused: 'not planted, rotation rule',
  climate: 'not planted, climate limit',
  soil: 'not planted, soil limit',
  frosted: 'lost to frost',
  unripe: "didn't mature in time",
  'too-dark': "below the crop's light minimum",
  unlit: 'light not simulated yet',
  harvested: 'harvested',
}

/**
 * The two numbers this mode says out loud, formatted once. Exported so the panel says both of them
 * the same way: "62%" beside "62 %" is the sort of drift a shared helper ends
 */
export const percent = (value: number): string => `${String(Math.round(value * 100))}%`

/**
 * A harvest share to the nearest five percent. A season's harvest is one random draw inside a
 * published band, and "62%" reads as a measurement of something. "about 60%" reads as the draw it
 * is, with the band beside it. The rounding is shared here so the panel's formatting, the
 * explanation the season writes and the verdict it gives all agree
 */
export const nearestFivePercent = (value: number): number => Math.round(value * 20) * 5

export const approxPercent = (value: number): string =>
  `about ${String(nearestFivePercent(value))}%`

/** Thousands separated, without asking the browser for a locale the rest of the copy isn't in */
const grouped = (value: number): string =>
  String(Math.round(value)).replace(/\B(?=(\d{3})+(?!\d))/g, ',')

/**
 * How many digits of a dollar figure this mode is entitled to say out loud.
 *
 * Two, because every money figure here is an end of a band read off a national benchmark for
 * systems a hundred times a garden's size (`data/economy.ts`). "$4,712" reads as a quote somebody
 * could be held to. "$4,700" reads as the guess it is, and the rounding is visible on the page
 */
const MONEY_FIGURES = 2

const toSignificantFigures = (value: number, figures: number): number => {
  if (!Number.isFinite(value) || value === 0) return 0
  const step = 10 ** (Math.floor(Math.log10(Math.abs(value))) - figures + 1)
  return Math.round(value / step) * step
}

/**
 * A sum in the currency it was typed or published in, no cents, rounded to what the source
 * supports, for every money figure this mode says. The runtime writes the symbol and the
 * grouping. A code it has no format for is written as the code itself before the figure.
 *
 * The one body here with no Rust twin: the form is the browser's own `Intl.NumberFormat` in the
 * reader's locale, which the core can't see, so the panel formats money and the season never does
 */
export const money = (amount: number, currency: string): string => {
  const value = Number.isFinite(amount) ? amount : 0
  try {
    return new Intl.NumberFormat(undefined, {
      style: 'currency',
      currency,
      maximumSignificantDigits: MONEY_FIGURES,
    }).format(value)
  } catch {
    return `${currency} ${grouped(toSignificantFigures(value, MONEY_FIGURES))}`
  }
}

/**
 * A year of electricity to the same two figures, and "about" to say so: the figure is a model chain
 * run on a typical weather year, and "4,120 kWh" reads as a meter reading
 */
export const approxKwh = (value: number): string =>
  `about ${grouped(toSignificantFigures(value, MONEY_FIGURES))} kWh`

const keptSeasonLine = keptPerCore(rustSeasonLine)

/**
 * One season, in one line, for the record of every season run: the harvest, the electricity and the
 * commonest reason a planting didn't come in, `season_line`. Kept per report, which the record reads
 * on every render
 */
export const seasonLine = (report: SeasonReport): string => keptSeasonLine(report)
