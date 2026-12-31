import { afterEach, beforeEach, describe, expect, it, mock } from 'bun:test'
import { vi } from '../../test/vi'
import type { FetchOptions, UpstreamId } from './http'

const fetchJson = vi.fn()
const fetchText = vi.fn()

/* captured before the mock is installed, so the spread carries the real module */
const actualHttp = await import('./http')
mock.module('./http', () => ({ ...actualHttp, fetchJson, fetchText }))

const {
  climateNormalsAt,
  dailyNormalsAt,
  hardinessAt,
  koppenAt,
  resetStaticLayerCache,
  usdaZoneLabel,
  zoneAt,
} = await import('./static-layers')
const { geocode, reverseGeocode } = await import('./geocode')
const { resolveSite } = await import('./site')
const {
  fetchNasaPowerTmy,
  fetchWeather,
  normalizeTmy,
  parseCsvColumns,
  TMY_END_YEAR,
  TMY_YEAR_COUNT,
} = await import('./tmy')

const LOCATION = { latitudeDeg: 42.37, longitudeDeg: -72.52 } as Parameters<typeof koppenAt>[0]

const DAYS_PER_YEAR = 365
const YEARS = 30

const stamps = (): readonly string[] => {
  const out: string[] = []
  for (let year = 1991; year <= 2020; year += 1) {
    for (let day = 1; day <= DAYS_PER_YEAR; day += 1) {
      out.push(`${String(year)}-01-${String(day).padStart(2, '0')}`)
    }
  }
  return out
}

/** The exact shape Open-Meteo returns when it has no value: the timestamps, and nulls */
const dailyBody = (fill: number | null, count = YEARS * DAYS_PER_YEAR): unknown => {
  const time = stamps()
  const series = Array.from({ length: count }, () => fill)
  return {
    daily: {
      time,
      temperature_2m_min: series,
      temperature_2m_max: series,
      temperature_2m_mean: series,
      precipitation_sum: series,
      shortwave_radiation_sum: series,
    },
  }
}

beforeEach(() => {
  fetchJson.mockReset()
  fetchText.mockReset()
  resetStaticLayerCache()
  // the bundled rasters are absent in the test environment, so the loader derives
  globalThis.fetch = vi.fn().mockResolvedValue({ ok: false }) as unknown as typeof fetch
})

/**
 * `soilAt` guards against this: `null / 10` is 0 in JavaScript, so an unguarded no-data depth would
 * become pH 0 and exclude every crop with nothing on screen to say why. The daily normals have the
 * same shape, where writing `series?.[index] ?? 0` into every normals array would produce a site
 * classified Koppen EF and USDA 10a at once. So the daily read counts the values it actually wrote
 * and rejects a response below `MIN_COVERAGE`
 */
describe('a daily-normals response with no values', () => {
  it('refuses the read, and fabricates no climate', async () => {
    fetchJson.mockResolvedValue(dailyBody(null))
    await expect(climateNormalsAt(LOCATION)).rejects.toThrow(/coverage/)
  })

  it('never reports a Koppen code or hardiness zone from zero observations', async () => {
    fetchJson.mockResolvedValue(dailyBody(null))
    // 0 C every month would read Koppen E (polar) and USDA 10a (coastal southern California) at the
    // same time, which is mutually impossible
    await expect(koppenAt(LOCATION)).rejects.toThrow()
    await expect(hardinessAt(LOCATION)).rejects.toThrow()
  })

  it('refuses a response that is merely truncated', async () => {
    // Padding 400 real readings out of 10 950 with zeros nobody reported would pull every month
    // below the only temperature the upstream actually sent
    fetchJson.mockResolvedValue(dailyBody(12, 400))
    await expect(climateNormalsAt(LOCATION)).rejects.toThrow(/coverage/)
  })

  it('accepts a response with only isolated gaps', async () => {
    const body = dailyBody(12) as { daily: Record<string, unknown[]> }
    for (const key of Object.keys(body.daily)) {
      if (key === 'time') continue
      const series = body.daily[key] as (number | null)[]
      for (let i = 0; i < series.length; i += 50) series[i] = null
    }
    fetchJson.mockResolvedValue(body)
    const normals = await climateNormalsAt(LOCATION)
    expect(Math.max(...normals.monthlyMeanTempC)).toBeCloseTo(12, 1)
  })
})

const place = (lat: unknown, lon: unknown): unknown => ({
  display_name: 'somewhere',
  lat,
  lon,
  address: { country_code: 'us' },
})

/** `Number(place.lat ?? 0)` would put a malformed geocode at 0, 0 in the Gulf of Guinea */
describe('a geocode result with no usable coordinates', () => {
  it('is rejected', async () => {
    fetchJson.mockResolvedValue([place(undefined, undefined)])
    await expect(geocode('somewhere', null)).rejects.toThrow(
      /Nominatim returned 1 result with no usable coordinates/,
    )
  })

  it("is rejected when the coordinates aren't numbers", async () => {
    fetchJson.mockResolvedValue([place('n/a', 'n/a')])
    await expect(geocode('somewhere', null)).rejects.toThrow(/no usable coordinates/)
  })

  it('is rejected when the coordinates are out of range', async () => {
    fetchJson.mockResolvedValue([place('420', '-72.52')])
    await expect(geocode('somewhere', null)).rejects.toThrow(/no usable coordinates/)
  })

  it('keeps the usable results and drops only the malformed ones', async () => {
    fetchJson.mockResolvedValue([place(undefined, undefined), place('42.37', '-72.52')])
    const hits = await geocode('somewhere', null)
    expect(hits).toHaveLength(1)
    expect(hits[0]?.location.latitudeDeg).toBe(42.37)
  })

  it('returns nothing, and refuses nothing, when the search simply found no place', async () => {
    fetchJson.mockResolvedValue([])
    await expect(geocode('somewhere', null)).resolves.toEqual([])
  })

  /**
   * Seven Amhersts: in the upstream's own order, a grower in Massachusetts can end up building a
   * garden in Virginia. With a place to lean on, the search carries it, coarsened so a town's
   * visitors share one cached answer. Without one it asks plainly
   */
  it('leans a search toward the current place, and asks plainly without one', async () => {
    fetchJson.mockResolvedValue([place('42.37', '-72.52')])
    await geocode('amherst', null, LOCATION)
    const leaned = fetchJson.mock.calls[0]?.[2] as URLSearchParams
    expect(leaned.get('viewbox')).toBe('-75.5,39.4,-69.5,45.4')
    expect(leaned.get('bounded')).toBeNull()
    fetchJson.mockClear()
    await geocode('amherst', null)
    const plain = fetchJson.mock.calls[0]?.[2] as URLSearchParams
    expect(plain.get('viewbox')).toBeNull()
  })

  it('refuses a reverse geocode that would answer 0, 0', async () => {
    fetchJson.mockResolvedValue(place(undefined, undefined))
    await expect(reverseGeocode(LOCATION, null)).rejects.toThrow(/no usable coordinates/)
  })
})

const HOURS = 8760

const hourlyBody = (fill: number | null, shortwave: number | null = fill): unknown => {
  const series = Array.from({ length: HOURS }, () => fill)
  return {
    // the height above sea level the archive answers with, which is where a site's elevation
    // comes from
    elevation: 50,
    hourly: {
      time: Array.from(
        { length: HOURS },
        (_, i) => `2024-01-01T${String(i % 24).padStart(2, '0')}:00`,
      ),
      shortwave_radiation: Array.from({ length: HOURS }, () => shortwave),
      temperature_2m: series,
    },
  }
}

/** POWER's daily body for the years asked, keyed the way POWER keys days, one value throughout */
const powerDailyBody = (firstYear: number, lastYear: number, fill: number): unknown => {
  const keys: string[] = []
  for (let year = firstYear; year <= lastYear; year += 1) {
    for (let day = 0; day < DAYS_PER_YEAR; day += 1) {
      keys.push(new Date(Date.UTC(year, 0, 1 + day)).toISOString().slice(0, 10).replace(/-/g, ''))
    }
  }
  const series = Object.fromEntries(keys.map((key) => [key, fill]))
  return {
    properties: {
      parameter: {
        T2M_MIN: series,
        T2M_MAX: series,
        T2M: series,
        PRECTOTCORR: series,
        ALLSKY_SFC_SW_DWN: series,
      },
    },
  }
}

const yearsOf = (params: URLSearchParams): readonly [number, number] => [
  Number(String(params.get('start')).slice(0, 4)),
  Number(String(params.get('end')).slice(0, 4)),
]

const openMeteoRefuses = (): Promise<never> =>
  Promise.reject(
    new actualHttp.UpstreamError('open-meteo', 429, 'open-meteo responded 429: hourly', 'hour'),
  )

const powerRefuses = (): Promise<never> =>
  Promise.reject(new actualHttp.UpstreamError('nasa-power', 503, 'nasa-power responded 503'))

/**
 * The daily normals come from NASA POWER, with Open-Meteo behind it the way the hourly leg falls
 * through, so one service's refusal alone can't fail the whole site resolve, and they say which
 * service answered
 */
describe('the daily normals come from NASA POWER, with Open-Meteo behind it', () => {
  const powerAnswers =
    (fill: number) =>
    (upstream: unknown, _path: unknown, params: URLSearchParams): Promise<unknown> =>
      upstream === 'nasa-power'
        ? Promise.resolve(powerDailyBody(...yearsOf(params), fill))
        : openMeteoRefuses()

  const openMeteoAnswers =
    (body: unknown) =>
    (upstream: unknown): Promise<unknown> =>
      upstream === 'open-meteo' ? Promise.resolve(body) : powerRefuses()

  it('answers from POWER, names the source, and asks nobody else', async () => {
    fetchJson.mockImplementation(powerAnswers(12))
    const normals = await climateNormalsAt(LOCATION)
    expect(normals.source).toBe('nasa-power')
    expect(Math.max(...normals.monthlyMeanTempC)).toBeCloseTo(12, 1)
    expect(fetchJson.mock.calls.map(([upstream]) => upstream)).toEqual(['nasa-power'])
  })

  it('asks POWER for the five daily variables, browser-direct, all thirty years at once', async () => {
    fetchJson.mockImplementation(powerAnswers(12))
    await climateNormalsAt(LOCATION)
    const power = fetchJson.mock.calls.filter(([upstream]) => upstream === 'nasa-power')
    expect(power).toHaveLength(1)
    const [, path, params] = power[0] ?? []
    const search = params as URLSearchParams
    expect(path).toBe('/api/temporal/daily/point')
    expect(search.get('community')).toBe('RE')
    expect(search.get('parameters')).toBe('T2M_MIN,T2M_MAX,T2M,PRECTOTCORR,ALLSKY_SFC_SW_DWN')
    expect(search.get('format')).toBe('JSON')
    expect(search.get('start')).toBe('19910101')
    expect(search.get('end')).toBe('20201231')
  })

  it('answers from Open-Meteo when POWER refuses, and names the source', async () => {
    fetchJson.mockImplementation(openMeteoAnswers(dailyBody(12)))
    expect((await climateNormalsAt(LOCATION)).source).toBe('open-meteo')
    // a browser finds a kept answer by its URL, so the parameters stay in this order
    const params = fetchJson.mock.calls.find(([upstream]) => upstream === 'open-meteo')?.[2]
    expect(String(params)).toBe(
      'latitude=42.37&longitude=-72.52&start_date=1991-01-01&end_date=2020-12-31&daily=temperature_2m_min%2Ctemperature_2m_max%2Ctemperature_2m_mean%2Cprecipitation_sum%2Cshortwave_radiation_sum&timezone=auto',
    )
  })

  it('reads POWER daily irradiance as kWh/m², which Open-Meteo sums in MJ/m²', async () => {
    fetchJson.mockImplementation(openMeteoAnswers(dailyBody(18)))
    const openMeteo = await climateNormalsAt(LOCATION)
    resetStaticLayerCache()
    // 5 kWh/m²/day is 18 MJ/m²/day, so the two answers read the same daily light
    fetchJson.mockImplementation(powerAnswers(5))
    const power = await climateNormalsAt(LOCATION)
    expect(power.monthlyMeanDliMolM2Day[6]).toBeCloseTo(openMeteo.monthlyMeanDliMolM2Day[6] ?? 0, 6)
  })

  it('raises the POWER refusal itself when Open-Meteo fails as well', async () => {
    fetchJson.mockImplementation((upstream: unknown) =>
      upstream === 'open-meteo' ? openMeteoRefuses() : powerRefuses(),
    )
    await expect(climateNormalsAt(LOCATION)).rejects.toThrow(
      /the weather service is having trouble at its end/,
    )
  })

  it('asks again after a refusal', async () => {
    fetchJson.mockImplementation(() => powerRefuses())
    await expect(climateNormalsAt(LOCATION)).rejects.toThrow()
    fetchJson.mockImplementation(powerAnswers(12))
    await expect(climateNormalsAt(LOCATION)).resolves.toBeDefined()
  })
})

/** A request the test answers or refuses when it chooses */
const pending = () => {
  let resolve: (value: unknown) => void = () => undefined
  let reject: (error: unknown) => void = () => undefined
  const promise = new Promise<unknown>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

type Answer = (params: URLSearchParams, options: FetchOptions) => Promise<unknown>

/** Answers each service as told. One with no answer here says nothing at all */
const serve = (answers: Partial<Record<UpstreamId, Answer>>): void => {
  fetchJson.mockImplementation(
    (upstream: UpstreamId, _path: string, params: URLSearchParams, options: FetchOptions) =>
      answers[upstream]?.(params, options) ?? pending().promise,
  )
}

/** The services asked, each named once, in the order they were first asked */
const asked = (): readonly unknown[] => [
  ...new Set(fetchJson.mock.calls.map(([upstream]) => upstream)),
]

const optionsOf = (upstream: UpstreamId): FetchOptions | undefined =>
  fetchJson.mock.calls.find(([id]) => id === upstream)?.[3] as FetchOptions | undefined

/** Lets a chain of refusals run on while the clock is faked */
const drain = async (): Promise<void> => {
  for (let turn = 0; turn < 200; turn += 1) await Promise.resolve()
}

/**
 * NASA POWER gets a head start before Open-Meteo is asked too. The clock is faked, so the head start
 * passes exactly when the test says
 */
describe('Open-Meteo is asked beside a NASA POWER that is slow to start', () => {
  beforeEach(() => {
    vi.useFakeTimers()
  })
  afterEach(() => {
    vi.useRealTimers()
  })

  const openMeteo: Answer = () => Promise.resolve(dailyBody(12))
  const thirtyYears = powerDailyBody(1991, 2020, 12)

  it('is never asked where NASA POWER answers inside the head start', async () => {
    const power = pending()
    serve({ 'nasa-power': () => power.promise, 'open-meteo': openMeteo })
    const normals = dailyNormalsAt(LOCATION)
    await vi.advanceTimersByTimeAsync(4_000)
    power.resolve(thirtyYears)
    expect((await normals).source).toBe('nasa-power')
    await vi.advanceTimersByTimeAsync(60_000)
    expect(asked()).toEqual(['nasa-power'])
  })

  it('is asked once NASA POWER has been silent for the head start, and answers', async () => {
    serve({ 'open-meteo': openMeteo })
    const normals = dailyNormalsAt(LOCATION)
    await vi.advanceTimersByTimeAsync(4_999)
    expect(asked()).toEqual(['nasa-power'])
    await vi.advanceTimersByTimeAsync(1)
    expect(asked()).toEqual(['nasa-power', 'open-meteo'])
    expect((await normals).source).toBe('open-meteo')
    expect(optionsOf('nasa-power')?.signal?.aborted).toBe(true)
  })

  it('is left alone once NASA POWER has started to answer, however slow the rest is', async () => {
    const power = pending()
    serve({ 'nasa-power': () => power.promise, 'open-meteo': openMeteo })
    const normals = dailyNormalsAt(LOCATION)
    await vi.advanceTimersByTimeAsync(4_000)
    optionsOf('nasa-power')?.onResponse?.()
    await vi.advanceTimersByTimeAsync(60_000)
    expect(asked()).toEqual(['nasa-power'])
    power.resolve(thirtyYears)
    expect((await normals).source).toBe('nasa-power')
  })

  it('is canceled when NASA POWER answers first after all', async () => {
    const power = pending()
    serve({ 'nasa-power': () => power.promise })
    const normals = dailyNormalsAt(LOCATION)
    await vi.advanceTimersByTimeAsync(5_000)
    power.resolve(thirtyYears)
    expect((await normals).source).toBe('nasa-power')
    expect(optionsOf('open-meteo')?.signal?.aborted).toBe(true)
  })
})

/** Which way each request to Open-Meteo went, true straight from the browser */
const wentDirect = (): readonly boolean[] =>
  fetchJson.mock.calls
    .filter(([upstream]) => upstream === 'open-meteo')
    .map(([, , , options]) => (options as FetchOptions).direct === true)

describe("a place's zone is read off one day of Open-Meteo's archive", () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('asks once for a single day and names the zone, and gives null where none comes back', async () => {
    fetchJson.mockResolvedValue({ timezone: 'America/New_York', utc_offset_seconds: -18000 })
    await expect(zoneAt(LOCATION)).resolves.toEqual({
      timezone: 'America/New_York',
      utcOffsetSeconds: -18000,
    })
    const [, , params, options] = fetchJson.mock.calls[0] ?? []
    const search = params as URLSearchParams
    expect(search.get('start_date')).toBe('2020-12-31')
    expect(search.get('end_date')).toBe('2020-12-31')
    expect(search.get('daily')).toBe('temperature_2m_min')
    expect(search.get('timezone')).toBe('auto')
    // straight from the browser: behind the Worker it would wait for the ten years of hours
    expect(options).toMatchObject({ direct: true, retries: 0 })
    // a body that names no zone, then a refusal, which the Worker is asked behind
    fetchJson.mockResolvedValue(dailyBody(12))
    await expect(zoneAt(LOCATION)).resolves.toBeNull()
    fetchJson.mockReset()
    fetchJson.mockImplementation(openMeteoRefuses)
    await expect(zoneAt(LOCATION)).resolves.toBeNull()
    expect(wentDirect()).toEqual([true, false])
  })

  it('has ten seconds for both ways together, so an answer that stalls halfway holds nothing up', async () => {
    const limit = new AbortController().signal
    const timeout = vi.spyOn(AbortSignal, 'timeout').mockReturnValue(limit)
    fetchJson.mockImplementation(openMeteoRefuses)
    await zoneAt(LOCATION)
    expect(timeout.mock.calls).toEqual([[10_000]])
    const signals = fetchJson.mock.calls.map(([, , , options]) => (options as FetchOptions).signal)
    expect(signals.map((signal) => signal === limit)).toEqual([true, true])
  })
})

describe("hardiness off the US grid is read off Open-Meteo's nights", () => {
  /** NASA POWER answers the normals at -20 C, and Open-Meteo answers for the nights as told */
  const withNights =
    (nights: (options: FetchOptions) => Promise<unknown>) =>
    (
      upstream: unknown,
      _path: unknown,
      params: URLSearchParams,
      options: FetchOptions,
    ): Promise<unknown> => {
      if (upstream === 'nasa-power') {
        return Promise.resolve(powerDailyBody(...yearsOf(params), -20))
      }
      const thirtyYearsOfNights =
        params.get('daily') === 'temperature_2m_min' && params.get('start_date') === '1991-01-01'
      return thirtyYearsOfNights ? nights(options) : openMeteoRefuses()
    }

  it('asks through the Worker where the browser is refused, and takes the normals where both are', async () => {
    // the one variable asked for and nothing beside it, as the service answers
    const nights = {
      daily: {
        time: stamps(),
        temperature_2m_min: Array.from({ length: YEARS * DAYS_PER_YEAR }, () => -30),
      },
    }
    fetchJson.mockImplementation(
      withNights(({ direct }) => (direct === true ? openMeteoRefuses() : Promise.resolve(nights))),
    )
    const [rating] = await hardinessAt(LOCATION)
    expect(wentDirect()).toEqual([true, false])
    expect(rating).toMatchObject({
      basis: 'weather-record',
      source: 'open-meteo',
      zoneLabel: usdaZoneLabel(-30),
    })
    fetchJson.mockImplementation(withNights(openMeteoRefuses))
    const [fallback] = await hardinessAt(LOCATION)
    expect(fallback).toMatchObject({
      basis: 'weather-record',
      source: 'nasa-power',
      zoneLabel: usdaZoneLabel(-20),
    })
  })

  it('sends nothing more where the nights are refused after the normals were', async () => {
    const power = pending()
    const nights = pending()
    fetchJson.mockImplementation((upstream: unknown, _path: unknown, params: URLSearchParams) => {
      if (upstream === 'nasa-power') return power.promise
      return params.get('daily') === 'temperature_2m_min' ? nights.promise : openMeteoRefuses()
    })
    const frost = dailyNormalsAt(LOCATION).catch(() => null)
    const hardiness = hardinessAt(LOCATION).catch(() => null)
    await drain()
    power.reject(new Error('refused'))
    await expect(frost).resolves.toBeNull()
    nights.reject(new Error('refused'))
    await expect(hardiness).resolves.toBeNull()
    expect(fetchJson.mock.calls.filter(([upstream]) => upstream === 'nasa-power')).toHaveLength(1)
  })
})

/**
 * The hourly weather stays in UTC, and every series carries the zone the site keeps its clock in,
 * so the readers that split hours into local days read that zone at each instant, stamped over the
 * whole-hour guess from the longitude
 */
describe('a resolved site keeps the zone Open-Meteo names', () => {
  /**
   * NASA POWER answers the normals. Open-Meteo's requests are told apart by what they ask for and
   * over which days: the hours, the one day the zone is read off, and thirty years of nights
   */
  const answeringWithZone =
    (zone: object) =>
    (upstream: unknown, _path: unknown, params: URLSearchParams): Promise<unknown> => {
      if (upstream === 'nasa-power') {
        return Promise.resolve(powerDailyBody(...yearsOf(params), 12))
      }
      if (upstream !== 'open-meteo') {
        return Promise.reject(new Error(`${String(upstream)} isn't answered here`))
      }
      if (!params.has('daily')) return Promise.resolve(hourlyBody(12, 200))
      const oneDay = params.get('start_date') === params.get('end_date')
      return Promise.resolve(oneDay ? zone : dailyBody(12))
    }

  it('stamps the IANA zone on the site and on every weather series, at standard time', async () => {
    fetchJson.mockImplementation(
      answeringWithZone({ timezone: 'America/New_York', utc_offset_seconds: -14400 }),
    )
    const { site, weather, years } = await resolveSite(LOCATION, 'Amherst', null)
    expect(site.timezone).toBe('America/New_York')
    // the standard offset, whatever offset the answer happened to carry when it was made
    expect(site.utcOffsetHours).toBe(-5)
    expect(weather.timezone).toBe('America/New_York')
    expect(weather.utcOffsetHours).toBe(-5)
    expect(years.length).toBeGreaterThan(0)
    expect(years.every((measured) => measured.weather.timezone === 'America/New_York')).toBe(true)
    // the soil map wasn't answered, and the site says so
    expect(site.soil.sourceId).toBe('default')
    expect(site.normals.source).toBe('nasa-power')
  })

  // the nearest tzdb zone to the point, and the site says that is how it was found. The longitude
  // rule answers only when the zone table is empty
  it('falls back to the nearest time zone on record where no upstream names one', async () => {
    fetchJson.mockImplementation(answeringWithZone({}))
    const { site, weather } = await resolveSite(LOCATION, 'Amherst', null)
    expect(site.timezone).toBe('America/New_York')
    expect(site.timezoneBasis).toBe('nearest-zone')
    expect(site.utcOffsetHours).toBe(-5)
    expect(weather.timezone).toBe('America/New_York')
  })
})

/**
 * Reading the hourly TMY with `series?.[index] ?? 0` would turn an all-null Open-Meteo archive into
 * a real 0 W/m2, 0 C typical year: every bed dark, every crop excluded, nothing on screen to say
 * why. Only irradiance and dry bulb are counted: absent components fall back to Erbs, absent wind
 * and humidity to Hargreaves-Samani
 */
describe('a typical meteorological year with no values', () => {
  const asPayload = (source: string, body: unknown): Parameters<typeof normalizeTmy>[0] =>
    ({ source, body }) as Parameters<typeof normalizeTmy>[0]

  it('refuses an all-null Open-Meteo archive, naming the upstream', () => {
    expect(() => normalizeTmy(asPayload('open-meteo', hourlyBody(null)), LOCATION)).toThrow(
      /Open-Meteo returned 0 of 17520 expected hourly values.*coverage/s,
    )
  })

  it('accepts an archive that carries its irradiance and temperature', () => {
    const series = normalizeTmy(asPayload('open-meteo', hourlyBody(12)), LOCATION)
    expect(series.dryBulbC.some((value) => value === 12)).toBe(true)
  })

  it('refuses a NASA POWER response that is entirely fill values', () => {
    const keys = Array.from({ length: 24 }, (_, i) => `20240101${String(i).padStart(2, '0')}`)
    const filled = Object.fromEntries(keys.map((key) => [key, -999]))
    const body = {
      properties: { parameter: { T2M: filled, ALLSKY_SFC_SW_DWN: filled } },
    }
    expect(() => normalizeTmy(asPayload('nasa-power', body), LOCATION)).toThrow(
      /NASA POWER returned 0 of 48 expected hourly values.*coverage/s,
    )
  })

  it('refuses a PVGIS response whose rows carry no irradiance', () => {
    const body = { outputs: { tmy_hourly: Array.from({ length: 24 }, () => ({ WS10m: 2 })) } }
    expect(() => normalizeTmy(asPayload('pvgis-sarah3', body), LOCATION)).toThrow(
      /PVGIS returned 0 of 48 expected hourly values.*coverage/s,
    )
  })

  it('refuses a CSV with no recognizable irradiance column', () => {
    expect(() => parseCsvColumns('year,month,day\n2024,1,1\n', 'NSRDB')).toThrow(
      /NSRDB carries no recognizable global horizontal irradiance column/,
    )
  })

  it('refuses a CSV whose irradiance column is empty', () => {
    const csv = ['GHI,Temperature', ...Array.from({ length: 24 }, () => ',')].join('\n')
    expect(() => parseCsvColumns(csv, 'NSRDB')).toThrow(
      /NSRDB returned 0 of 48 expected hourly values.*coverage/s,
    )
  })
})

/**
 * POWER refuses a request for ten years of hourly JSON with a 422 and "please shorten your
 * requested time extent for a JSON formatted data request". Asked that way, the fallback it is at
 * an ordinary site would never answer, and beyond 85 degrees of latitude, where
 * `preferredSourceFor` puts it FIRST, nothing else is reached before it.
 *
 * A stubbed response is how that stayed invisible: the parser was tested and the request wasn't.
 * What is pinned here is the request, and specifically the two ways of getting the fix wrong.
 * Shortening the window would trade a climatology for a sample without labeling it, and a gap or
 * an overlap between the spans would raise no error and show up as a typical year weighted
 * toward whichever years were asked for twice
 */
describe('the NASA POWER window is fetched in spans its own JSON encoding will carry', () => {
  const yearsRequested = (): readonly (readonly [number, number])[] =>
    fetchJson.mock.calls.map(([, , params]) => {
      const search = params as URLSearchParams
      return [
        Number(String(search.get('start')).slice(0, 4)),
        Number(String(search.get('end')).slice(0, 4)),
      ]
    })

  beforeEach(() => {
    fetchJson.mockReset()
    // each chunk answers with one reading, keyed the way POWER keys them, so the merge is visible
    fetchJson.mockImplementation((_upstream: unknown, _path: unknown, params: URLSearchParams) =>
      Promise.resolve({
        properties: { parameter: { T2M: { [`${String(params.get('start'))}00`]: 1 } } },
      }),
    )
  })

  it('covers every year of the window exactly once, in spans of at most four', async () => {
    await fetchNasaPowerTmy({ location: LOCATION, source: 'nasa-power', signal: null })
    const spans = yearsRequested()
    expect(spans.length).toBeGreaterThan(1)
    // measured at Bergen, Singapore and Tromso: three years encode, four are refused
    for (const [first, last] of spans) expect(last - first + 1).toBeLessThanOrEqual(4)

    const covered = spans.flatMap(([first, last]) =>
      Array.from({ length: last - first + 1 }, (_unused, index) => first + index),
    )
    const expected = Array.from(
      { length: TMY_YEAR_COUNT },
      (_unused, index) => TMY_END_YEAR - TMY_YEAR_COUNT + 1 + index,
    )
    // no year missing, and none asked for twice, which would weight the typical year toward it
    expect(covered.slice().sort((a, b) => a - b)).toEqual(expected)
  })

  it('asks for whole years and stitches every chunk into one body', async () => {
    const payload = await fetchNasaPowerTmy({
      location: LOCATION,
      source: 'nasa-power',
      signal: null,
    })
    for (const [, , params] of fetchJson.mock.calls) {
      const search = params as URLSearchParams
      expect(String(search.get('start')).slice(4)).toBe('0101')
      expect(String(search.get('end')).slice(4)).toBe('1231')
    }
    const merged = payload.body as { properties: { parameter: { T2M: Record<string, number> } } }
    expect(Object.keys(merged.properties.parameter.T2M)).toHaveLength(fetchJson.mock.calls.length)
  })
})

/** A PVGIS typical year with the same sun, in W/m², and the same air in every hour */
const pvgisBody = (ghi: number): unknown => ({
  outputs: { tmy_hourly: Array.from({ length: HOURS }, () => ({ 'G(h)': ghi, T2m: 12 })) },
})

/** POWER's hourly answer for the first year of the span asked, keyed the way POWER keys hours */
const powerHourlyBody = (year: number): unknown => {
  const keys = Array.from({ length: HOURS }, (_, hour) =>
    new Date(Date.UTC(year, 0, 1) + hour * 3_600_000)
      .toISOString()
      .slice(0, 13)
      .replace(/[-T]/g, ''),
  )
  const series = (value: number): Record<string, number> =>
    Object.fromEntries(keys.map((key) => [key, value]))
  return { properties: { parameter: { ALLSKY_SFC_SW_DWN: series(200), T2M: series(12) } } }
}

/**
 * The hourly weather gives Open-Meteo a head start too. What starts after it is the whole rest of
 * the chain: PVGIS, then NASA POWER, then NSRDB, each asked when the one before it refuses
 */
describe('the rest of the weather chain starts beside an Open-Meteo that is slow to start', () => {
  beforeEach(() => {
    vi.useFakeTimers()
  })
  afterEach(() => {
    vi.useRealTimers()
  })

  const pvgis: Answer = () => Promise.resolve(pvgisBody(200))
  const power: Answer = (params) => Promise.resolve(powerHourlyBody(yearsOf(params)[0]))
  const down = (name: string) => (): Promise<never> => Promise.reject(new Error(`${name} is down`))
  const weatherFrom = (source: 'open-meteo' | 'nasa-power', signal: AbortSignal | null = null) =>
    fetchWeather({ location: LOCATION, source, signal })

  it('asks PVGIS once Open-Meteo has been silent for the head start, and takes its year', async () => {
    serve({ pvgis })
    const record = weatherFrom('open-meteo')
    await vi.advanceTimersByTimeAsync(7_999)
    expect(asked()).toEqual(['open-meteo'])
    await vi.advanceTimersByTimeAsync(1)
    expect(asked()).toEqual(['open-meteo', 'pvgis'])
    expect((await record).typical.source).toBe('pvgis-sarah3')
    expect(optionsOf('open-meteo')?.signal?.aborted).toBe(true)
  })

  it('moves on to NASA POWER when PVGIS refuses, with Open-Meteo still out', async () => {
    serve({ pvgis: down('PVGIS'), 'nasa-power': power })
    const record = weatherFrom('open-meteo')
    await vi.advanceTimersByTimeAsync(8_000)
    await drain()
    expect(asked()).toEqual(['open-meteo', 'pvgis', 'nasa-power'])
    expect((await record).typical.source).toBe('nasa-power')
  })

  it('asks PVGIS at once when Open-Meteo refuses', async () => {
    serve({ 'open-meteo': openMeteoRefuses, pvgis })
    const record = weatherFrom('open-meteo')
    await drain()
    expect(asked()).toEqual(['open-meteo', 'pvgis'])
    expect((await record).typical.source).toBe('pvgis-sarah3')
  })

  it("raises the last source's error when every source fails", async () => {
    const last = new Error('NSRDB is down')
    serve({ 'open-meteo': openMeteoRefuses, pvgis: down('PVGIS'), 'nasa-power': down('POWER') })
    fetchText.mockImplementation(() => Promise.reject(last))
    expect(await weatherFrom('open-meteo').catch((error: unknown) => error)).toBe(last)
  })

  it("raises the last source's error when Open-Meteo is the last to refuse", async () => {
    const openMeteo = pending()
    const last = new Error('NSRDB is down')
    serve({
      'open-meteo': () => openMeteo.promise,
      pvgis: down('PVGIS'),
      'nasa-power': down('POWER'),
    })
    fetchText.mockImplementation(() => Promise.reject(last))
    const refusal = weatherFrom('open-meteo').catch((error: unknown) => error)
    await vi.advanceTimersByTimeAsync(8_000)
    await drain()
    expect(fetchText).toHaveBeenCalledTimes(1)
    openMeteo.reject(new Error('the proxy gave up'))
    expect(await refusal).toBe(last)
  })

  it('asks nobody else once Open-Meteo has started to answer', async () => {
    const openMeteo = pending()
    serve({ 'open-meteo': () => openMeteo.promise, pvgis })
    const record = weatherFrom('open-meteo')
    await vi.advanceTimersByTimeAsync(7_000)
    optionsOf('open-meteo')?.onResponse?.()
    await vi.advanceTimersByTimeAsync(60_000)
    expect(asked()).toEqual(['open-meteo'])
    openMeteo.resolve(hourlyBody(12, 200))
    expect((await record).typical.source).toBe('open-meteo')
  })

  it("passes over a year that can't have happened, and stops once Open-Meteo answers", async () => {
    const openMeteo = pending()
    const powerRequest = pending()
    serve({
      'open-meteo': () => openMeteo.promise,
      // 17 kWh/m² of sun in the year, the mark of a wrong unit
      pvgis: () => Promise.resolve(pvgisBody(2)),
      'nasa-power': () => powerRequest.promise,
    })
    const record = weatherFrom('open-meteo')
    await vi.advanceTimersByTimeAsync(8_000)
    await drain()
    expect(asked()).toEqual(['open-meteo', 'pvgis', 'nasa-power'])
    openMeteo.resolve(hourlyBody(12, 200))
    expect((await record).typical.source).toBe('open-meteo')
    expect(optionsOf('nasa-power')?.signal?.aborted).toBe(true)
    // the canceled request then refuses, as a canceled fetch does, and NSRDB is left alone
    powerRequest.reject(optionsOf('nasa-power')?.signal?.reason)
    await drain()
    expect(fetchText).not.toHaveBeenCalled()
  })

  it('ends where the caller gives the place up, with nothing further asked', async () => {
    const untilCanceled: Answer = (_params, { signal }) =>
      new Promise((_resolve, reject) => {
        signal?.addEventListener('abort', () => reject(signal.reason))
      })
    const reason = new Error('another place')

    serve({ 'open-meteo': untilCanceled, pvgis: untilCanceled })
    const early = new AbortController()
    const before = weatherFrom('open-meteo', early.signal).catch((error: unknown) => error)
    early.abort(reason)
    expect(await before).toBe(reason)
    await vi.advanceTimersByTimeAsync(60_000)
    expect(asked()).toEqual(['open-meteo'])

    fetchJson.mockClear()
    const late = new AbortController()
    const after = weatherFrom('open-meteo', late.signal).catch((error: unknown) => error)
    await vi.advanceTimersByTimeAsync(8_000)
    late.abort(reason)
    expect(await after).toBe(reason)
    await drain()
    expect(asked()).toEqual(['open-meteo', 'pvgis'])
    expect(optionsOf('open-meteo')?.signal?.aborted).toBe(true)
    expect(optionsOf('pvgis')?.signal?.aborted).toBe(true)
  })

  it('keeps the plain chain where another source is preferred', async () => {
    const powerRequest = pending()
    serve({ 'nasa-power': () => powerRequest.promise, pvgis })
    const record = weatherFrom('nasa-power')
    await vi.advanceTimersByTimeAsync(60_000)
    expect(asked()).toEqual(['nasa-power'])
    powerRequest.reject(new Error('POWER is down'))
    expect((await record).typical.source).toBe('pvgis-sarah3')
    expect(asked()).toEqual(['nasa-power', 'pvgis'])
  })
})
