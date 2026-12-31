import type { LatLon } from '../types/geo'
import type { EpochMillis } from '../types/units'
import type {
  ClosureComponent,
  DecompositionModel,
  MeasuredYear,
  TmySeries,
  WeatherProvenance,
  WeatherRecord,
  WeatherSourceId,
} from '../types/weather'
import { HOURS_PER_TMY } from '../types/weather'
import { utcOffsetHoursFor } from './geocode'
import { hedged } from './hedged'
import { DEFAULT_FETCH_OPTIONS, fetchJson, fetchText } from './http'
import {
  at,
  DAYS_PER_YEAR,
  HOURS_PER_DAY,
  MONTH_LENGTH_DAYS,
  MONTH_START_DAY,
  requireCoverage,
} from './util'
import { TMY_WIND_HEIGHT_M, windSpeedAt2m } from './water'

export interface TmyRequest {
  readonly location: LatLon
  readonly source: WeatherSourceId
  readonly signal: AbortSignal | null
  /** Told once Open-Meteo has started to answer (`FetchOptions.onResponse`) */
  readonly onResponse?: () => void
}

export interface RawTmyPayload {
  readonly source: WeatherSourceId
  readonly body: unknown
}

/**
 * Years of reanalysis pulled before typical-month selection. A TMY is required, and that takes
 * more than one year
 */
export const TMY_YEAR_COUNT = 10

export const TMY_END_YEAR = 2024

export const OPEN_METEO_ATTRIBUTION =
  'Open-Meteo historical weather (ECMWF IFS and ERA5), CC BY 4.0'
export const NASA_POWER_ATTRIBUTION = 'NASA POWER, NASA Langley Research Center'
export const NASA_POWER_LICENSE = 'Public domain (US Government work)'
export const PVGIS_ATTRIBUTION = 'PVGIS v5.3, European Commission Joint Research Centre'
export const NSRDB_ATTRIBUTION = 'NREL NSRDB'

const HOURLY_VARIABLES = [
  'shortwave_radiation',
  'direct_normal_irradiance',
  'diffuse_radiation',
  'temperature_2m',
  'dew_point_2m',
  'wind_speed_10m',
  'surface_pressure',
  // rain, so a measured year can be a dry one: the typical year's balance runs on the
  // thirty-year normals, a simulated season runs on what actually fell (Decision Record 14)
  'precipitation',
  // for the rain model: which bed a panel's runoff lands on depends on where the wind
  // comes from in rain hours
  'wind_direction_10m',
].join(',')

const years = (): readonly number[] =>
  Array.from({ length: TMY_YEAR_COUNT }, (_, index) => TMY_END_YEAR - TMY_YEAR_COUNT + 1 + index)

export const preferredSourceFor = (location: LatLon): WeatherSourceId => {
  const { latitudeDeg } = location
  return latitudeDeg > 85 || latitudeDeg < -85 ? 'nasa-power' : 'open-meteo'
}

export const fetchOpenMeteoTmy = async (request: TmyRequest): Promise<RawTmyPayload> => {
  const span = years()
  const body = await fetchJson<unknown>(
    'open-meteo',
    '/v1/archive',
    new URLSearchParams({
      latitude: String(request.location.latitudeDeg),
      longitude: String(request.location.longitudeDeg),
      start_date: `${String(span[0] ?? TMY_END_YEAR)}-01-01`,
      end_date: `${String(TMY_END_YEAR)}-12-31`,
      hourly: HOURLY_VARIABLES,
      windspeed_unit: 'ms',
      timezone: 'UTC',
    }),
    {
      ...DEFAULT_FETCH_OPTIONS,
      signal: request.signal,
      onResponse: request.onResponse,
      remember: true,
    },
  )
  return { source: 'open-meteo', body }
}

/**
 * How many years of hourly data POWER will encode as JSON in one answer.
 *
 * This is a measured boundary. Asked for the whole ten-year window in one request, POWER answers
 * `422` with "please shorten your requested time extent for a JSON formatted data request", so
 * `fetchNasaPowerTmy` could NEVER succeed that way, either as the fallback it is at an ordinary
 * site or as the PREFERRED source it is beyond 85 degrees of latitude, where nothing else is
 * reached first.
 *
 * Probed at Bergen, Singapore and Tromso, with the seven parameters then requested below, and the
 * boundary is the same at all three, so it's a property of the encoding:
 *
 * | extent | answer |
 * |---|---|
 * | 2021-2024, four years | 422 |
 * | 2020-2024, five years | 422 |
 * | 2016-2018 and 2022-2024, three years | 200, 4.4 MB in 2 s |
 * | 2015-2024, ten years, as CSV | 200 |
 *
 * The window is therefore fetched in chunks and stitched back together at its full length.
 * Ten years is what makes this a climatology and a source quietly carrying a different span from
 * every other source would be exactly the kind of unlabeled difference the provenance rules here
 * exist to prevent. CSV would take it in one request and is the other honest fix, at the cost of
 * a second parser for one upstream, where this costs a few extra requests. Two years a request
 * leaves a year of margin under the cap: four years already lands on the 422, where nothing
 * behind Open-Meteo could serve a lookup at all
 */
const POWER_MAX_YEARS_PER_REQUEST = 2

/** The requested window as [firstYear, lastYear] spans no longer than POWER will encode */
export const powerSpans = (
  firstYear: number,
  lastYear: number,
): readonly (readonly [number, number])[] => {
  const spans: (readonly [number, number])[] = []
  for (let first = firstYear; first <= lastYear; first += POWER_MAX_YEARS_PER_REQUEST) {
    spans.push([first, Math.min(first + POWER_MAX_YEARS_PER_REQUEST - 1, lastYear)])
  }
  return spans
}

/**
 * The chunks put back together as the one body `fromNasaPower` already reads. POWER keys every
 * reading by `YYYYMMDDHH` under its parameter name, so the chunks share no keys and a shallow
 * merge per parameter is the whole join. The parser sorts the keys itself, so the order the
 * chunks arrive in doesn't matter.
 *
 * The point travels with the merge, because that is where POWER puts the site's elevation, and
 * every chunk answers for the same point
 */
export const mergedPowerBody = (bodies: readonly PowerBody[]): PowerBody => {
  const parameter: Record<string, Record<string, number>> = {}
  for (const body of bodies)
    for (const [name, series] of Object.entries(body.properties?.parameter ?? {}))
      parameter[name] = { ...(parameter[name] ?? {}), ...series }
  const geometry = bodies.find((body) => body.geometry !== undefined)?.geometry
  return { properties: { parameter }, ...(geometry === undefined ? {} : { geometry }) }
}

export const fetchNasaPowerTmy = async (request: TmyRequest): Promise<RawTmyPayload> => {
  const bodies: PowerBody[] = []
  // sequential, because `MIN_INTERVAL_MS` paces this upstream and five requests fired at once
  // would be five requests arriving at once
  for (const [firstYear, lastYear] of powerSpans(TMY_END_YEAR - TMY_YEAR_COUNT + 1, TMY_END_YEAR)) {
    bodies.push(
      await fetchJson<PowerBody>(
        'nasa-power',
        '/api/temporal/hourly/point',
        new URLSearchParams({
          latitude: String(request.location.latitudeDeg),
          longitude: String(request.location.longitudeDeg),
          start: `${String(firstYear)}0101`,
          end: `${String(lastYear)}1231`,
          /*
            RE, because the community decides the UNITS and the decoder below reads
            irradiance as W/m². Measured against the live API for one July day at Amherst: under
            AG, ALLSKY_SFC_SW_DWN comes back in "MJ/hr" (2.34 at noon). Under RE the same hour is
            "Wh/m^2" (649.85). Read as W/m², the AG figure is a sun 280 times too weak, enough to
            zero out a season of the example garden's panels entirely whenever this fallback
            engages, such as after an Open-Meteo rate limit
          */
          community: 'RE',
          parameters:
            'ALLSKY_SFC_SW_DWN,ALLSKY_SFC_SW_DNI,ALLSKY_SFC_SW_DIFF,T2M,T2MDEW,WS10M,PS,PRECTOTCORR,WD10M',
          format: 'JSON',
          'time-standard': 'UTC',
        }),
        { ...DEFAULT_FETCH_OPTIONS, signal: request.signal, remember: true },
      ),
    )
  }
  return { source: 'nasa-power', body: mergedPowerBody(bodies) }
}

export const fetchPvgisTmy = async (request: TmyRequest): Promise<RawTmyPayload> => {
  const body = await fetchJson<unknown>(
    'pvgis',
    '/api/v5_3/tmy',
    new URLSearchParams({
      lat: String(request.location.latitudeDeg),
      lon: String(request.location.longitudeDeg),
      outputformat: 'json',
    }),
    { ...DEFAULT_FETCH_OPTIONS, signal: request.signal },
  )
  return { source: 'pvgis-sarah3', body }
}

export const fetchNsrdbTmy = async (request: TmyRequest): Promise<RawTmyPayload> => {
  const body = await fetchText(
    'nsrdb',
    '/api/nsrdb/v2/solar/nsrdb-GOES-tmy-v4-0-0-download.csv',
    new URLSearchParams({
      wkt: `POINT(${String(request.location.longitudeDeg)} ${String(request.location.latitudeDeg)})`,
      names: 'tmy',
      interval: '60',
      utc: 'true',
    }),
    { ...DEFAULT_FETCH_OPTIONS, signal: request.signal },
  )
  return { source: 'nsrdb-psm3', body }
}

export const parseUploadedTmy = (csv: string): RawTmyPayload => ({
  source: 'user-upload',
  body: csv,
})

interface Columns {
  readonly ghi: Float32Array
  readonly dni: Float32Array
  readonly dhi: Float32Array
  readonly dryBulb: Float32Array
  readonly dewPoint: Float32Array
  readonly wind: Float32Array
  readonly pressure: Float32Array
  /** Rain in the hour, mm. All zero where the source carries none. `Stacked.precipPresent` says */
  readonly precip: Float32Array
  /**
   * The direction the wind blows from, degrees clockwise from north, all zero where the
   * source carries none, `Stacked.windDirectionPresent` says
   */
  readonly windDirection: Float32Array
}

/**
 * The years a source answered with, one column set each, and whether rain or wind
 * direction was among them
 */
interface Stacked {
  readonly years: Map<number, Columns>
  readonly precipPresent: boolean
  readonly windDirectionPresent: boolean
}

const emptyColumns = (length: number): Columns => ({
  ghi: new Float32Array(length),
  dni: new Float32Array(length),
  dhi: new Float32Array(length),
  dryBulb: new Float32Array(length),
  dewPoint: new Float32Array(length),
  wind: new Float32Array(length),
  pressure: new Float32Array(length).fill(1013.25),
  precip: new Float32Array(length),
  windDirection: new Float32Array(length),
})

const COLUMN_KEYS: readonly (keyof Columns)[] = [
  'ghi',
  'dni',
  'dhi',
  'dryBulb',
  'dewPoint',
  'wind',
  'pressure',
  'precip',
  'windDirection',
]

const isLeap = (year: number): boolean => year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0)

/**
 * Finkelstein-Schafer statistic: the mean absolute difference between the
 * candidate month's empirical CDF and the long-term CDF of the same month
 */
const finkelsteinSchafer = (candidate: readonly number[], longTerm: readonly number[]): number => {
  if (candidate.length === 0 || longTerm.length === 0) return Number.POSITIVE_INFINITY
  const sorted = [...longTerm].sort((a, b) => a - b)
  const cdf = (value: number): number => {
    let low = 0
    let high = sorted.length
    while (low < high) {
      const mid = (low + high) >> 1
      if ((sorted[mid] ?? 0) <= value) low = mid + 1
      else high = mid
    }
    return low / sorted.length
  }
  const candidateSorted = [...candidate].sort((a, b) => a - b)
  let total = 0
  for (let index = 0; index < candidateSorted.length; index += 1) {
    total += Math.abs((index + 1) / candidateSorted.length - cdf(candidateSorted[index] ?? 0))
  }
  return total / candidateSorted.length
}

const FS_WEIGHTS = { ghi: 0.5, dryBulb: 0.3, dewPoint: 0.1, wind: 0.1 } as const

/**
 * Sandia-style typical-meteorological-year assembly: pick, for each calendar
 * month, the year whose weighted Finkelstein-Schafer score is lowest
 */
export const assembleTypicalYear = (
  perYear: ReadonlyMap<number, Columns>,
): { readonly columns: Columns; readonly chosenYears: readonly number[] } => {
  const out = emptyColumns(HOURS_PER_TMY)
  const chosen: number[] = []
  for (let month = 1; month <= 12; month += 1) {
    const startDay = at(MONTH_START_DAY, month - 1)
    const days = at(MONTH_LENGTH_DAYS, month - 1)
    const startHour = startDay * HOURS_PER_DAY
    const hours = days * HOURS_PER_DAY
    const pooled = {
      ghi: [] as number[],
      dryBulb: [] as number[],
      dewPoint: [] as number[],
      wind: [] as number[],
    }
    const slices = new Map<number, Record<keyof typeof pooled, number[]>>()
    for (const [year, columns] of perYear) {
      const slice = {
        ghi: [] as number[],
        dryBulb: [] as number[],
        dewPoint: [] as number[],
        wind: [] as number[],
      }
      for (let offset = 0; offset < hours; offset += 1) {
        const index = startHour + offset
        slice.ghi.push(at(columns.ghi, index))
        slice.dryBulb.push(at(columns.dryBulb, index))
        slice.dewPoint.push(at(columns.dewPoint, index))
        slice.wind.push(at(columns.wind, index))
      }
      slices.set(year, slice)
      pooled.ghi.push(...slice.ghi)
      pooled.dryBulb.push(...slice.dryBulb)
      pooled.dewPoint.push(...slice.dewPoint)
      pooled.wind.push(...slice.wind)
    }
    let bestYear = -1
    let bestScore = Number.POSITIVE_INFINITY
    for (const [year, slice] of slices) {
      const score =
        FS_WEIGHTS.ghi * finkelsteinSchafer(slice.ghi, pooled.ghi) +
        FS_WEIGHTS.dryBulb * finkelsteinSchafer(slice.dryBulb, pooled.dryBulb) +
        FS_WEIGHTS.dewPoint * finkelsteinSchafer(slice.dewPoint, pooled.dewPoint) +
        FS_WEIGHTS.wind * finkelsteinSchafer(slice.wind, pooled.wind)
      if (score < bestScore) {
        bestScore = score
        bestYear = year
      }
    }
    const winner = perYear.get(bestYear)
    if (winner !== undefined) {
      for (const key of COLUMN_KEYS) {
        out[key].set(winner[key].subarray(startHour, startHour + hours), startHour)
      }
      chosen.push(bestYear)
    }
  }
  return { columns: out, chosenYears: chosen }
}

/** Drops February 29 so every calendar year is 8760 h on the same day grid */
const stackByYear = (
  timestamps: readonly string[],
  read: (index: number) => Record<keyof Columns, number>,
): Map<number, Columns> => {
  const stacked = new Map<number, Columns>()
  const cursor = new Map<number, number>()
  for (let index = 0; index < timestamps.length; index += 1) {
    const stamp = timestamps[index] ?? ''
    const year = Number(stamp.slice(0, 4))
    if (!Number.isFinite(year)) continue
    if (stamp.slice(5, 10) === '02-29') continue
    const columns = stacked.get(year) ?? emptyColumns(HOURS_PER_TMY)
    stacked.set(year, columns)
    const position = cursor.get(year) ?? 0
    if (position >= HOURS_PER_TMY) continue
    const values = read(index)
    for (const key of COLUMN_KEYS) columns[key][position] = values[key]
    cursor.set(year, position + 1)
  }
  for (const [year, count] of cursor) {
    if (count < HOURS_PER_TMY * 0.95) stacked.delete(year)
  }
  return stacked
}

interface OpenMeteoBody {
  readonly hourly?: {
    readonly time?: readonly string[]
    readonly shortwave_radiation?: readonly (number | null)[]
    readonly direct_normal_irradiance?: readonly (number | null)[]
    readonly diffuse_radiation?: readonly (number | null)[]
    readonly temperature_2m?: readonly (number | null)[]
    readonly dew_point_2m?: readonly (number | null)[]
    readonly wind_speed_10m?: readonly (number | null)[]
    readonly surface_pressure?: readonly (number | null)[]
    readonly precipitation?: readonly (number | null)[]
    readonly wind_direction_10m?: readonly (number | null)[]
  }
}

const numberOf = (raw: unknown): number | null => {
  if (typeof raw !== 'number' && (typeof raw !== 'string' || raw.trim().length === 0)) return null
  const value = Number(raw)
  return Number.isFinite(value) ? value : null
}

/**
 * Irradiance and dry-bulb temperature are the two series with no honest substitute: absent
 * components are split from the global by the model the timestep permits (`resolveWeather`), absent
 * humidity and wind fall back to Hargreaves-Samani, absent pressure to the standard atmosphere. So
 * only these two are counted, and a response that doesn't carry them is refused. It's never read
 * as a real 0 W/m2, 0 C year
 */
const TMY_SUBJECT = 'a typical meteorological year needs'

const countPresent = (series: readonly unknown[] | undefined, length: number): number => {
  let present = 0
  for (let index = 0; index < length; index += 1) {
    if (numberOf(series?.[index]) !== null) present += 1
  }
  return present
}

const numberAt = (series: readonly (number | null)[] | undefined, index: number): number =>
  series?.[index] ?? 0

const fromOpenMeteo = (body: OpenMeteoBody): Stacked => {
  const hourly = body.hourly ?? {}
  const time = hourly.time ?? []
  const required = [hourly.shortwave_radiation, hourly.temperature_2m]
  requireCoverage({
    upstream: 'Open-Meteo',
    cadence: 'hourly',
    subject: TMY_SUBJECT,
    present: required.reduce((total, series) => total + countPresent(series, time.length), 0),
    expected: time.length * required.length,
  })
  return {
    years: stackByYear(time, (index) => ({
      ghi: numberAt(hourly.shortwave_radiation, index),
      dni: numberAt(hourly.direct_normal_irradiance, index),
      dhi: numberAt(hourly.diffuse_radiation, index),
      dryBulb: numberAt(hourly.temperature_2m, index),
      dewPoint: numberAt(hourly.dew_point_2m, index),
      wind: numberAt(hourly.wind_speed_10m, index),
      pressure: numberAt(hourly.surface_pressure, index) || 1013.25,
      precip: numberAt(hourly.precipitation, index),
      windDirection: numberAt(hourly.wind_direction_10m, index),
    })),
    // a dry decade is all zeros and still present. Only an unanswered column is absent
    precipPresent: countPresent(hourly.precipitation, time.length) > 0,
    windDirectionPresent: countPresent(hourly.wind_direction_10m, time.length) > 0,
  }
}

export interface PowerBody {
  readonly properties?: { readonly parameter?: Record<string, Record<string, number>> }
  /** POWER's own point for the cell it answered from, written [lon, lat, elevation] */
  readonly geometry?: { readonly coordinates?: readonly number[] }
}

/** POWER's no-data marker, in the hourly and the daily product alike */
export const POWER_FILL = -999

const fromNasaPower = (body: PowerBody): Stacked => {
  const parameters = body.properties?.parameter ?? {}
  const keys = Object.keys(parameters.T2M ?? {}).sort()
  // -999 is POWER's no-data marker, so a filled cell is an absent reading and the 0 is a stand-in
  const value = (name: string, key: string): number => {
    const raw = numberOf(parameters[name]?.[key])
    return raw === null || raw <= POWER_FILL ? 0 : raw
  }
  const required = ['ALLSKY_SFC_SW_DWN', 'T2M']
  requireCoverage({
    upstream: 'NASA POWER',
    cadence: 'hourly',
    subject: TMY_SUBJECT,
    present: required.reduce(
      (total, name) =>
        total +
        keys.filter((key) => (numberOf(parameters[name]?.[key]) ?? POWER_FILL) > POWER_FILL).length,
      0,
    ),
    expected: keys.length * required.length,
  })
  const timestamps = keys.map(
    (key) => `${key.slice(0, 4)}-${key.slice(4, 6)}-${key.slice(6, 8)}T${key.slice(8, 10)}:00`,
  )
  return {
    years: stackByYear(timestamps, (index) => {
      const key = keys[index] ?? ''
      return {
        ghi: value('ALLSKY_SFC_SW_DWN', key),
        dni: value('ALLSKY_SFC_SW_DNI', key),
        dhi: value('ALLSKY_SFC_SW_DIFF', key),
        dryBulb: value('T2M', key),
        dewPoint: value('T2MDEW', key),
        wind: value('WS10M', key),
        pressure: value('PS', key) * 10 || 1013.25,
        // labeled "mm/day" in the hourly product, but the 24 hourly values of a day SUM to the
        // daily product's figure (at Melbourne, -37.77 144.96, 2019-06-01: hourly sum 0.59, daily
        // 0.58), so each is the millimeters that fell in its hour. Dividing by 24, as the label
        // suggests, would leave a Melbourne garden with 24 mm of rain in its driest year against
        // 737 mm in its typical one
        precip: value('PRECTOTCORR', key),
        windDirection: value('WD10M', key),
      }
    }),
    precipPresent: keys.some(
      (key) => (numberOf(parameters.PRECTOTCORR?.[key]) ?? POWER_FILL) > POWER_FILL,
    ),
    windDirectionPresent: keys.some(
      (key) => (numberOf(parameters.WD10M?.[key]) ?? POWER_FILL) > POWER_FILL,
    ),
  }
}

interface PvgisBody {
  readonly inputs?: {
    readonly location?: {
      readonly elevation?: unknown
      readonly irradiance_time_offset?: unknown
    }
    readonly meteo_data?: { readonly radiation_db?: unknown }
  }
  readonly outputs?: {
    readonly tmy_hourly?: readonly Record<string, number | string>[]
  }
  readonly meta?: unknown
}

const fromPvgis = (
  body: PvgisBody,
): { readonly columns: Columns; readonly windDirectionPresent: boolean } => {
  const rows = body.outputs?.tmy_hourly ?? []
  const columns = emptyColumns(HOURS_PER_TMY)
  const hours = Math.min(rows.length, HOURS_PER_TMY)
  let present = 0
  let windDirectionPresent = false
  for (let index = 0; index < hours; index += 1) {
    const row = rows[index] ?? {}
    const read = (key: string): number => numberOf(row[key]) ?? 0
    const ghi = numberOf(row['G(h)'])
    const dryBulb = numberOf(row.T2m)
    if (ghi !== null) present += 1
    if (dryBulb !== null) present += 1
    if (numberOf(row.WD10m) !== null) windDirectionPresent = true
    columns.ghi[index] = ghi ?? 0
    columns.dni[index] = read('Gb(n)')
    columns.dhi[index] = read('Gd(h)')
    columns.dryBulb[index] = dryBulb ?? 0
    columns.wind[index] = read('WS10m')
    columns.windDirection[index] = read('WD10m')
    columns.pressure[index] = read('SP') / 100 || 1013.25
    columns.dewPoint[index] = (dryBulb ?? 0) - (100 - read('RH')) / 5
  }
  requireCoverage({
    upstream: 'PVGIS',
    cadence: 'hourly',
    subject: TMY_SUBJECT,
    present,
    expected: hours * 2,
  })
  return { columns, windDirectionPresent }
}

const CSV_ALIASES: Readonly<Record<keyof Columns, readonly string[]>> = {
  ghi: ['ghi', 'g(h)', 'allsky_sfc_sw_dwn', 'shortwave_radiation'],
  dni: ['dni', 'gb(n)', 'allsky_sfc_sw_dni', 'direct_normal_irradiance'],
  dhi: ['dhi', 'gd(h)', 'allsky_sfc_sw_diff', 'diffuse_radiation'],
  dryBulb: ['temperature', 'temperature_2m', 't2m', 'dry bulb temperature', 'drybulb'],
  dewPoint: ['dew point', 'dew_point_2m', 't2mdew', 'dewpoint'],
  wind: ['wind speed', 'wind_speed_10m', 'ws10m', 'windspeed'],
  pressure: ['pressure', 'surface_pressure', 'sp', 'ps'],
  // read where a CSV carries it, but never reported as present: a typical-year CSV holds one
  // assembled year, and one year of rain is a sample of the record a season is drawn from
  precip: ['precipitation', 'prectotcorr', 'rain'],
  windDirection: ['wind direction', 'wind_direction_10m', 'wd10m', 'winddirection'],
}

/**
 * Whose convention an uploaded CSV's global irradiance column follows, read off its name. Open-Meteo's
 * `shortwave_radiation` is a mean over the hour before its stamp, its `_instant` twin a sample at
 * the stamp, and PVGIS's `G(h)` stands where PVGIS's does, beside a beam it computed at another
 * sun. Any other name is NSRDB's mid-hour (Decision Record 2.5a)
 */
type IrradianceColumn = 'preceding-hour-mean' | 'instant' | 'pvgis' | 'mid-hour'

const irradianceColumnOf = (name: string): IrradianceColumn => {
  if (name.startsWith('shortwave_radiation_instant')) return 'instant'
  if (name.startsWith('shortwave_radiation')) return 'preceding-hour-mean'
  return name.startsWith('g(h)') ? 'pvgis' : 'mid-hour'
}

export const csvHasNoIrradiance = (upstream: string): Error =>
  new Error(
    `${upstream} carries no recognizable global horizontal irradiance column, so there's no typical meteorological year to read from it`,
  )

export const parseCsvColumns = (
  csv: string,
  upstream = 'The TMY CSV',
): {
  readonly columns: Columns
  readonly windDirectionPresent: boolean
  readonly hours: number
  /** Whose convention the irradiance column's name is, where it names one */
  readonly irradianceColumn: IrradianceColumn
} => {
  const lines = csv.split(/\r?\n/).filter((line) => line.trim().length > 0)
  // NSRDB writes its metadata's field names above the column header, "GHI Units" among them, so
  // the header is the first line naming irradiance with a row of numbers under it, and the first
  // line naming it at all only where no such line exists
  const namesIrradiance = (line: string): boolean =>
    /ghi|shortwave|allsky_sfc_sw_dwn|g\(h\)/i.test(line)
  const aboveRows = lines.findIndex(
    (line, index) => namesIrradiance(line) && /^\s*-?\d/.test(lines[index + 1] ?? ''),
  )
  const headerIndex = aboveRows >= 0 ? aboveRows : lines.findIndex(namesIrradiance)
  const columns = emptyColumns(HOURS_PER_TMY)
  // an all-zero year is a fabricated one: refuse the file
  if (headerIndex < 0) throw csvHasNoIrradiance(upstream)
  const header = (lines[headerIndex] ?? '').split(',').map((cell) => cell.trim().toLowerCase())
  const indexOf = (key: keyof Columns): number =>
    header.findIndex((cell) =>
      (CSV_ALIASES[key] as readonly string[]).some(
        (alias) => cell === alias || cell.startsWith(alias),
      ),
    )
  const positions = Object.fromEntries(COLUMN_KEYS.map((key) => [key, indexOf(key)])) as Record<
    keyof Columns,
    number
  >
  let rows = 0
  let present = 0
  for (let row = 0; row < HOURS_PER_TMY && headerIndex + 1 + row < lines.length; row += 1) {
    const cells = (lines[headerIndex + 1 + row] ?? '').split(',')
    for (const key of COLUMN_KEYS) {
      const position = positions[key]
      if (position < 0) continue
      const value = numberOf(cells[position])
      if (value !== null) columns[key][row] = value
      if (key === 'ghi' || key === 'dryBulb') present += value === null ? 0 : 1
    }
    rows += 1
  }
  requireCoverage({
    upstream,
    cadence: 'hourly',
    subject: TMY_SUBJECT,
    present,
    expected: rows * 2,
  })
  // unlike rain, a typical year's wind directions are usable, so the header alone is enough
  return {
    columns,
    windDirectionPresent: positions.windDirection >= 0,
    hours: rows,
    irradianceColumn: irradianceColumnOf(header[positions.ghi] ?? ''),
  }
}

/**
 * The elevation in a TMY CSV's metadata header. NSRDB writes the field names on the first line
 * and their values on the second, one of the names being `Elevation`. Null where a file has no
 * such column, as an uploaded CSV of bare hourly rows has none
 */
const csvElevation = (csv: string): number | null => {
  const [names, values] = csv.split(/\r?\n/).filter((line) => line.trim().length > 0)
  const column = (names ?? '')
    .split(',')
    .findIndex((cell) => cell.trim().toLowerCase() === 'elevation')
  return column < 0 ? null : numberOf((values ?? '').split(',')[column])
}

/**
 * The site's height above sea level, read off the weather body itself.
 *
 * Every source here answers with the elevation of the cell it interpolated the year from, each in
 * its own spelling: Open-Meteo puts it at the top of the archive body, PVGIS under its inputs,
 * POWER as the third coordinate of the point, NSRDB in a CSV metadata column. So the one weather
 * fetch a site already makes carries the number, and a lookup depends on no separate elevation
 * service.
 *
 * Null where a body names none, and 0 stays 0, because sea level is a real elevation
 */
export const elevationOfPayload = (payload: RawTmyPayload): number | null => {
  if (payload.source === 'nsrdb-psm3' || payload.source === 'user-upload')
    return csvElevation(String(payload.body))
  const body = payload.body
  if (typeof body !== 'object' || body === null) return null
  if (payload.source === 'open-meteo')
    return numberOf((body as { readonly elevation?: unknown }).elevation)
  if (payload.source === 'pvgis-sarah3')
    return numberOf((body as PvgisBody).inputs?.location?.elevation)
  return numberOf((body as PowerBody).geometry?.coordinates?.[2])
}

const provenanceFor = (
  source: WeatherSourceId,
  yearsCovered: readonly number[],
  typical: boolean,
): WeatherProvenance => {
  const table: Readonly<
    Record<
      WeatherSourceId,
      { label: string; measured: string; license: string; attribution: string }
    >
  > = {
    'open-meteo': {
      label: 'Open-Meteo typical meteorological year',
      measured: 'Open-Meteo historical weather, the calendar year',
      license: 'CC BY 4.0',
      attribution: OPEN_METEO_ATTRIBUTION,
    },
    'nasa-power': {
      label: 'NASA POWER hourly typical meteorological year',
      measured: 'NASA POWER hourly record, the calendar year',
      license: NASA_POWER_LICENSE,
      attribution: NASA_POWER_ATTRIBUTION,
    },
    'pvgis-sarah3': {
      label: 'PVGIS v5.3 TMY',
      measured: 'PVGIS v5.3, the calendar year',
      license: 'PVGIS terms of use, non-AJAX access only',
      attribution: PVGIS_ATTRIBUTION,
    },
    'nsrdb-psm3': {
      label: 'NREL NSRDB GOES TMY',
      measured: 'NREL NSRDB GOES, the calendar year',
      license: 'NREL data policy',
      attribution: NSRDB_ATTRIBUTION,
    },
    'user-upload': {
      label: 'User-supplied TMY CSV',
      measured: 'User-supplied CSV, the calendar year',
      license: 'unknown',
      attribution: 'User upload',
    },
  }
  const entry = table[source]
  return {
    // a measured year names itself, because a series that could pass for the typical one is
    // exactly the unlabeled difference Decision Record 4 exists to prevent
    datasetLabel: typical ? entry.label : `${entry.measured} ${String(yearsCovered[0] ?? '')}`,
    yearsCovered,
    license: entry.license,
    attribution: entry.attribution,
    retrievedUtcMillis: Date.now() as EpochMillis,
    isTypicalMeteorologicalYear: typical,
  }
}

const componentsPresent = (columns: Columns): boolean => {
  for (let index = 0; index < columns.ghi.length; index += 1) {
    if (at(columns.dni, index) > 0 || at(columns.dhi, index) > 0) return true
  }
  return false
}

interface PackOptions {
  /** The calendar year the timestamps are laid on: the end of the window for a typical year */
  readonly baseYear: number
  readonly typical: boolean
  readonly precipPresent: boolean
  readonly windDirectionPresent: boolean
  /** The figure an answer states for itself, which stands in for its source's entry in the table */
  readonly irradianceOffsetMs?: number
  /** The closure an upload's column names, which stands in for its source's entry in the table */
  readonly closureComponent?: ClosureComponent
}

const MS_PER_MINUTE = 60_000
const MS_PER_HOUR = 60 * MS_PER_MINUTE

/**
 * Where each source's irradiance stands in the hour `pack` lays its row on, in milliseconds from
 * that hour's start (`TmySeries.irradianceOffsetMs`). `normalizeWeather` lays a source's rows on UTC
 * hours 0 to 8759 in the order they arrive and ignores their stamps, so each figure is read against
 * that layout. Decision Record 2.5a cites every figure.
 *
 * - NSRDB: stamped :30 (the Minute column holds 30), and its hourly irradiance stands for the
 *   middle of the hour, so +30 minutes. The NSRDB's own data pages don't define the stamp, NREL's
 *   SAM team does, and the file's GHI = DNI cos z + DHI closes at the :30 sun in every sunlit hour
 * - An uploaded CSV goes through the NSRDB parser and takes NSRDB's figure, except where its
 *   irradiance column is Open-Meteo's `shortwave_radiation`, a mean over the hour before its
 *   stamp, which takes Open-Meteo's, or its `shortwave_radiation_instant`, a sample at the stamp,
 *   which stands at the stamp itself
 * - NASA POWER: a mean over the UTC hour its key names, so +30 minutes. POWER's own pages don't say
 *   what hour 00 marks. The figure rests on the CERES SYN1deg hour boxes under its solar fluxes
 * - PVGIS: stamped HH:00 for irradiance that belongs to HH:30 (ERA5) or HH:MM (SARAH), which the
 *   answer states as `irradiance_time_offset`, so +30 minutes only where the answer says nothing
 * - Open-Meteo: a mean over the hour before its stamp, so -30 minutes. Its row is laid an hour late,
 *   because the stamp is where the mean ends, and that placement is left as it is
 */
const IRRADIANCE_OFFSET_MS: Readonly<Record<WeatherSourceId, number>> = {
  'open-meteo': -30 * MS_PER_MINUTE,
  'nasa-power': 30 * MS_PER_MINUTE,
  'pvgis-sarah3': 30 * MS_PER_MINUTE,
  'nsrdb-psm3': 30 * MS_PER_MINUTE,
  'user-upload': 30 * MS_PER_MINUTE,
}

/**
 * The sources whose closure rewrites the beam and keeps the global and the diffuse (Decision Record
 * 2.5a). PVGIS's irradiance stands at HH:30 but it computed its `Gb(n)` at the HH:00 sun, so closed
 * at the sun of the moment its irradiance is documented for, the file's own beam misses most
 * sunlit hours. An uploaded CSV with PVGIS's `G(h)` column takes the same closure. Every other
 * source's closure rewrites the diffuse
 */
const CLOSURE_COMPONENT: Partial<Record<WeatherSourceId, ClosureComponent>> = {
  'pvgis-sarah3': 'beam',
}

/**
 * What an uploaded CSV's irradiance column changes about the upload's own entries in the two
 * tables above. A mean over the hour before the stamp takes Open-Meteo's offset, a sample at the
 * stamp stands at the stamp itself, and PVGIS's column takes PVGIS's closure
 */
const UPLOAD_COLUMN: Readonly<
  Record<
    IrradianceColumn,
    { readonly irradianceOffsetMs?: number; readonly closureComponent?: ClosureComponent }
  >
> = {
  'preceding-hour-mean': { irradianceOffsetMs: IRRADIANCE_OFFSET_MS['open-meteo'] },
  instant: { irradianceOffsetMs: 0 },
  pvgis: { closureComponent: CLOSURE_COMPONENT['pvgis-sarah3'] },
  'mid-hour': {},
}

/** PVGIS's own offset, written in hours under the location in answers from December 2024 on */
const pvgisOffsetMs = (body: PvgisBody): number => {
  const hours = numberOf(body.inputs?.location?.irradiance_time_offset)
  return hours !== null && hours >= 0 && hours < 1
    ? hours * MS_PER_HOUR
    : IRRADIANCE_OFFSET_MS['pvgis-sarah3']
}

const MARCH_FIRST_HOUR = at(MONTH_START_DAY, 2) * HOURS_PER_DAY

const pack = (
  source: WeatherSourceId,
  columns: Columns,
  yearsCovered: readonly number[],
  utcOffsetHours: number,
  options: PackOptions,
): TmySeries => {
  const startUtcMillis = Date.UTC(options.baseYear, 0, 1) as EpochMillis
  // the series has no February 29, so in a leap year the hours from March 1 on land a day later
  const leapDayHours = isLeap(options.baseYear) ? HOURS_PER_DAY : 0
  const utcMillis = new Float64Array(HOURS_PER_TMY)
  for (let hour = 0; hour < HOURS_PER_TMY; hour += 1) {
    const calendarHour = hour < MARCH_FIRST_HOUR ? hour : hour + leapDayHours
    utcMillis[hour] = startUtcMillis + calendarHour * 3_600_000
  }
  const decomposition: DecompositionModel = componentsPresent(columns) ? 'passthrough' : 'erbs'
  const closureComponent = options.closureComponent ?? CLOSURE_COMPONENT[source]
  return {
    source,
    decomposition,
    utcOffsetHours,
    startUtcMillis,
    utcMillis,
    irradianceOffsetMs: options.irradianceOffsetMs ?? IRRADIANCE_OFFSET_MS[source],
    ...(closureComponent === undefined ? {} : { closureComponent }),
    ghiWM2: columns.ghi,
    dniWM2: columns.dni,
    dhiWM2: columns.dhi,
    dryBulbC: columns.dryBulb,
    dewPointC: columns.dewPoint,
    windSpeedMS: columns.wind,
    pressureMb: columns.pressure,
    ...(options.precipPresent ? { precipMm: columns.precip } : {}),
    ...(options.windDirectionPresent ? { windDirectionDeg: columns.windDirection } : {}),
    provenance: provenanceFor(source, yearsCovered, options.typical),
  }
}

const TYPICAL_PACK = { baseYear: TMY_END_YEAR, typical: true } as const

/**
 * The NSRDB's wind is MERRA-2's 2 m surface wind, where every other source here reports 10 m.
 * NREL's own NSRDB builder (github.com/NREL/nsrdb, `nsrdb/config/var_descriptions.csv`) documents
 * `wind_speed` as "Wind speed at 2 meters above the surface" and computes it from MERRA-2's U2M
 * and V2M. NREL's SAM lead Paul Gilman, on the SAM forum thread "NSRDB vs wind speed estimation"
 * (https://sam.nlr.gov/forum/forum-general/4019-nsrdb-vs-wind-speed-estimation.html), corroborates
 * it: "The MERRA2 wind speed data is at 2 meters above the ground." The public API exposes only
 * this 2 m column. The factor below is the same FAO-56 profile `windSpeedAt2m` runs the other way,
 * so the round trip for ET0 is exact
 */
const NSRDB_WIND_2M_TO_10M = 1 / windSpeedAt2m(1, TMY_WIND_HEIGHT_M)

/**
 * No inhabited place has an annual mean 10 m wind below about 1 m/s. NSRDB TMY at Amherst MA
 * (42.37, -72.52) averages 0.16 m/s with 4,649 of 8,760 hours at exactly 0, and at Springfield MA
 * 0.15 m/s with 4,905 zero hours, where PVGIS's 10 m wind at the same point averages 2.1 m/s.
 * NASA POWER's own MERRA-2 WS2M at Amherst averages 0.09 m/s against 1.54 at 10 m, so the figure
 * is the model's own physics: over cells MERRA-2 treats as rough (forest), its 2 m wind runs near
 * zero
 */
export const NSRDB_MIN_MEAN_WIND_MS = 1.0

/**
 * FAO-56's own missing-data default, 2 m/s at 2 m where no wind record exists, brought to the
 * 10 m convention with the same factor the record itself is scaled by
 */
export const NSRDB_DEFAULT_WIND_10M_MS = 2 * NSRDB_WIND_2M_TO_10M

/**
 * Appended to the typical year's label when the guard above replaces a near-zero NSRDB wind
 * column, so the source of the number is visible where the number itself is shown
 */
const NSRDB_NEAR_ZERO_WIND_NOTE =
  'wind set to the FAO-56 default, because this record has almost none'

/**
 * The typical year, and every measured year it was assembled from.
 *
 * `assembleTypicalYear` builds the typical year from the stack, and the measured years are returned
 * beside it. They're the site's own record of how much a year can differ from the typical one,
 * which is the one thing a typical year can't say, and a season simulation draws its drought from
 * them (Decision Record 14). Sources that ship a typical year and nothing else hand back an empty
 * list, which the simulation says out loud
 */
export const normalizeWeather = (payload: RawTmyPayload, location: LatLon): WeatherRecord => {
  // the longitude's whole-hour guess. `resolveSite` stamps the site's zone over it
  const utcOffsetHours = utcOffsetHoursFor(location)
  const elevationM = elevationOfPayload(payload)
  if (payload.source === 'open-meteo' || payload.source === 'nasa-power') {
    const stacked =
      payload.source === 'open-meteo'
        ? fromOpenMeteo(payload.body as OpenMeteoBody)
        : fromNasaPower(payload.body as PowerBody)
    const { columns, chosenYears } = assembleTypicalYear(stacked.years)
    const { precipPresent, windDirectionPresent } = stacked
    const typical = pack(payload.source, columns, chosenYears, utcOffsetHours, {
      ...TYPICAL_PACK,
      precipPresent,
      windDirectionPresent,
    })
    const years: MeasuredYear[] = [...stacked.years.entries()]
      .sort(([a], [b]) => a - b)
      .map(([year, yearColumns]) => ({
        year,
        weather: pack(payload.source, yearColumns, [year], utcOffsetHours, {
          baseYear: year,
          typical: false,
          precipPresent,
          windDirectionPresent,
        }),
      }))
    return { typical, years, elevationM }
  }
  const single = { ...TYPICAL_PACK, precipPresent: false }
  if (payload.source === 'pvgis-sarah3') {
    const body = payload.body as PvgisBody
    const { columns, windDirectionPresent } = fromPvgis(body)
    const typical = pack(payload.source, columns, [], utcOffsetHours, {
      ...single,
      windDirectionPresent,
      irradianceOffsetMs: pvgisOffsetMs(body),
    })
    // PVGIS picks its radiation database by the place, SARAH-3 on the Meteosat disk and ERA5
    // elsewhere (Amherst answers PVGIS-ERA5), and names the choice, so the label carries it
    const database = body.inputs?.meteo_data?.radiation_db
    const provenance =
      typeof database === 'string' && database !== ''
        ? {
            ...typical.provenance,
            datasetLabel: `${typical.provenance.datasetLabel} (${database})`,
          }
        : typical.provenance
    return { typical: { ...typical, provenance }, years: [], elevationM }
  }
  const label = payload.source === 'nsrdb-psm3' ? 'NSRDB' : 'The uploaded CSV'
  const { columns, windDirectionPresent, hours, irradianceColumn } = parseCsvColumns(
    String(payload.body),
    label,
  )
  let windIsNearZero = false
  if (payload.source === 'nsrdb-psm3') {
    let windTotalMS = 0
    for (let hour = 0; hour < columns.wind.length; hour += 1) {
      const scaled = at(columns.wind, hour) * NSRDB_WIND_2M_TO_10M
      columns.wind[hour] = scaled
      windTotalMS += scaled
    }
    // over the hours the file carried, since the column is allocated for a whole year and a
    // short answer's trailing zeros would read as a calm one
    windIsNearZero = hours > 0 && windTotalMS / hours < NSRDB_MIN_MEAN_WIND_MS
    if (windIsNearZero) columns.wind.fill(NSRDB_DEFAULT_WIND_10M_MS)
  }
  const typical = pack(payload.source, columns, [], utcOffsetHours, {
    ...single,
    windDirectionPresent,
    // an upload takes the convention its irradiance column names
    ...(payload.source === 'user-upload' ? UPLOAD_COLUMN[irradianceColumn] : {}),
  })
  const provenance = windIsNearZero
    ? {
        ...typical.provenance,
        datasetLabel: `${typical.provenance.datasetLabel} (${NSRDB_NEAR_ZERO_WIND_NOTE})`,
      }
    : typical.provenance
  return { typical: { ...typical, provenance }, years: [], elevationM }
}

export const normalizeTmy = (payload: RawTmyPayload, location: LatLon): TmySeries =>
  normalizeWeather(payload, location).typical

/**
 * The bounds a year of weather on this planet stays inside, and the sentence for one that doesn't.
 * Null where the record is plausible.
 *
 * Exists because the fallback chain below swallows a source's failure and moves on, which is
 * right for a timeout and catastrophic for a unit: an Open-Meteo rate limit can send the
 * lookup to NASA POWER, whose hourly irradiance under the AG community is MJ/hr, and reading it
 * as W/m² runs a season on a sun 280 times too weak, 0 kWh from three rows of panels and
 * 24 meters of rain in the driest year, without a word. A source whose year can't have happened
 * is a source that failed, and it falls through to the next like any other failure.
 *
 * The floor is a third of the darkest inhabited place's annual sum (Tromsø, about 750 kWh/m²)
 * and the ceiling is above the Atacama's. Rain stops above Mawsynram's 11,871 mm. Wide on
 * purpose: these catch a wrong unit and let a wet year through
 */
export const implausibleWeather = (record: WeatherRecord): string | null => {
  const series = [record.typical, ...record.years.map((entry) => entry.weather)]
  for (const weather of series) {
    const label = weather.provenance.datasetLabel
    let ghiWh = 0
    for (const value of weather.ghiWM2) ghiWh += value
    const ghiKwh = ghiWh / 1000
    if (ghiKwh < MIN_ANNUAL_GHI_KWH_M2 || ghiKwh > MAX_ANNUAL_GHI_KWH_M2) {
      return `${label}: ${String(Math.round(ghiKwh))} kWh/m² of sun in the year, which no place on Earth gets`
    }
    if (weather.precipMm !== undefined) {
      let rain = 0
      for (const value of weather.precipMm) rain += value
      if (rain > MAX_ANNUAL_RAIN_MM) {
        return `${label}: ${String(Math.round(rain))} mm of rain in the year, which no place on Earth gets`
      }
    }
  }
  return null
}

export const MIN_ANNUAL_GHI_KWH_M2 = 250
export const MAX_ANNUAL_GHI_KWH_M2 = 3000
export const MAX_ANNUAL_RAIN_MM = 13_000

/**
 * How long Open-Meteo has to start answering the ten years of hours before the sources behind it
 * are asked as well. In its slow spells it hasn't started when the proxy gives up at 15 s. PVGIS,
 * the next in line, answers its typical year in about 4 s, with no measured years behind it and no
 * rain. NASA POWER, behind PVGIS, answers ten measured years in about 10 s (measured)
 */
const HOURLY_HEAD_START_MS = 8_000

export const fetchWeather = async (request: TmyRequest): Promise<WeatherRecord> => {
  const fetchers: Readonly<Record<WeatherSourceId, (r: TmyRequest) => Promise<RawTmyPayload>>> = {
    'open-meteo': fetchOpenMeteoTmy,
    'nasa-power': fetchNasaPowerTmy,
    'pvgis-sarah3': fetchPvgisTmy,
    'nsrdb-psm3': fetchNsrdbTmy,
    'user-upload': () => Promise.reject(new Error('user-upload requires parseUploadedTmy')),
  }
  /** One source's answer, read and checked: a whole record, or a refusal that says why not */
  const recordFrom = async (asked: TmyRequest): Promise<WeatherRecord> => {
    const record = normalizeWeather(await fetchers[asked.source](asked), asked.location)
    const why = implausibleWeather(record)
    if (why !== null)
      throw new Error(`${asked.source} answered a year that can't have happened (${why})`)
    return record
  }
  /** The sources one after another until one gives a record, or the last one's refusal */
  const inTurn = async (
    sources: readonly WeatherSourceId[],
    signal: AbortSignal | null,
  ): Promise<WeatherRecord> => {
    let lastError: unknown = null
    for (const source of sources) {
      if (source === 'user-upload') continue
      try {
        return await recordFrom({ ...request, source, signal })
      } catch (error) {
        if (signal?.aborted === true) throw error
        lastError = error
      }
    }
    throw lastError instanceof Error ? lastError : new Error('no TMY source available')
  }
  /*
    PVGIS ahead of NASA POWER, measured: PVGIS answers its whole typical year in about 4 s
    (Amherst, 1.27 MB) where POWER's hourly endpoint is five sequential two-year chunks at up
    to 12 s each. The cost is a typical year with no measured years behind it, which the season
    simulation says out loud. The Set keeps a polar site, whose preferred source is POWER, from
    asking it a second time
  */
  const order = [
    ...new Set<WeatherSourceId>([request.source, 'pvgis-sarah3', 'nasa-power', 'nsrdb-psm3']),
  ]
  if (request.source !== 'open-meteo') return inTurn(order, request.signal)

  // Open-Meteo leads `order`. The rest of it starts beside Open-Meteo after the head start, or at
  // once where Open-Meteo refuses, and the first whole record wins
  let restError: unknown = null
  try {
    return await hedged(
      (signal, onResponse) => recordFrom({ ...request, signal, onResponse }),
      (signal) =>
        inTurn(order.slice(1), signal).catch((error: unknown) => {
          restError = error
          throw error
        }),
      { afterMs: HOURLY_HEAD_START_MS, signal: request.signal },
    )
  } catch (error) {
    if (request.signal?.aborted === true) throw error
    // `hedged` raises the Open-Meteo refusal. Where every source refused, the last one's is raised
    throw restError ?? error
  }
}

export const fetchTmy = async (request: TmyRequest): Promise<TmySeries> =>
  (await fetchWeather(request)).typical

export const dayCount = DAYS_PER_YEAR
