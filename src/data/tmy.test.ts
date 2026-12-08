import { describe, expect, it } from 'bun:test'
import type { LatLon } from '../types/geo'
import type { DegreesLatitude, DegreesLongitude } from '../types/units'
import { HOURS_PER_TMY, type WeatherSourceId } from '../types/weather'
import {
  elevationOfPayload,
  mergedPowerBody,
  powerSpans,
  NSRDB_DEFAULT_WIND_10M_MS,
  NSRDB_MIN_MEAN_WIND_MS,
  normalizeTmy,
  normalizeWeather,
  type PowerBody,
  TMY_END_YEAR,
} from './tmy'
import { TMY_WIND_HEIGHT_M, windSpeedAt2m } from './water'

const AMHERST: LatLon = {
  latitudeDeg: 42.37 as DegreesLatitude,
  longitudeDeg: -72.52 as DegreesLongitude,
}

/**
 * An Open-Meteo archive answer for whole calendar years, hour by hour, with the rain and wind
 * direction a caller asks for or without either, and the top-level elevation the live archive
 * carries. The second year is a leap year on purpose: 8,784 hours arrive and February 29 has to
 * be dropped for the year to land on the 8,760 hour grid
 */
const openMeteoBody = (
  years: readonly number[],
  rainMmPerHour: number | null,
  windDirectionDeg: number | null = null,
  elevationM: number | null = 15,
): unknown => {
  const time: string[] = []
  const ghi: number[] = []
  const temperature: number[] = []
  const dew: number[] = []
  const wind: number[] = []
  const pressure: number[] = []
  const rain: number[] = []
  const windDirection: number[] = []
  for (const year of years) {
    for (let t = Date.UTC(year, 0, 1); t < Date.UTC(year + 1, 0, 1); t += 3_600_000) {
      const stamp = new Date(t)
      time.push(stamp.toISOString().slice(0, 16))
      const hour = stamp.getUTCHours()
      const daylight = Math.max(0, Math.sin((Math.PI * (hour - 6)) / 12))
      ghi.push(800 * daylight)
      temperature.push(10 + 8 * daylight + (year - years[0]!))
      dew.push(4)
      wind.push(2)
      pressure.push(1010)
      rain.push(rainMmPerHour === null ? 0 : rainMmPerHour * (year === years[0] ? 1 : 2))
      windDirection.push(windDirectionDeg ?? 0)
    }
  }
  return {
    ...(elevationM === null ? {} : { elevation: elevationM }),
    hourly: {
      time,
      shortwave_radiation: ghi,
      temperature_2m: temperature,
      dew_point_2m: dew,
      wind_speed_10m: wind,
      surface_pressure: pressure,
      ...(rainMmPerHour === null ? {} : { precipitation: rain }),
      ...(windDirectionDeg === null ? {} : { wind_direction_10m: windDirection }),
    },
  }
}

const sum = (values: Float32Array | undefined): number =>
  values === undefined ? Number.NaN : values.reduce((total, value) => total + value, 0)

describe('the weather record keeps the years the typical one was assembled from', () => {
  const record = normalizeWeather(
    { source: 'open-meteo', body: openMeteoBody([2023, 2024], 0.1) },
    AMHERST,
  )

  it('hands back every measured year, in order, each on the 8,760 hour grid', () => {
    expect(record.years.map((entry) => entry.year)).toEqual([2023, 2024])
    for (const { year, weather } of record.years) {
      expect(weather.utcMillis).toHaveLength(HOURS_PER_TMY)
      expect(weather.startUtcMillis).toBe(Date.UTC(year, 0, 1))
      expect(weather.provenance.yearsCovered).toEqual([year])
      expect(weather.provenance.isTypicalMeteorologicalYear).toBe(false)
      expect(weather.provenance.datasetLabel).toContain(String(year))
    }
  })

  it('stamps the 8,760 hours on a calendar without February 29, a leap year included', () => {
    // 2024 is a leap year, and it's both the typical year's base year and a measured year
    const monthHours = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31].map((days) => days * 24)
    const hoursPerMonth = (utcMillis: Float64Array): number[] => {
      const months = Array.from(utcMillis, (millis) => new Date(millis).getUTCMonth())
      return Array.from({ length: 12 }, (_, month) => months.filter((m) => m === month).length)
    }
    const series = [
      { baseYear: TMY_END_YEAR, weather: record.typical },
      ...record.years.map(({ year, weather }) => ({ baseYear: year, weather })),
    ]
    for (const { baseYear, weather } of series) {
      expect(hoursPerMonth(weather.utcMillis)).toEqual(monthHours)
      // 1,416 hours is January and a 28-day February
      expect(weather.utcMillis[1_416]).toBe(Date.UTC(baseYear, 2, 1))
      expect(weather.utcMillis[HOURS_PER_TMY - 1]).toBe(Date.UTC(baseYear, 11, 31, 23))
    }
  })

  it('still assembles the typical year, labeled as one, from those same years', () => {
    expect(record.typical.provenance.isTypicalMeteorologicalYear).toBe(true)
    expect(record.typical.startUtcMillis).toBe(Date.UTC(TMY_END_YEAR, 0, 1))
    expect(record.typical.provenance.yearsCovered).toHaveLength(12)
    for (const chosen of record.typical.provenance.yearsCovered) {
      expect([2023, 2024]).toContain(chosen)
    }
    // the second year is a degree warmer in every hour, so the typical year is never colder than
    // the first and never warmer than the second
    const first = record.years[0]?.weather.dryBulbC ?? new Float32Array()
    const second = record.years[1]?.weather.dryBulbC ?? new Float32Array()
    expect(sum(record.typical.dryBulbC)).toBeGreaterThanOrEqual(sum(first) - 1e-3)
    expect(sum(record.typical.dryBulbC)).toBeLessThanOrEqual(sum(second) + 1e-3)
  })

  it('carries the rain the source answered, year by year', () => {
    // 0.1 mm in every hour of 2023, 0.2 mm in every hour of 2024 with February 29 dropped
    expect(sum(record.years[0]?.weather.precipMm)).toBeCloseTo(876, 0)
    expect(sum(record.years[1]?.weather.precipMm)).toBeCloseTo(1752, 0)
    expect(record.typical.precipMm).toBeDefined()
  })

  it("leaves the rain column absent where the source didn't answer it", () => {
    const dry = normalizeWeather(
      { source: 'open-meteo', body: openMeteoBody([2023, 2024], null) },
      AMHERST,
    )
    expect(dry.typical.precipMm).toBeUndefined()
    for (const { weather } of dry.years) expect(weather.precipMm).toBeUndefined()
  })

  it('carries the wind direction the source answered, year by year', () => {
    const breezy = normalizeWeather(
      { source: 'open-meteo', body: openMeteoBody([2023, 2024], 0.1, 200) },
      AMHERST,
    )
    expect(breezy.typical.windDirectionDeg).toHaveLength(HOURS_PER_TMY)
    expect(sum(breezy.typical.windDirectionDeg)).toBeCloseTo(200 * HOURS_PER_TMY, 0)
    for (const { weather } of breezy.years) {
      expect(weather.windDirectionDeg).toHaveLength(HOURS_PER_TMY)
      expect(sum(weather.windDirectionDeg)).toBeCloseTo(200 * HOURS_PER_TMY, 0)
    }
  })

  it("leaves the wind direction column absent where the source didn't answer it, never zero", () => {
    expect(record.typical.windDirectionDeg).toBeUndefined()
    for (const { weather } of record.years) expect(weather.windDirectionDeg).toBeUndefined()
  })

  it('is what normalizeTmy has always returned', () => {
    const typical = normalizeTmy(
      { source: 'open-meteo', body: openMeteoBody([2023, 2024], 0.1) },
      AMHERST,
    )
    expect(typical.provenance).toMatchObject({
      isTypicalMeteorologicalYear: true,
      yearsCovered: record.typical.provenance.yearsCovered,
    })
    expect(sum(typical.ghiWM2)).toBeCloseTo(sum(record.typical.ghiWM2), 3)
  })
})

/**
 * A PVGIS v5.3 TMY answer: HOURS_PER_TMY rows under the column names the live API uses, with
 * a wind direction column when a caller asks for one, and the point's elevation where PVGIS
 * reports it
 */
const pvgisBody = (
  windDirectionDeg: number | null,
  windSpeedMS = 2,
  elevationM: number | null = 62,
): unknown => ({
  ...(elevationM === null ? {} : { inputs: { location: { elevation: elevationM } } }),
  outputs: {
    tmy_hourly: Array.from({ length: HOURS_PER_TMY }, (_, hour) => {
      const daylight = Math.max(0, Math.sin((Math.PI * ((hour % 24) - 6)) / 12))
      return {
        'G(h)': 800 * daylight,
        T2m: 10 + 8 * daylight,
        WS10m: windSpeedMS,
        SP: 101_000,
        RH: 60,
        ...(windDirectionDeg === null ? {} : { WD10m: windDirectionDeg }),
      }
    }),
  },
})

describe('PVGIS carries a wind direction column when it answers one', () => {
  it('reads WD10m into every hour of the typical year', () => {
    const record = normalizeWeather({ source: 'pvgis-sarah3', body: pvgisBody(220) }, AMHERST)
    expect(record.typical.windDirectionDeg).toHaveLength(HOURS_PER_TMY)
    expect(sum(record.typical.windDirectionDeg)).toBeCloseTo(220 * HOURS_PER_TMY, 0)
  })

  it('leaves the column absent where the body carries no WD10m', () => {
    const record = normalizeWeather({ source: 'pvgis-sarah3', body: pvgisBody(null) }, AMHERST)
    expect(record.typical.windDirectionDeg).toBeUndefined()
  })
})

/**
 * A NASA POWER hourly answer for one whole year, keyed the way the live API keys it, with
 * WD10M alongside the parameters `fromNasaPower` already reads, and the point POWER answers for,
 * whose third coordinate is its elevation
 */
const powerBody = (
  year: number,
  windDirectionDeg: number | null,
  elevationM: number | null = 153,
): unknown => {
  const parameter: Record<string, Record<string, number>> = {
    ALLSKY_SFC_SW_DWN: {},
    ALLSKY_SFC_SW_DNI: {},
    ALLSKY_SFC_SW_DIFF: {},
    T2M: {},
    T2MDEW: {},
    WS10M: {},
    PS: {},
    PRECTOTCORR: {},
    ...(windDirectionDeg === null ? {} : { WD10M: {} }),
  }
  for (let t = Date.UTC(year, 0, 1); t < Date.UTC(year + 1, 0, 1); t += 3_600_000) {
    const stamp = new Date(t)
    const key = stamp.toISOString().slice(0, 13).replace(/[-T]/g, '')
    const hour = stamp.getUTCHours()
    const daylight = Math.max(0, Math.sin((Math.PI * (hour - 6)) / 12))
    parameter.ALLSKY_SFC_SW_DWN![key] = 649.85 * daylight
    parameter.ALLSKY_SFC_SW_DNI![key] = 649.85 * daylight * 0.8
    parameter.ALLSKY_SFC_SW_DIFF![key] = 649.85 * daylight * 0.2
    parameter.T2M![key] = 12 + 8 * daylight
    parameter.T2MDEW![key] = 6
    parameter.WS10M![key] = 2
    parameter.PS![key] = 101
    parameter.PRECTOTCORR![key] = 0.1
    if (windDirectionDeg !== null) parameter.WD10M![key] = windDirectionDeg
  }
  const point = {
    type: 'Point',
    coordinates: [AMHERST.longitudeDeg, AMHERST.latitudeDeg, elevationM],
  }
  return { ...(elevationM === null ? {} : { geometry: point }), properties: { parameter } }
}

describe('NASA POWER carries a wind direction column when it answers one', () => {
  it('reads WD10M into every hour of the typical year and the measured year alike', () => {
    const record = normalizeWeather({ source: 'nasa-power', body: powerBody(2023, 150) }, AMHERST)
    expect(record.typical.windDirectionDeg).toHaveLength(HOURS_PER_TMY)
    expect(sum(record.typical.windDirectionDeg)).toBeCloseTo(150 * HOURS_PER_TMY, 0)
    expect(sum(record.years[0]?.weather.windDirectionDeg)).toBeCloseTo(150 * HOURS_PER_TMY, 0)
  })

  it('leaves the column absent where POWER answers no WD10M', () => {
    const record = normalizeWeather({ source: 'nasa-power', body: powerBody(2023, null) }, AMHERST)
    expect(record.typical.windDirectionDeg).toBeUndefined()
    expect(record.years[0]?.weather.windDirectionDeg).toBeUndefined()
  })
})

/**
 * An NSRDB-style CSV, a full year long so a wind-guard mean over the record means something,
 * with a Wind Direction column when a caller asks for one and a Wind Speed column, read at the
 * NSRDB's own 2 m, when a caller passes a speed. The two metadata lines NSRDB writes above the
 * column header come first, the field names on one and their values on the next
 */
const nsrdbCsv = (
  withWindDirection: boolean,
  windSpeedMS?: number,
  elevationM: number | null = 52,
): string => {
  const header = [
    'GHI',
    'Temperature',
    ...(withWindDirection ? ['Wind Direction'] : []),
    ...(windSpeedMS === undefined ? [] : ['Wind Speed']),
  ].join(',')
  const rows = Array.from({ length: HOURS_PER_TMY }, (_, hour) => {
    const cells = [String(500 + hour), String(18 + hour)]
    if (withWindDirection) cells.push(String(10 * hour))
    if (windSpeedMS !== undefined) cells.push(String(windSpeedMS))
    return cells.join(',')
  })
  const metadata =
    elevationM === null
      ? []
      : [
          'Source,Location ID,Latitude,Longitude,Elevation',
          `NSRDB,149417,42.37,-72.52,${String(elevationM)}`,
        ]
  return [...metadata, header, ...rows].join('\n')
}

/**
 * The three lines an NSRDB GOES v4 typical-year file opens with, cut after the wind speed. Its
 * metadata names carry "Clearsky GHI Units" and "GHI Units", ahead of the column header
 */
const NSRDB_GOES_HEAD = [
  [
    'Source,Location ID,City,State,Country,Latitude,Longitude,Time Zone,Elevation,Local Time Zone',
    'Clearsky DHI Units,Clearsky DNI Units,Clearsky GHI Units,Dew Point Units,DHI Units,DNI Units',
    'GHI Units,Solar Zenith Angle Units,Temperature Units,Pressure Units,Relative Humidity Units',
    'Precipitable Water Units,Wind Direction Units,Wind Speed Units',
  ].join(','),
  'NSRDB,1231092,-,-,-,40.49,-74.42,0,25,-5,w/m2,w/m2,w/m2,c,w/m2,w/m2,w/m2,Degree,c,mbar,%,cm,Degrees,m/s',
  [
    'Year,Month,Day,Hour,Minute,Temperature,Alpha,Aerosol Optical Depth,Asymmetry,Clearsky DHI',
    'Clearsky DNI,Clearsky GHI,Cloud Fill Flag,Cloud Type,Dew Point,DHI,DNI,Fill Flag,GHI,Ozone',
    'Relative Humidity,Solar Zenith Angle,SSA,Surface Albedo,Pressure,Precipitable Water',
    'Wind Direction,Wind Speed',
  ].join(','),
]

describe('an NSRDB GOES file is read from its column header', () => {
  // every column its own value, and GHI stepping by the hour so a shifted row shows
  const row = (hour: number): string =>
    [2019, 1, 1, hour % 24, 30, 20, 1.4, 0.1, 0.59, 90, 900, 950, 0, 0, 10, 100, 200, 0]
      .concat([300 + (hour % 7), 0.3, 50, 60, 0.9, 0.16, 1000, 2, 180, 3])
      .join(',')
  const csv = [...NSRDB_GOES_HEAD, ...Array.from({ length: HOURS_PER_TMY }, (_, h) => row(h))]

  it('takes each irradiance and the temperature from its own column, from the first hour', () => {
    const record = normalizeWeather({ source: 'nsrdb-psm3', body: csv.join('\n') }, AMHERST)
    const { typical } = record
    expect(typical.ghiWM2[0]).toBe(300)
    expect(typical.ghiWM2[1]).toBe(301)
    expect(typical.ghiWM2[HOURS_PER_TMY - 1]).toBe(300 + ((HOURS_PER_TMY - 1) % 7))
    expect(typical.dniWM2[0]).toBe(200)
    expect(typical.dhiWM2[0]).toBe(100)
    expect(typical.dryBulbC[0]).toBe(20)
    expect(typical.windDirectionDeg?.[0]).toBe(180)
    expect(record.elevationM).toBe(25)
  })
})

describe('a CSV carries a wind direction column when its header has one', () => {
  it('reads the Wind Direction column NSRDB style', () => {
    const record = normalizeWeather({ source: 'nsrdb-psm3', body: nsrdbCsv(true) }, AMHERST)
    expect(record.typical.windDirectionDeg).toBeDefined()
    expect(record.typical.windDirectionDeg?.[3]).toBeCloseTo(30, 5)
  })

  it('leaves the column absent where the header has none', () => {
    const record = normalizeWeather({ source: 'nsrdb-psm3', body: nsrdbCsv(false) }, AMHERST)
    expect(record.typical.windDirectionDeg).toBeUndefined()
  })
})

describe('NSRDB wind arrives at 2 m and is scaled to the 10 m convention every other source uses', () => {
  it('scales a 3 m/s NSRDB wind to about 4.01 m/s', () => {
    const record = normalizeWeather({ source: 'nsrdb-psm3', body: nsrdbCsv(false, 3) }, AMHERST)
    expect(record.typical.windSpeedMS[0]).toBeCloseTo(3 / windSpeedAt2m(1, TMY_WIND_HEIGHT_M), 5)
    expect(record.typical.provenance.datasetLabel).not.toContain('FAO-56 default')
  })

  it('leaves a PVGIS wind already at 10 m unchanged', () => {
    const record = normalizeWeather({ source: 'pvgis-sarah3', body: pvgisBody(null, 3) }, AMHERST)
    expect(record.typical.windSpeedMS[0]).toBeCloseTo(3, 5)
  })
})

describe('the near-zero wind guard replaces NSRDB wind under 1 m/s with the FAO-56 default', () => {
  it('replaces a whole year averaging 0.2 m/s with the default, and notes the swap', () => {
    const record = normalizeWeather({ source: 'nsrdb-psm3', body: nsrdbCsv(false, 0.2) }, AMHERST)
    expect(
      record.typical.windSpeedMS.every(
        (value) => Math.abs(value - NSRDB_DEFAULT_WIND_10M_MS) < 1e-5,
      ),
    ).toBe(true)
    expect(record.typical.provenance.datasetLabel).toContain('FAO-56 default')
  })

  it('guards the boundary: a scaled mean just above the threshold is left alone', () => {
    const rawMS = (NSRDB_MIN_MEAN_WIND_MS + 0.1) * windSpeedAt2m(1, TMY_WIND_HEIGHT_M)
    const record = normalizeWeather({ source: 'nsrdb-psm3', body: nsrdbCsv(false, rawMS) }, AMHERST)
    expect(record.typical.windSpeedMS[0]).toBeCloseTo(NSRDB_MIN_MEAN_WIND_MS + 0.1, 5)
    expect(record.typical.provenance.datasetLabel).not.toContain('FAO-56 default')
  })

  it('guards the boundary: a scaled mean just below the threshold is replaced', () => {
    const rawMS = (NSRDB_MIN_MEAN_WIND_MS - 0.1) * windSpeedAt2m(1, TMY_WIND_HEIGHT_M)
    const record = normalizeWeather({ source: 'nsrdb-psm3', body: nsrdbCsv(false, rawMS) }, AMHERST)
    expect(
      record.typical.windSpeedMS.every(
        (value) => Math.abs(value - NSRDB_DEFAULT_WIND_10M_MS) < 1e-5,
      ),
    ).toBe(true)
    expect(record.typical.provenance.datasetLabel).toContain('FAO-56 default')
  })

  it('leaves a genuinely calm PVGIS year untouched', () => {
    const record = normalizeWeather(
      { source: 'pvgis-sarah3', body: pvgisBody(null, 0.05) },
      AMHERST,
    )
    expect(record.typical.windSpeedMS[0]).toBeCloseTo(0.05, 5)
    expect(record.typical.provenance.datasetLabel).not.toContain('FAO-56 default')
  })
})

/**
 * The height above sea level comes with the weather. Every source answers with the elevation of
 * the cell its year was read from, each in its own spelling, so the one weather fetch a site
 * already makes carries the number and a lookup depends on no separate elevation service
 */
describe('the elevation the weather body carries', () => {
  it('reads the top-level elevation of an Open-Meteo archive answer', () => {
    expect(
      elevationOfPayload({ source: 'open-meteo', body: openMeteoBody([2023, 2024], 0.1) }),
    ).toBe(15)
  })

  it("reads PVGIS's elevation from the location it echoes back", () => {
    expect(elevationOfPayload({ source: 'pvgis-sarah3', body: pvgisBody(null) })).toBe(62)
  })

  it('reads the third coordinate of the point NASA POWER answered for', () => {
    expect(elevationOfPayload({ source: 'nasa-power', body: powerBody(2023, null) })).toBe(153)
  })

  it('reads the Elevation field of a CSV metadata header, NSRDB and upload alike', () => {
    expect(elevationOfPayload({ source: 'nsrdb-psm3', body: nsrdbCsv(true) })).toBe(52)
    expect(elevationOfPayload({ source: 'user-upload', body: nsrdbCsv(false) })).toBe(52)
  })

  it('is null where a body names none, for every source', () => {
    expect(
      elevationOfPayload({ source: 'open-meteo', body: openMeteoBody([2023], 0.1, null, null) }),
    ).toBeNull()
    expect(
      elevationOfPayload({ source: 'pvgis-sarah3', body: pvgisBody(null, 2, null) }),
    ).toBeNull()
    expect(
      elevationOfPayload({ source: 'nasa-power', body: powerBody(2023, null, null) }),
    ).toBeNull()
    expect(
      elevationOfPayload({ source: 'nsrdb-psm3', body: nsrdbCsv(false, undefined, null) }),
    ).toBeNull()
  })

  it("keeps a real 0 m, because sea level is an elevation and an absent answer isn't", () => {
    expect(
      elevationOfPayload({ source: 'open-meteo', body: openMeteoBody([2023], 0.1, null, 0) }),
    ).toBe(0)
  })

  it('reaches the record the site takes its typical year from', () => {
    const record = normalizeWeather(
      { source: 'open-meteo', body: openMeteoBody([2023, 2024], 0.1) },
      AMHERST,
    )
    expect(record.elevationM).toBe(15)
  })

  /**
   * POWER's ten years arrive as five merged chunks and the point travels with them, so the
   * elevation survives the join the parameters go through
   */
  it('asks POWER for the ten years in spans no longer than the cap, tiling the window', () => {
    const spans = powerSpans(2015, 2024)
    expect(spans[0]?.[0]).toBe(2015)
    expect(spans[spans.length - 1]?.[1]).toBe(2024)
    for (const [first, last] of spans) expect(last - first + 1).toBeLessThanOrEqual(3)
    for (let i = 1; i < spans.length; i += 1)
      expect(spans[i]?.[0]).toBe((spans[i - 1]?.[1] ?? 0) + 1)
  })

  it("survives the merge of POWER's chunked answers", () => {
    const merged = mergedPowerBody([
      powerBody(2023, null) as PowerBody,
      powerBody(2024, null) as PowerBody,
    ])
    expect(elevationOfPayload({ source: 'nasa-power', body: merged })).toBe(153)
  })
})

/**
 * Where each source's irradiance stands in the hour its row is laid on (Decision Record 2.5a, which
 * cites every figure). The series carries one number, and `irradianceInstants` reads the sun there
 */
describe("a series carries where its source's irradiance stands in the row's hour", () => {
  const MINUTE = 60_000
  const offsetOf = (source: WeatherSourceId, body: unknown): number =>
    normalizeWeather({ source, body }, AMHERST).typical.irradianceOffsetMs

  it('puts NSRDB, an upload of its file and NASA POWER half an hour into the hour', () => {
    expect(offsetOf('nsrdb-psm3', nsrdbCsv(false))).toBe(30 * MINUTE)
    expect(offsetOf('user-upload', nsrdbCsv(false))).toBe(30 * MINUTE)
    expect(offsetOf('nasa-power', powerBody(2023, null))).toBe(30 * MINUTE)
  })

  it('puts Open-Meteo, a mean over the hour before its stamp, half an hour before the row', () => {
    const record = normalizeWeather(
      { source: 'open-meteo', body: openMeteoBody([2022, 2023], null) },
      AMHERST,
    )
    expect(record.typical.irradianceOffsetMs).toBe(-30 * MINUTE)
    expect(record.years).toHaveLength(2)
    for (const { weather } of record.years) expect(weather.irradianceOffsetMs).toBe(-30 * MINUTE)
  })

  it("rewrites PVGIS's beam in the closure and every other source's diffuse", () => {
    const closure = (source: WeatherSourceId, body: unknown) =>
      normalizeWeather({ source, body }, AMHERST).typical.closureComponent
    expect(closure('pvgis-sarah3', pvgisBody(null))).toBe('beam')
    expect(closure('nsrdb-psm3', nsrdbCsv(false))).toBeUndefined()
    expect(closure('user-upload', nsrdbCsv(false))).toBeUndefined()
    expect(closure('nasa-power', powerBody(2023, null))).toBeUndefined()
    const openMeteo = normalizeWeather(
      { source: 'open-meteo', body: openMeteoBody([2022, 2023], null) },
      AMHERST,
    )
    for (const series of [openMeteo.typical, ...openMeteo.years.map((year) => year.weather)]) {
      expect(series.closureComponent).toBeUndefined()
    }
  })

  it("reads an upload's offset off the irradiance column it names", () => {
    const upload = (irradianceColumn: string): string =>
      [
        `time,${irradianceColumn},temperature_2m (°C)`,
        ...Array.from(
          { length: HOURS_PER_TMY },
          (_, hour) => `2023-01-01T00:00,${String(500 + hour)},${String(18 + hour)}`,
        ),
      ].join('\n')
    // Open-Meteo's own column is a mean over the hour before its stamp
    expect(offsetOf('user-upload', upload('shortwave_radiation (W/m²)'))).toBe(-30 * MINUTE)
    // its `_instant` twin is a sample at the stamp, so the row's moment is the stamp itself
    expect(offsetOf('user-upload', upload('shortwave_radiation_instant (W/m²)'))).toBe(0)
    // and an NSRDB-style column is mid-hour
    expect(offsetOf('user-upload', upload('GHI'))).toBe(30 * MINUTE)
    expect(offsetOf('user-upload', nsrdbCsv(false))).toBe(30 * MINUTE)
  })

  /**
   * PVGIS's TMY as a CSV download names the same columns its API answer does, so an upload of it is
   * the same year and takes the same closure, which rewrites the beam
   */
  it("closes an upload of PVGIS's CSV as the API's answer closes", () => {
    const answer = {
      inputs: { location: { elevation: 62 } },
      outputs: {
        tmy_hourly: Array.from({ length: HOURS_PER_TMY }, (_, hour) => {
          const daylight = Math.max(0, Math.sin((Math.PI * ((hour % 24) - 6)) / 12))
          return {
            'G(h)': 800 * daylight,
            'Gb(n)': 640 * daylight,
            'Gd(h)': 160 * daylight,
            T2m: 10 + 8 * daylight,
            WS10m: 2,
            SP: 101_000,
            RH: 60,
          }
        }),
      },
    }
    const csv = [
      'time(UTC),T2m,RH,G(h),Gb(n),Gd(h),IR(h),WS10m,WD10m,SP',
      ...answer.outputs.tmy_hourly.map(
        (row) =>
          `20050101:0010,${row.T2m},${row.RH},${row['G(h)']},${row['Gb(n)']},${row['Gd(h)']},0,${row.WS10m},0,${row.SP}`,
      ),
    ].join('\n')
    const api = normalizeWeather({ source: 'pvgis-sarah3', body: answer }, AMHERST).typical
    const upload = normalizeWeather({ source: 'user-upload', body: csv }, AMHERST).typical
    expect(api.closureComponent).toBe('beam')
    expect(upload.closureComponent).toBe('beam')
    expect(upload.irradianceOffsetMs).toBe(api.irradianceOffsetMs)
    for (const column of ['ghiWM2', 'dniWM2', 'dhiWM2'] as const) {
      expect(Array.from(upload[column])).toEqual(Array.from(api[column]))
    }
  })

  it("takes PVGIS's own offset where the answer states one, and half an hour where it doesn't", () => {
    const stated = (hours: unknown): unknown => ({
      ...(pvgisBody(null) as object),
      inputs: { location: { elevation: 62, irradiance_time_offset: hours } },
    })
    expect(offsetOf('pvgis-sarah3', pvgisBody(null))).toBe(30 * MINUTE)
    expect(offsetOf('pvgis-sarah3', stated(0.5))).toBe(30 * MINUTE)
    // a SARAH answer names the minute of its satellite image
    expect(offsetOf('pvgis-sarah3', stated(0.25))).toBe(15 * MINUTE)
    // a figure that isn't a part of an hour is no figure of the answer's
    expect(offsetOf('pvgis-sarah3', stated(7))).toBe(30 * MINUTE)
    expect(offsetOf('pvgis-sarah3', stated(-0.5))).toBe(30 * MINUTE)
    expect(offsetOf('pvgis-sarah3', stated('soon'))).toBe(30 * MINUTE)
  })
})
