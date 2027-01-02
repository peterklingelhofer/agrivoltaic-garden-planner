import { DEFAULT_FROST_PERCENTILE, siteForYear } from '../data/site'
import { seasonAnchors } from '../recommend/calendar'
import { rustChooseYear, rustSeasonConstants, type SeasonYear } from '../sim/rust-agro'
import type { YearChoice, YearSummary } from '../types/simulation'
import type { Site } from '../types/site'
import type { MeasuredYear, TmySeries } from '../types/weather'

/**
 * The years a season can be run on. Which year a choice names is `choose_year` in
 * `crates/agv-agro/src/simulation/year.rs`, tested in `crates/agv-agro/tests/season_spec.rs`.
 * Building a year stays here: it's the data layer's `siteForYear` and the calendar's
 * `seasonAnchors`, both TypeScript, read into a summary, where the Rust's `measured_season_year`
 * would need each year's 0.9 MB of weather sent across to do the same
 */
export type { SeasonYear }

/**
 * The six choices, a plain value because a saved design's choice is checked against it while the
 * design loads, before the crop science lands. `src/simulation/constants-parity.test.ts` holds it
 * to the Rust's `YEAR_CHOICES`
 */
export const YEAR_CHOICES: readonly YearChoice[] = [
  'typical',
  'driest',
  'wettest',
  'hottest',
  'coolest',
  'random',
]

const summarize = (
  site: Site,
  weather: TmySeries,
  year: number | null,
  label: string,
): YearSummary => {
  const anchors = seasonAnchors(site, DEFAULT_FROST_PERCENTILE)
  return {
    year,
    label,
    rainfallMm: site.waterLimitation.rainfallMm,
    rainMeasured: weather.precipMm !== undefined,
    referenceEtMm: site.waterLimitation.referenceEtMm,
    waterIndex: site.waterLimitation.index,
    waterLimited: site.waterLimitation.limited,
    gddBase10C: site.seasonGdd[DEFAULT_FROST_PERCENTILE].base10C,
    frostFreeDays: anchors.frostFreeDays,
    lastSpringFreeze: anchors.lastSpringFreeze,
    firstFallFreeze: anchors.firstFallFreeze,
    heatDaysAbove30C: site.heatDaysAbove30C,
  }
}

export const typicalYear = (site: Site, weather: TmySeries): SeasonYear => ({
  site,
  weather,
  summary: summarize(site, weather, null, 'a typical year'),
})

/** The site as it was that year, which is `siteForYear`'s whole job */
export const measuredSeasonYear = (site: Site, measured: MeasuredYear): SeasonYear => {
  const yearSite = siteForYear(site, measured)
  return {
    site: yearSite,
    weather: measured.weather,
    summary: summarize(yearSite, measured.weather, measured.year, String(measured.year)),
  }
}

/**
 * Which year a choice names, `choose_year`. The extremes are read off the summaries, so "driest" is
 * the year the beds were thirstiest by the site's own water index. `draw` is a seeded number in
 * [0, 1) so a random year replays. The typical year where the record holds none
 */
export const chooseYear = (
  choice: YearChoice,
  typical: SeasonYear,
  years: readonly SeasonYear[],
  draw: number,
): SeasonYear => {
  const index = rustChooseYear(choice, typical, years, draw)
  return index === null ? typical : (years[index] ?? typical)
}

/** Each choice's label, as `year_choice_label` writes it */
export const yearChoiceLabel = (): Readonly<Record<YearChoice, string>> =>
  rustSeasonConstants().yearChoiceLabel
