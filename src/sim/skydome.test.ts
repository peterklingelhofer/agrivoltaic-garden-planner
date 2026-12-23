import { describe, expect, it } from 'bun:test'
import type {
  Degrees,
  DegreesLatitude,
  DegreesLongitude,
  EpochMillis,
  Meters,
  Millibars,
} from '../types/units'
import type { Celsius } from '../types/units'
import type { TimeWindowSpec } from '../types/light'
import type { TmySeries } from '../types/weather'
import { at, sinDeg } from './math'
import {
  annualFromMonthly,
  binSunDirections,
  cumulativeSky,
  cumulativeSkySet,
  hourlyPatchContributions,
  monthlyCumulativeSky,
  type PatchWeights,
  parWeightedSky,
  patchWeightsOfHours,
  patchWeightsOfSkies,
  perezSkyRadianceDistribution1993,
  REINHART_MF2_PATCH_COUNT,
  REINHART_MF4_PATCH_COUNT,
  sampleTimeWindows,
  skyHoursOf,
  skyPatchGrid,
  TREGENZA_PATCH_COUNT,
} from './skydome'
import { irradianceInstants, pressureFromElevation, solarPositionSeries } from './solar'
import type { Fraction } from '../types/units'

const HOURS = 24 * 14

const buildWeather = (): TmySeries => {
  const utcMillis = new Float64Array(HOURS)
  const ghiWM2 = new Float32Array(HOURS)
  const dniWM2 = new Float32Array(HOURS)
  const dhiWM2 = new Float32Array(HOURS)
  const start = Date.UTC(2021, 5, 1)
  for (let i = 0; i < HOURS; i += 1) {
    utcMillis[i] = start + i * 3_600_000
    const hourOfDay = i % 24
    const daylight = Math.max(0, Math.sin((Math.PI * (hourOfDay - 5)) / 14))
    ghiWM2[i] = 900 * daylight
    dniWM2[i] = 700 * daylight
    dhiWM2[i] = 200 * daylight
  }
  return {
    source: 'open-meteo',
    decomposition: 'passthrough',
    utcOffsetHours: 0,
    startUtcMillis: start as EpochMillis,
    utcMillis,
    // an NSRDB-style series, stamped at :30
    irradianceOffsetMs: 1_800_000,
    ghiWM2,
    dniWM2,
    dhiWM2,
    dryBulbC: new Float32Array(HOURS),
    dewPointC: new Float32Array(HOURS),
    windSpeedMS: new Float32Array(HOURS),
    pressureMb: new Float32Array(HOURS).fill(1013.25),
    provenance: {
      datasetLabel: 'synthetic',
      yearsCovered: [2021],
      license: 'CC0',
      attribution: 'test',
      retrievedUtcMillis: start as EpochMillis,
      isTypicalMeteorologicalYear: true,
    },
  }
}

const observer = {
  location: { latitudeDeg: 42.37 as DegreesLatitude, longitudeDeg: -71.11 as DegreesLongitude },
  elevationM: 20 as Meters,
  pressureMb: pressureFromElevation(20 as Meters) as Millibars,
  temperatureC: 18 as Celsius,
}

describe('sky patch grids', () => {
  it('produces the Tregenza and Reinhart patch counts fixed by the Decision Record', () => {
    expect(skyPatchGrid('tregenza-mf1')).toHaveLength(TREGENZA_PATCH_COUNT)
    expect(skyPatchGrid('reinhart-mf2')).toHaveLength(REINHART_MF2_PATCH_COUNT)
    expect(skyPatchGrid('reinhart-mf4')).toHaveLength(REINHART_MF4_PATCH_COUNT)
  })

  it.each(['tregenza-mf1', 'reinhart-mf2', 'reinhart-mf4'] as const)(
    '%s tiles the hemisphere',
    (subdivision) => {
      const patches = skyPatchGrid(subdivision)
      const solidAngle = patches.reduce((total, patch) => total + patch.solidAngleSr, 0)
      expect(solidAngle).toBeCloseTo(2 * Math.PI, 6)
      // sum of cos(zenith) x solid angle over a full hemisphere is pi, so an unobstructed SVF is 1
      const projected = patches.reduce(
        (total, patch) => total + sinDeg(patch.altitudeDeg) * patch.solidAngleSr,
        0,
      )
      expect(projected / Math.PI).toBeCloseTo(1, 9)
    },
  )
})

describe('Perez 1993 sky radiance', () => {
  it('integrates back to DHI over the dome', () => {
    const patches = skyPatchGrid('reinhart-mf2')
    const radiance = perezSkyRadianceDistribution1993(
      patches,
      180,
      700,
      35 as Degrees,
      170 as Degrees,
    )
    const horizontal = patches.reduce(
      (total, patch, i) => total + at(radiance, i) * sinDeg(patch.altitudeDeg) * patch.solidAngleSr,
      0,
    )
    expect(horizontal).toBeCloseTo(180, 3)
  })

  it('concentrates radiance near the sun under a clear sky', () => {
    const patches = skyPatchGrid('reinhart-mf2')
    const clear = perezSkyRadianceDistribution1993(patches, 80, 900, 30 as Degrees, 180 as Degrees)
    const overcast = perezSkyRadianceDistribution1993(
      patches,
      300,
      0,
      30 as Degrees,
      180 as Degrees,
    )
    const angleToSun = (index: number): number => {
      const patch = patches[index]
      if (patch === undefined) return Infinity
      return (
        Math.abs(patch.altitudeDeg - 60) + Math.abs(((patch.azimuthDeg - 180 + 540) % 360) - 180)
      )
    }
    let nearSun = 0
    let opposite = 0
    for (let i = 1; i < patches.length; i += 1) {
      if (angleToSun(i) < angleToSun(nearSun)) nearSun = i
      if (angleToSun(i) > angleToSun(opposite)) opposite = i
    }
    const clearRatio = at(clear, nearSun) / at(clear, opposite)
    const overcastRatio = at(overcast, nearSun) / at(overcast, opposite)
    expect(clearRatio).toBeGreaterThan(overcastRatio)
    expect(clearRatio).toBeGreaterThan(2)
  })

  it("returns zeros when there's no diffuse light", () => {
    const patches = skyPatchGrid('tregenza-mf1')
    const radiance = perezSkyRadianceDistribution1993(patches, 0, 0, 40 as Degrees, 180 as Degrees)
    expect([...radiance].every((value) => value === 0)).toBe(true)
  })
})

describe('sun direction binning', () => {
  const weather = buildWeather()
  const options = { substepsPerHour: 4, binningDeg: 2 as Degrees }
  const position = solarPositionSeries(irradianceInstants(weather, 4), observer, 'nrel-spa')

  it('dedupes sub-hourly samples onto a 2 deg grid and keeps unit directions', () => {
    const bins = binSunDirections(weather, position, options)
    expect(bins.length).toBeGreaterThan(20)
    expect(bins.length).toBeLessThan(HOURS * 4)
    for (const bin of bins) {
      expect(Math.hypot(bin.x, bin.y, bin.z)).toBeCloseTo(1, 6)
      expect(bin.z).toBeGreaterThan(0)
    }
  })

  it('conserves total beam energy across the bins', () => {
    const bins = binSunDirections(weather, position, options)
    const binned = bins.reduce((total, bin) => total + bin.beamWeightWhPerM2, 0)
    let expected = 0
    for (let i = 0; i < position.count; i += 1) {
      if (at(position.geometricElevationDeg, i) > 0) {
        expected += at(weather.dniWM2, Math.floor(i / 4)) / 4
      }
    }
    expect(binned).toBeCloseTo(expected, 3)
  })
})

describe('cumulative sky', () => {
  const weather = buildWeather()
  const options = { substepsPerHour: 4, binningDeg: 2 as Degrees }
  const sun = {
    hourly: solarPositionSeries(irradianceInstants(weather), observer, 'nrel-spa'),
    substeps: solarPositionSeries(irradianceInstants(weather, 4), observer, 'nrel-spa'),
  }

  it('accumulates patch radiance in Wh/m2 per unit visibility', () => {
    const sky = cumulativeSky(weather, sun, 'reinhart-mf2', options)
    expect(sky.patches).toHaveLength(REINHART_MF2_PATCH_COUNT)
    const total = sky.patches.reduce((sum, patch) => sum + patch.cumulativeRadianceWhPerM2, 0)
    let expectedDhi = 0
    for (let h = 0; h < weather.utcMillis.length; h += 1) {
      if (at(sun.hourly.apparentElevationDeg, h) > 0) expectedDhi += at(weather.dhiWM2, h)
    }
    expect(total).toBeCloseTo(expectedDhi, 1)
  })

  it("builds each hour's Perez sky on the sun at the moment its irradiance stands for", () => {
    // 10:00 to 11:00 UTC in June at the observer, over which the sun climbs about 10 degrees, so the
    // sky of the :30 sun and the sky of the hour's start differ
    const hour = {
      ...weather,
      utcMillis: Float64Array.of(Date.UTC(2021, 5, 1, 10)),
      ghiWM2: Float32Array.of(500),
      dniWM2: Float32Array.of(600),
      dhiWM2: Float32Array.of(150),
    }
    const patches = skyPatchGrid('tregenza-mf1')
    // the hour's sky on the sun at one instant, in Wh/m2 a patch
    const skyAt = (instant: number): number[] => {
      const sun = solarPositionSeries(Float64Array.of(instant), observer, 'nrel-spa')
      const radiance = perezSkyRadianceDistribution1993(
        patches,
        150,
        600,
        (90 - at(sun.apparentElevationDeg, 0)) as Degrees,
        at(sun.azimuthDeg, 0) as Degrees,
      )
      return patches.map(
        (patch, i) => at(radiance, i) * sinDeg(patch.altitudeDeg) * patch.solidAngleSr,
      )
    }
    const built = cumulativeSky(
      hour,
      {
        hourly: solarPositionSeries(irradianceInstants(hour), observer, 'nrel-spa'),
        substeps: solarPositionSeries(irradianceInstants(hour, 4), observer, 'nrel-spa'),
      },
      'tregenza-mf1',
      options,
    ).patches.map((patch) => patch.cumulativeRadianceWhPerM2)
    const gapTo = (sky: number[]): number =>
      Math.max(...built.map((value, i) => Math.abs(value - at(sky, i))))
    const start = at(hour.utcMillis, 0)
    expect(gapTo(skyAt(start + 1_800_000))).toBeLessThan(1e-3)
    expect(gapTo(skyAt(start))).toBeGreaterThan(0.5)
  })

  it('keeps the monthly skies index-aligned with the annual sky and summing to it', () => {
    const sky = cumulativeSky(weather, sun, 'tregenza-mf1', options)
    const monthly = monthlyCumulativeSky(weather, sun, 'tregenza-mf1', options)
    expect(monthly).toHaveLength(12)
    for (const month of monthly) {
      expect(month.patches).toHaveLength(sky.patches.length)
      expect(month.sunDirections).toHaveLength(sky.sunDirections.length)
    }
    for (let i = 0; i < sky.patches.length; i += 1) {
      const summed = monthly.reduce(
        (total, month) => total + (month.patches[i]?.cumulativeRadianceWhPerM2 ?? 0),
        0,
      )
      expect(summed).toBeCloseTo(sky.patches[i]?.cumulativeRadianceWhPerM2 ?? 0, 6)
    }
    for (let j = 0; j < sky.sunDirections.length; j += 1) {
      const summed = monthly.reduce(
        (total, month) => total + (month.sunDirections[j]?.beamWeightWhPerM2 ?? 0),
        0,
      )
      expect(summed).toBeCloseTo(sky.sunDirections[j]?.beamWeightWhPerM2 ?? 0, 6)
    }
  })

  it('scales linearly under the PAR fraction', () => {
    const sky = cumulativeSky(weather, sun, 'tregenza-mf1', options)
    const par = parWeightedSky(sky, 0.45 as Fraction)
    expect(par.patches[10]?.cumulativeRadianceWhPerM2).toBeCloseTo(
      (sky.patches[10]?.cumulativeRadianceWhPerM2 ?? 0) * 0.45,
      9,
    )
    expect(par.sunDirections[0]?.beamWeightWhPerM2).toBeCloseTo(
      (sky.sunDirections[0]?.beamWeightWhPerM2 ?? 0) * 0.45,
      9,
    )
  })
})

describe('time windows', () => {
  // the series keeps UTC as its clock, so a window of 09:00 to 10:00 is the UTC hour 9
  const nineToTen: TimeWindowSpec = {
    key: 'nine-to-ten',
    label: 'Nine to ten',
    basis: 'local-clock',
    clauses: [{ months: [5], startHour: 9, endHour: 10 }],
  }
  const coverageAt = (irradianceOffsetMs: number): Float32Array => {
    const weather = { ...buildWeather(), irradianceOffsetMs }
    const position = solarPositionSeries(irradianceInstants(weather, 4), observer, 'nrel-spa')
    return sampleTimeWindows(weather, position, [nineToTen], 0 as Degrees).hourCoverage
  }

  it('counts the sub-steps inside a window at the moment each row stands for', () => {
    // a row stamped 10:00 that stands half an hour before it holds 09:07.5 to 09:52.5, all inside
    // the window, and the row stamped 09:00 holds 08:07.5 to 08:52.5, none of it
    const before = coverageAt(-1_800_000)
    expect(at(before, 10)).toBe(1)
    expect(at(before, 9)).toBe(0)
    // standing half an hour after the stamp, the row stamped 09:00 is the one inside
    const after = coverageAt(1_800_000)
    expect(at(after, 9)).toBe(1)
    expect(at(after, 10)).toBe(0)
  })
})

describe('patch weights of a set of hours', () => {
  const weather = buildWeather()
  const options = { substepsPerHour: 4, binningDeg: 2 as Degrees }
  const sun = {
    hourly: solarPositionSeries(irradianceInstants(weather), observer, 'nrel-spa'),
    substeps: solarPositionSeries(irradianceInstants(weather, 4), observer, 'nrel-spa'),
  }
  // 9:15 to 12:30 cuts the hours at both ends, so the window carries fractions of an hour
  const clipped: TimeWindowSpec = {
    key: 'clipped',
    label: 'Clipped',
    basis: 'local-clock',
    clauses: [{ months: [5], startHour: 9.25, endHour: 12.5 }],
  }
  const windowSampling = sampleTimeWindows(weather, sun.substeps, [clipped], 0 as Degrees)
  const skies = cumulativeSkySet(weather, sun, 'reinhart-mf2', options, windowSampling)
  const whole = patchWeightsOfSkies(annualFromMonthly(skies.monthly), skies.monthly, skies.windows)
  const hours = skyHoursOf(weather, sun.hourly)
  const contributions = hourlyPatchContributions(weather, sun.hourly, 'reinhart-mf2')

  const sumOf = (parts: readonly PatchWeights[]): PatchWeights => {
    const add = (pick: (weights: PatchWeights) => Float64Array): Float64Array =>
      Float64Array.from(pick(whole), (_unused, i) =>
        parts.reduce((total, part) => total + at(pick(part), i), 0),
      )
    return {
      annual: add((weights) => weights.annual),
      monthly: whole.monthly.map((_unused, m) =>
        add((weights) => weights.monthly[m] ?? new Float64Array()),
      ),
      windows: whole.windows.map((_unused, w) =>
        add((weights) => weights.windows[w] ?? new Float64Array()),
      ),
    }
  }
  const expectClose = (actual: Float64Array, expected: Float64Array, label: string): void => {
    expect(actual).toHaveLength(expected.length)
    for (let i = 0; i < expected.length; i += 1) {
      const gap = Math.abs(at(actual, i) - at(expected, i))
      expect(gap <= 1e-6 * Math.abs(at(expected, i)) || gap < 1e-9, `${label}[${i}]`).toBe(true)
    }
  }

  it('lists the hours with diffuse light and the sun up, and no others', () => {
    expect(hours.length).toBeGreaterThan(100)
    expect(hours.length).toBeLessThan(HOURS)
    for (let hour = 0; hour < HOURS; hour += 1) {
      const carries = at(weather.dhiWM2, hour) > 0 && at(sun.hourly.apparentElevationDeg, hour) > 0
      expect(hours.includes(hour)).toBe(carries)
    }
    expect(contributions.rowOfHour.filter((row) => row >= 0)).toHaveLength(hours.length)
  })

  it('sums every hour back to the year, each month and the window', () => {
    const all = patchWeightsOfHours(contributions, [...hours], weather, windowSampling)
    expectClose(all.annual, whole.annual, 'annual')
    expect(all.monthly).toHaveLength(12)
    for (const [m, month] of all.monthly.entries()) {
      expectClose(month, whole.monthly[m] ?? new Float64Array(), `month ${m}`)
    }
    expect(all.windows).toHaveLength(1)
    expectClose(
      all.windows[0] ?? new Float64Array(),
      whole.windows[0] ?? new Float64Array(),
      'window',
    )
    // the window clips hours, so it holds less than the year and more than nothing
    const windowTotal = (all.windows[0] ?? new Float64Array()).reduce(
      (sum, value) => sum + value,
      0,
    )
    const annualTotal = all.annual.reduce((sum, value) => sum + value, 0)
    expect(windowTotal).toBeGreaterThan(0)
    expect(windowTotal).toBeLessThan(annualTotal / 2)
  })

  it('adds up to the same from any grouping of the hours', () => {
    for (const groups of [2, 3, 7]) {
      const parts = Array.from({ length: groups }, (_unused, group) =>
        patchWeightsOfHours(
          contributions,
          [...hours].filter((hour) => hour % groups === group),
          weather,
          windowSampling,
        ),
      )
      const summed = sumOf(parts)
      expectClose(summed.annual, whole.annual, `annual in ${groups}`)
      for (const [m, month] of summed.monthly.entries()) {
        expectClose(month, whole.monthly[m] ?? new Float64Array(), `month ${m} in ${groups}`)
      }
      for (const [w, window] of summed.windows.entries()) {
        expectClose(window, whole.windows[w] ?? new Float64Array(), `window ${w} in ${groups}`)
      }
    }
  })

  it('gives a group of no hour no weight', () => {
    const empty = patchWeightsOfHours(contributions, [], weather, windowSampling)
    expect(empty.annual.every((value) => value === 0)).toBe(true)
    expect(empty.monthly.every((month) => month.every((value) => value === 0))).toBe(true)
    // an hour the sky has no light in adds nothing either
    const unlit = Array.from({ length: HOURS }, (_unused, hour) => hour).find(
      (hour) => !hours.includes(hour),
    )
    const none = patchWeightsOfHours(contributions, [unlit ?? 0], weather, windowSampling)
    expect(none.annual.every((value) => value === 0)).toBe(true)
  })

  it('holds a float32 of each contribution, so a sum agrees with the double sum to 1e-6', () => {
    // the whole year's weights, by the accumulation that never rounds a contribution
    const all = patchWeightsOfHours(contributions, [...hours], weather, windowSampling)
    let worst = 0
    for (let i = 0; i < whole.annual.length; i += 1) {
      const expected = at(whole.annual, i)
      if (expected > 0) worst = Math.max(worst, Math.abs(at(all.annual, i) - expected) / expected)
    }
    expect(worst).toBeLessThan(1e-6)
    expect(contributions.rows).toBeInstanceOf(Float32Array)
    expect(contributions.rows).toHaveLength(hours.length * REINHART_MF2_PATCH_COUNT)
  })
})
