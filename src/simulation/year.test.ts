import { describe, expect, it } from 'bun:test'
import { measuredYearFixture } from '../data/testkit'
import { siteFixture, tmyFixture } from '../recommend/testkit'
import { measuredSeasonYear, typicalYear } from './year'

/**
 * Building a year stays TypeScript, on the data layer's `siteForYear` and the calendar's
 * `seasonAnchors`. Which year a choice names is the Rust's `choose_year`, tested in
 * `crates/agv-agro/tests/season_spec.rs` with this file's three cases on it
 */
describe('the years a season can be run on', () => {
  const site = siteFixture()
  const typical = typicalYear(site, tmyFixture())
  const years = [
    measuredSeasonYear(site, measuredYearFixture({ year: 2018, meanC: 12, rainMmPerHour: 0.02 })),
    measuredSeasonYear(site, measuredYearFixture({ year: 2019, meanC: 8, rainMmPerHour: 0.15 })),
    measuredSeasonYear(site, measuredYearFixture({ year: 2020, meanC: 10, rainMmPerHour: 0.08 })),
  ]

  it('summarizes the typical year as no single year, off the site it was given', () => {
    expect(typical.summary.year).toBeNull()
    expect(typical.summary.gddBase10C).toBe(site.seasonGdd[20].base10C)
    expect(typical.summary.waterLimited).toBe(site.waterLimitation.limited)
    expect(typical.summary.rainMeasured).toBe(false)
  })

  it('summarizes a measured year off the site as it was that year', () => {
    const hot = years[0]
    expect(hot?.summary.year).toBe(2018)
    expect(hot?.summary.label).toBe('2018')
    expect(hot?.summary.rainMeasured).toBe(true)
    expect(hot?.summary.rainfallMm).toBeCloseTo(0.02 * 8760, 0)
    expect(hot?.site.normals.normalsPeriod).toBe('2018')
  })
})
