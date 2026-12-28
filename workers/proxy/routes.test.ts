import { afterEach, describe, expect, it } from 'bun:test'
import { vi } from '../../test/vi'
import type { ExecutionContextLike, KVStore, ProxyEnv } from './env'
import {
  coordinatesOf,
  corsHeaders,
  handleRoute,
  matchRoute,
  PROXY_PREFIX,
  identifyingUserAgent,
  QUERY_LIMIT,
  queryVariant,
  ROUTES,
  UPSTREAM_TIMEOUT_MS,
} from './routes'
import {
  buildCacheKey,
  buildQueryCacheKey,
  normalizeQuery,
  TTL_GEOCODE_SECONDS,
  TTL_OUTAGE_SECONDS,
  TTL_SOIL_SECONDS,
  TTL_TMY_SECONDS,
} from './cache'

const ENV: ProxyEnv = {
  NSRDB_API_KEY: 'secret-key',
  NSRDB_EMAIL: 'grower@example.org',
  NSRDB_HOST: 'developer.nlr.gov',
  PVGIS_HOST: 're.jrc.ec.europa.eu',
  ALLOWED_ORIGINS: 'https://garden.example.org,http://localhost:5173',
}

/** the env while the paid Open-Meteo key is set, where `ENV` has none: the free path */
const PAID_KEY = 'paid-plan-key'
const PAID_ENV: ProxyEnv = { ...ENV, OPEN_METEO_API_KEY: PAID_KEY }

const ctx: ExecutionContextLike = { waitUntil: () => undefined }

/** the names the upstreams read a point from, apart from NSRDB's `wkt` */
const LAT_LON = ['lat', 'lon']
const LATITUDE_LONGITUDE = ['latitude', 'longitude']

const passthroughCaches = (): void => {
  const cache = { match: () => Promise.resolve(undefined), put: () => Promise.resolve() }
  vi.stubGlobal('caches', { default: cache, open: () => Promise.resolve(cache) })
}

const captureFetch = (response = new Response('upstream body')): { url: () => string } => {
  let requested = ''
  vi.stubGlobal('fetch', (url: string) => {
    requested = url
    return Promise.resolve(response)
  })
  return { url: () => requested }
}

/** A cache that keeps what it is given by request URL and never expires it */
const holdingCaches = (): Map<string, Response> => {
  const held = new Map<string, Response>()
  // the edge matches a URL without its fragment
  const url = (request: Request): string => request.url.replace(/#.*/, '')
  const cache = {
    match: (request: Request) => Promise.resolve(held.get(url(request))?.clone()),
    put: (request: Request, response: Response) => {
      held.set(url(request), response)
      return Promise.resolve()
    },
  }
  vi.stubGlobal('caches', { default: cache, open: () => Promise.resolve(cache) })
  return held
}

/** a fresh body per call, since a Response body can be read once */
const answering = (): ReturnType<typeof vi.fn> => {
  const upstream = vi.fn(() => Promise.resolve(new Response('{"properties":{"layers":[]}}')))
  vi.stubGlobal('fetch', upstream)
  return upstream
}

const call = (
  path: string,
  env: ProxyEnv = ENV,
  context: ExecutionContextLike = ctx,
): Promise<Response> => {
  const route = matchRoute(new URL(`https://host${path}`).pathname)
  if (route === null) throw new Error(`no route for ${path}`)
  return handleRoute(route, { request: new Request(`https://host${path}`), env, ctx: context })
}

afterEach(() => {
  vi.unstubAllGlobals()
})

const PVGIS_PATH = `${PROXY_PREFIX}/pvgis/api/v5_3/tmy`
const NSRDB_PATH = `${PROXY_PREFIX}/nsrdb/api/nsrdb/v2/solar/nsrdb-GOES-tmy-v4-0-0-download.csv`
const AGGREGATED_PATH = NSRDB_PATH.replace('GOES-tmy', 'GOES-aggregated')
const METEO_PATH = `${PROXY_PREFIX}/open-meteo/v1/archive`
const SEARCH_PATH = `${PROXY_PREFIX}/nominatim/search`
const REVERSE_PATH = `${PROXY_PREFIX}/nominatim/reverse`
const PHOTON_PATH = `${PROXY_PREFIX}/photon/api`
const SOIL_PATH = `${PROXY_PREFIX}/soilgrids/soilgrids/v2.0/properties/query`

/** the soil request `src/data/static-layers.ts` actually builds, in its own words */
const soilQuery = (lat: number, lon: number): string =>
  `lat=${String(lat)}&lon=${String(lon)}&property=phh2o&property=clay&property=sand&property=soc&depth=0-5cm&value=mean`

/** the two open-meteo requests `src/data` actually builds, in their own words */
const NORMALS_QUERY =
  'latitude=42.3736&longitude=-72.5199&start_date=1991-01-01&end_date=2020-12-31&daily=temperature_2m_min&timezone=UTC'
const HOURLY_QUERY =
  'latitude=42.3736&longitude=-72.5199&start_date=2015-01-01&end_date=2024-12-31&hourly=shortwave_radiation&timezone=UTC'

describe('matchRoute', () => {
  it('resolves the two paths src/data/http.ts actually builds', () => {
    expect(matchRoute(PVGIS_PATH)?.upstream).toBe('pvgis')
    expect(matchRoute(NSRDB_PATH)?.upstream).toBe('nsrdb')
  })

  it('gives every route a distinct cache dataset', () => {
    expect(new Set(ROUTES.map((route) => `${route.upstream}/${route.dataset}`)).size).toBe(
      ROUTES.length,
    )
  })

  it('is an allowlist, not an open relay for the upstream hosts', () => {
    expect(matchRoute(`${PROXY_PREFIX}/pvgis/api/v5_3/seriescalc`)).toBeNull()
    expect(matchRoute(`${PROXY_PREFIX}/pvgis/api/v5_3/tmy/../../admin`)).toBeNull()
    expect(
      matchRoute(`${PROXY_PREFIX}/nsrdb/api/nsrdb/v2/solar/nsrdb-GOES-tmy-v4-0-0-download.csv/x`),
    ).toBeNull()
  })

  it('rejects unknown upstreams and anything outside the proxy prefix', () => {
    expect(matchRoute(`${PROXY_PREFIX}/overpass/api/interpreter`)).toBeNull()
    expect(matchRoute('/api/v5_3/tmy')).toBeNull()
    expect(matchRoute('/api/proxyish/pvgis/api/v5_3/tmy')).toBeNull()
    expect(matchRoute(PROXY_PREFIX)).toBeNull()
    expect(matchRoute(`${PROXY_PREFIX}/pvgis`)).toBeNull()
  })
})

describe('coordinatesOf', () => {
  it('reads pvgis lat/lon and nsrdb wkt to the same point', () => {
    const fromParams = coordinatesOf(new URLSearchParams({ lat: '42.37', lon: '-71.06' }), LAT_LON)
    const fromWkt = coordinatesOf(new URLSearchParams({ wkt: 'POINT(-71.06 42.37)' }), ['wkt'])
    expect(fromParams).toEqual({ latitudeDeg: 42.37, longitudeDeg: -71.06 })
    expect(fromWkt).toEqual(fromParams)
  })

  it('rejects out-of-range, absent, malformed and non-numeric locations', () => {
    expect(coordinatesOf(new URLSearchParams({ lat: '91', lon: '0' }), LAT_LON)).toBeNull()
    expect(coordinatesOf(new URLSearchParams({ lat: '0', lon: '181' }), LAT_LON)).toBeNull()
    expect(coordinatesOf(new URLSearchParams({ lat: '42.37' }), LAT_LON)).toBeNull()
    expect(coordinatesOf(new URLSearchParams(), LAT_LON)).toBeNull()
    expect(coordinatesOf(new URLSearchParams({ lat: 'NaN', lon: '0' }), LAT_LON)).toBeNull()
    expect(coordinatesOf(new URLSearchParams({ wkt: 'POLYGON((0 0))' }), ['wkt'])).toBeNull()
    expect(coordinatesOf(new URLSearchParams({ wkt: 'POINT(-71.06)' }), ['wkt'])).toBeNull()
  })

  it("doesn't silently read a missing coordinate as zero", () => {
    expect(coordinatesOf(new URLSearchParams({ lat: '', lon: '' }), LAT_LON)).toBeNull()
  })
})

/**
 * The upstream that sits behind this proxy for load, and holds a credential only while the paid
 * key is set.
 *
 * Without the key it's free, unauthenticated and rate limited per IP, and it's called on every
 * site resolve. A measured session earned a 429 from open-meteo after a handful of reloads by one
 * person. A lecture hall opening this at once is the case that matters
 */
describe('the weather, cached at the edge', () => {
  it('routes the path src/data actually builds', () => {
    expect(matchRoute(METEO_PATH)?.upstream).toBe('open-meteo')
  })

  it('forwards the weather query verbatim to open-meteo', async () => {
    passthroughCaches()
    const fetched = captureFetch()
    await call(`${METEO_PATH}?${HOURLY_QUERY}`)
    const url = new URL(fetched.url())
    expect(url.host).toBe('archive-api.open-meteo.com')
    expect(url.pathname).toBe('/v1/archive')
    expect(url.searchParams.get('hourly')).toBe('shortwave_radiation')
    expect(url.searchParams.get('latitude')).toBe('42.3736')
  })

  it('drops a client-supplied key on the free host too', async () => {
    passthroughCaches()
    const fetched = captureFetch()
    await call(`${METEO_PATH}?${HOURLY_QUERY}&api_key=attacker&api-key=attacker&apikey=attacker`)
    const url = new URL(fetched.url())
    expect(url.host).toBe('archive-api.open-meteo.com')
    for (const name of ['api_key', 'api-key', 'apikey']) {
      expect(url.searchParams.has(name)).toBe(false)
    }
  })

  /**
   * The paid plan wants its key as `apikey` on a host prefixed `customer-`, where NSRDB takes
   * `api_key`. A caller's own copy under any of the three spellings is dropped first
   */
  it('injects the paid key as apikey on the customer host and never trusts a client-supplied one', async () => {
    passthroughCaches()
    const fetched = captureFetch()
    await call(
      `${METEO_PATH}?${HOURLY_QUERY}&apikey=attacker&api_key=attacker&api-key=attacker`,
      PAID_ENV,
    )
    const url = new URL(fetched.url())
    expect(url.host).toBe('customer-archive-api.open-meteo.com')
    expect(url.pathname).toBe('/v1/archive')
    expect(url.searchParams.getAll('apikey')).toEqual([PAID_KEY])
    expect(url.searchParams.has('api_key')).toBe(false)
    expect(url.searchParams.has('api-key')).toBe(false)
    // and the query the client built arrives as the client built it
    expect(url.searchParams.get('hourly')).toBe('shortwave_radiation')
    expect(url.searchParams.get('latitude')).toBe('42.3736')
  })

  it('trims the paid key, so a pasted newline never rides into the query', async () => {
    passthroughCaches()
    const fetched = captureFetch()
    await call(`${METEO_PATH}?${HOURLY_QUERY}`, { ...ENV, OPEN_METEO_API_KEY: `  ${PAID_KEY}\n` })
    expect(new URL(fetched.url()).searchParams.getAll('apikey')).toEqual([PAID_KEY])
  })

  /**
   * The paid plan ends when the secret is deleted, and an empty or blank value is what a
   * half-edited secret leaves behind. Neither may 503 the one upstream nothing in this app can do
   * without, and neither may go upstream as `apikey=`
   */
  it('treats an empty or blank secret as no key: the free host, no key parameter, no 503', async () => {
    passthroughCaches()
    for (const blank of ['', ' ', ' \t\n ']) {
      const fetched = captureFetch()
      const response = await call(`${METEO_PATH}?${HOURLY_QUERY}`, {
        ...ENV,
        OPEN_METEO_API_KEY: blank,
      })
      expect(response.status).toBe(200)
      const url = new URL(fetched.url())
      expect(url.host).toBe('archive-api.open-meteo.com')
      expect(url.searchParams.has('apikey')).toBe(false)
      expect(url.searchParams.has('api_key')).toBe(false)
    }
  })

  /**
   * Nothing about the credential may reach the key an answer is held under. The two hosts give
   * the same answer, so one entry serves both and switching the secret on or off strands nothing
   */
  it('keeps the paid key and host out of the cache key, so both paths share one entry', async () => {
    const held: string[] = []
    const cache = {
      match: () => Promise.resolve(undefined),
      put: (request: Request) => {
        held.push(request.url)
        return Promise.resolve()
      },
    }
    vi.stubGlobal('caches', { default: cache, open: () => Promise.resolve(cache) })
    vi.stubGlobal('fetch', () => Promise.resolve(new Response('upstream body')))
    await call(`${METEO_PATH}?${HOURLY_QUERY}`)
    await call(`${METEO_PATH}?${HOURLY_QUERY}`, PAID_ENV)
    expect(held).toHaveLength(2)
    expect(held[1]).toBe(held[0])
    expect(held.join()).not.toContain(PAID_KEY)
  })

  /**
   * A paid plan ends and its secret can outlive it. The paid host then refuses every request, and
   * a refusal held under the key the free path reads would stand in for the weather. Asked again
   * on the free host with no key, inside the cached call, the client and the cache both get its
   * answer
   */
  it('asks the free host again, with no key, when the paid host refuses the key', async () => {
    for (const refusal of [400, 401, 402, 403, 429]) {
      const asked: URL[] = []
      const held: Response[] = []
      const cache = {
        match: () => Promise.resolve(undefined),
        put: (_request: Request, response: Response) => {
          held.push(response)
          return Promise.resolve()
        },
      }
      vi.stubGlobal('caches', { default: cache, open: () => Promise.resolve(cache) })
      vi.stubGlobal('fetch', (url: string) => {
        asked.push(new URL(url))
        return Promise.resolve(
          asked.length === 1
            ? new Response(`invalid apikey=${PAID_KEY}`, { status: refusal })
            : new Response('free answer'),
        )
      })
      const response = await call(`${METEO_PATH}?${HOURLY_QUERY}`, PAID_ENV)
      expect(response.status).toBe(200)
      expect(await response.text()).toBe('free answer')
      expect(asked.map((url) => url.host)).toEqual([
        'customer-archive-api.open-meteo.com',
        'archive-api.open-meteo.com',
      ])
      expect(asked[0]?.searchParams.get('apikey')).toBe(PAID_KEY)
      // the second ask is the same question with no key under any spelling
      expect(asked[1]?.searchParams.has('apikey')).toBe(false)
      expect(asked[1]?.searchParams.has('api_key')).toBe(false)
      expect(asked[1]?.searchParams.get('hourly')).toBe('shortwave_radiation')
      // and what the cache holds is the free answer, so the next visitor reads it
      expect(held).toHaveLength(1)
      expect(held[0]?.status).toBe(200)
      expect(await held[0]?.text()).toBe('free answer')
    }
  })

  /**
   * With no key sent, the first ask already went to the free host. Its refusal is forwarded after
   * that one ask, since a second would double the load on an upstream that is already turning this
   * one away
   */
  it("doesn't ask twice when no key was sent", async () => {
    passthroughCaches()
    const upstream = vi.fn(() => Promise.resolve(new Response('slow down', { status: 429 })))
    vi.stubGlobal('fetch', upstream)
    const response = await call(`${METEO_PATH}?${HOURLY_QUERY}`)
    expect(response.status).toBe(429)
    expect(upstream).toHaveBeenCalledTimes(1)
  })

  it('reads a location however the upstream spells it', () => {
    const point = { latitudeDeg: 42.37, longitudeDeg: -71.06 }
    const read = (query: string) => coordinatesOf(new URLSearchParams(query), LATITUDE_LONGITUDE)
    expect(read('latitude=42.37&longitude=-71.06')).toEqual(point)
    // a batch of points would give one key that claimed to answer for all of them
    expect(read('latitude=42.37,10&longitude=-71.06,10')).toBeNull()
    expect(read('latitude=42.37')).toBeNull()
  })

  /**
   * The failure this variant exists to prevent. Both open-meteo datasets are `/v1/archive` for
   * one point, so a key built from path and location alone would hand thirty years of daily
   * means to a caller that asked for 8,760 hourly records, out of a cache that believed it was
   * right
   */
  it('never lets the climate normals and the hourly record share a cache key', () => {
    const normals = new URLSearchParams(NORMALS_QUERY)
    const hourly = new URLSearchParams(HOURLY_QUERY)
    expect(queryVariant(normals, LATITUDE_LONGITUDE)).not.toBe(
      queryVariant(hourly, LATITUDE_LONGITUDE),
    )
    const keyFor = (params: URLSearchParams): string =>
      buildCacheKey({
        upstream: 'open-meteo',
        latitudeDeg: 42.3736,
        longitudeDeg: -72.5199,
        dataset: 'era5-archive',
        variant: queryVariant(params, LATITUDE_LONGITUDE),
        schemaVersion: 1,
      })
    expect(keyFor(normals)).not.toBe(keyFor(hourly))
  })

  /**
   * The whole point: two visitors in the same town are one upstream request. The location is
   * quantized in the key already, so folding the raw coordinates into the variant as well would
   * give every visitor an entry of their own and cache nothing
   */
  it("leaves the location out of the variant, and doesn't mind the order of the rest", () => {
    const variant = (query: string): string =>
      queryVariant(new URLSearchParams(query), LATITUDE_LONGITUDE)
    expect(variant(HOURLY_QUERY)).not.toContain('42.3736')
    // a point spelled any other way is an option like the rest
    expect(variant('latitude=1&longitude=2&lat=5')).toBe('lat=5')
    expect(variant('b=2&a=1')).toBe(variant('a=1&b=2'))
    // the answers already held sit under keys with bare commas
    expect(variant('hourly=a,b')).toBe('hourly=a,b')
  })

  /**
   * A rate limit is forwarded to the caller, and `withCache` holds it for
   * `TTL_ERROR_SECONDS`, which turns a stampede into one upstream request a minute
   */
  it('forwards a rate limit as a rate limit', async () => {
    passthroughCaches()
    captureFetch(new Response('slow down', { status: 429 }))
    const response = await call(`${METEO_PATH}?${HOURLY_QUERY}`)
    expect(response.status).toBe(429)
  })
})

/**
 * The soil map, which sits behind this proxy for its fair-use limit of 5 calls a minute, its lack of
 * an uptime guarantee and the page loads that asked it again. It holds no credential
 */
describe('the soil map, cached at the edge', () => {
  it('routes the path src/data actually builds, and nothing else on that host', () => {
    expect(matchRoute(SOIL_PATH)?.upstream).toBe('soilgrids')
    expect(matchRoute(`${PROXY_PREFIX}/soilgrids/soilgrids/v2.0/classification/query`)).toBeNull()
    expect(matchRoute(`${PROXY_PREFIX}/soilgrids/soilgrids/v2.0/properties/query/x`)).toBeNull()
    expect(
      matchRoute(`${PROXY_PREFIX}/soilgrids/soilgrids/v2.0/properties/query/../../x`),
    ).toBeNull()
  })

  it("forwards the caller's own point and the whole query verbatim to ISRIC", async () => {
    passthroughCaches()
    const fetched = captureFetch(new Response('{}'))
    await call(`${SOIL_PATH}?${soilQuery(42.3736, -72.5199)}`)
    const url = new URL(fetched.url())
    expect(url.host).toBe('rest.isric.org')
    expect(url.pathname).toBe('/soilgrids/v2.0/properties/query')
    expect(url.searchParams.getAll('property')).toEqual(['phh2o', 'clay', 'sand', 'soc'])
    expect(url.searchParams.get('depth')).toBe('0-5cm')
    // only the key is quantized, so the upstream is asked about the point itself
    expect(url.searchParams.get('lat')).toBe('42.3736')
    expect(url.searchParams.get('lon')).toBe('-72.5199')
  })

  it('refuses a request with no usable point, and asks no upstream', async () => {
    passthroughCaches()
    const upstream = answering()
    const response = await call(`${SOIL_PATH}?property=phh2o&depth=0-5cm&value=mean`)
    expect(response.status).toBe(400)
    expect(upstream).not.toHaveBeenCalled()
  })

  it("holds an answer for a year, because a release of the map doesn't change", () => {
    expect(matchRoute(SOIL_PATH)?.ttlSeconds).toBe(TTL_SOIL_SECONDS)
    expect(TTL_SOIL_SECONDS).toBe(31_536_000)
  })

  /**
   * The map's pixels are 250 m across. A miss forwards the caller's exact point, so a key 1.1 km
   * wide would hand one garden's reading to every garden in the square. At three decimals a garden
   * 55 m away reads the held answer and one 220 m away asks again
   */
  it('keys a reading to about 110 m, with the properties in the key and the point quantized', async () => {
    const held = holdingCaches()
    const upstream = answering()
    await call(`${SOIL_PATH}?${soilQuery(42.3736, -72.5199)}`)
    expect([...held.keys()]).toEqual([
      'https://cache.invalid/v1/soilgrids/42.374/-72.520/properties/depth=0-5cm&property=clay&property=phh2o&property=sand&property=soc&value=mean',
    ])
    await call(`${SOIL_PATH}?${soilQuery(42.3741, -72.5199)}`)
    expect(upstream).toHaveBeenCalledTimes(1)
    await call(`${SOIL_PATH}?${soilQuery(42.3756, -72.5199)}`)
    expect(upstream).toHaveBeenCalledTimes(2)
  })

  it('leaves the weather on its kilometer key, so two gardens 280 m apart still share it', async () => {
    holdingCaches()
    const upstream = answering()
    const rest =
      'longitude=-72.5199&start_date=2015-01-01&end_date=2024-12-31&hourly=temperature_2m'
    await call(`${METEO_PATH}?latitude=42.3711&${rest}`)
    await call(`${METEO_PATH}?latitude=42.3736&${rest}`)
    expect(upstream).toHaveBeenCalledTimes(1)
    // and the same two gardens are two soil readings
    await call(`${SOIL_PATH}?${soilQuery(42.3711, -72.5199)}`)
    await call(`${SOIL_PATH}?${soilQuery(42.3736, -72.5199)}`)
    expect(upstream).toHaveBeenCalledTimes(3)
  })

  /**
   * A stalled SoilGrids costs the visitor one wait. The Worker gives up at `UPSTREAM_TIMEOUT_MS`,
   * answers 504 and holds it for `TTL_OUTAGE_SECONDS`, so the client's retries a quarter of a
   * second behind it read the held failure at once and never wait on the upstream a second time
   */
  it('holds a stalled answer, so the retries behind it read it and never wait again', async () => {
    holdingCaches()
    const upstream = vi.fn(() => {
      const error = new Error('timed out')
      error.name = 'TimeoutError'
      return Promise.reject(error)
    })
    vi.stubGlobal('fetch', upstream)
    const path = `${SOIL_PATH}?${soilQuery(42.3736, -72.5199)}`
    expect((await call(path)).status).toBe(504)
    for (let retry = 0; retry < 2; retry += 1) {
      const held = await call(path)
      expect(held.status).toBe(504)
      expect(held.headers.get('Cache-Control')).toBe(
        `public, max-age=${String(TTL_OUTAGE_SECONDS)}`,
      )
    }
    expect(upstream).toHaveBeenCalledTimes(1)
  })
})

describe('handleRoute upstream construction', () => {
  it('forwards the pvgis query verbatim to the configured host', async () => {
    passthroughCaches()
    const fetched = captureFetch()
    await call(`${PVGIS_PATH}?lat=42.37&lon=-71.06&outputformat=json`)
    expect(fetched.url()).toBe(
      'https://re.jrc.ec.europa.eu/api/v5_3/tmy?lat=42.37&lon=-71.06&outputformat=json',
    )
  })

  it('injects the nsrdb key server-side and never trusts a client-supplied one', async () => {
    const held = holdingCaches()
    const fetched = captureFetch()
    await call(`${NSRDB_PATH}?wkt=POINT(-71.06+42.37)&names=tmy&api_key=attacker&apikey=attacker`)
    const url = new URL(fetched.url())
    expect(url.host).toBe('developer.nlr.gov')
    expect(url.searchParams.getAll('api_key')).toEqual(['secret-key'])
    expect(url.searchParams.has('apikey')).toBe(false)
    expect([...held.keys()].join()).not.toContain('attacker')
  })

  /**
   * The upstream wants a real address on every request and the client never sends one, so
   * without this the NSRDB leg answered 400 to every caller. Attached the way the key is, and a
   * caller's own `email` is overwritten entirely
   */
  it('injects the nsrdb email server-side and never trusts a client-supplied one', async () => {
    const held = holdingCaches()
    const fetched = captureFetch()
    await call(`${NSRDB_PATH}?wkt=POINT(-71.06+42.37)&names=tmy&email=attacker%40evil.example`)
    expect(new URL(fetched.url()).searchParams.getAll('email')).toEqual(['grower@example.org'])
    expect([...held.keys()].join()).not.toContain('attacker')
  })

  it('applies a bounded upstream timeout', () => {
    expect(UPSTREAM_TIMEOUT_MS).toBe(15_000)
  })
})

/**
 * An answer is held for up to a year, so a request that asks something else must never be filed
 * where the app's own request looks. Points that round to the same coordinates share a key on
 * purpose, and so do words that differ only in case or spacing
 */
describe('different questions, different keys', () => {
  /** What `src/data` sends */
  const PVGIS = `${PVGIS_PATH}?lat=42.3736&lon=-72.5199&outputformat=json`
  const HOURLY = `${METEO_PATH}?${HOURLY_QUERY}`
  const SEARCH = `${SEARCH_PATH}?q=amherst&format=jsonv2&limit=8&addressdetails=1`
  const REVERSE = `${REVERSE_PATH}?lat=42.3736&lon=-72.5199&format=jsonv2&addressdetails=1`
  const PHOTON = `${PHOTON_PATH}?q=amherst&limit=8`

  /** A request per route, as `src/data` builds it, and an option the app never sends */
  const ASKED: readonly (readonly [string, string])[] = [
    [PVGIS, 'usehorizon=0'],
    [`${NSRDB_PATH}?wkt=POINT(-72.5199+42.3736)&names=tmy&interval=60&utc=true`, 'leap_day=true'],
    // the one route the app never calls, asked the way it calls the other NSRDB one
    [`${AGGREGATED_PATH}?wkt=POINT(-72.5199+42.3736)&names=2022&utc=true`, 'leap_day=true'],
    [HOURLY, 'temperature_unit=fahrenheit'],
    [`${METEO_PATH}?${NORMALS_QUERY}`, 'temperature_unit=fahrenheit'],
    [`${SOIL_PATH}?${soilQuery(42.3736, -72.5199)}`, 'property=silt'],
    [SEARCH, 'countrycodes=de'],
    [REVERSE, 'zoom=3'],
    [`${PHOTON}&lat=42.4&lon=-72.5`, 'lang=de'],
  ]

  /** the path of the key the app's PVGIS request is filed under, reached by climbing */
  const CLIMB = '/../../../../42.37/-72.52/tmy/outputformat=json'

  /** The app's request, and one written to be filed where the app's would look */
  const AIMED: readonly (readonly [string, string])[] = [
    [PVGIS, `${PVGIS.replace('42.3736&lon=-72.5199', '10&lon=20')}&z=${CLIMB}`],
    // a fragment and a newline, which a URL drops
    [PVGIS, `${PVGIS}%23`],
    [PVGIS, `${PVGIS}%0A`],
    // one name that reads as two parameters
    [REVERSE, `${REVERSE_PATH}?lat=42.3736&lon=-72.5199&addressdetails%3D1%26format=jsonv2`],
    // words that spell out the rest, as a suffix and as a path
    [SEARCH, `${SEARCH_PATH}?q=amherst+|addressdetails=1%26format=jsonv2%26limit=8`],
    [SEARCH, `${SEARCH_PATH}?q=amherst/search/addressdetails=1%26format=jsonv2%26limit=8%23`],
    // names in capitals, which the upstream doesn't know
    [SEARCH, `${SEARCH_PATH}?q=amherst&ADDRESSDETAILS=1&FORMAT=jsonv2&LIMIT=8`],
    // `lat` and `lon` at the app's point, beside another point in the names Open-Meteo reads
    [
      HOURLY,
      `${HOURLY.replace('42.3736&longitude=-72.5199', '10&longitude=20')}&lat=42.3736&lon=-72.5199`,
    ],
    // another town's bias, for each geocoder
    [`${SEARCH}&viewbox=-75.5,39.4,-69.5,45.4`, `${SEARCH}&viewbox=-82.1,34.6,-76.1,40.6`],
    [PHOTON, `${PHOTON}&lat=42.4&lon=-72.5`],
  ]

  it("never answers the app with what another caller's request fetched", async () => {
    // a route added later has to join the table
    const covered = ASKED.map(([asked]) => matchRoute(new URL(asked, 'https://host').pathname))
    expect(new Set(covered)).toEqual(new Set(ROUTES))
    const optioned = ASKED.map(([asked, option]) => [asked, `${asked}&${option}`] as const)
    for (const [asked, other] of [...optioned, ...AIMED]) {
      holdingCaches()
      const upstream = answering()
      await call(other)
      await call(asked)
      // the repeat has to come from the cache, or a proxy that held nothing would pass
      await call(asked)
      expect(upstream, `${asked} after ${other}`).toHaveBeenCalledTimes(2)
    }
  })

  it('refuses a doubled or unreadable place or query, and asks no upstream', async () => {
    passthroughCaches()
    const upstream = answering()
    const place = 'a location is required'
    const words = 'a query is required'
    for (const [refused, reason] of [
      // a name sent twice
      [`${HOURLY}&longitude=20`, place],
      [`${PVGIS_PATH}?lat=42.37&lon=-72.52&lat=10`, place],
      [`${NSRDB_PATH}?wkt=POINT(-72.52+42.37)&wkt=POINT(20+10)`, place],
      [`${SEARCH_PATH}?q=amherst&q=boston`, words],
      // a number the app wouldn't write, which an upstream might refuse or read another way
      [`${PVGIS_PATH}?lat=42.37%20&lon=-72.52`, place],
      [`${PVGIS_PATH}?lat=4.237e1&lon=-72.52`, place],
      [`${NSRDB_PATH}?wkt=POINT(-72.52+42.37)%0A`, place],
      // a place spelled only in a way this upstream can't read
      [`${PVGIS_PATH}?wkt=POINT(-72.52+42.37)`, place],
      [`${METEO_PATH}?lat=42.37&lon=-72.52`, place],
      [`${NSRDB_PATH}?lat=42.37&lon=-72.52`, place],
    ] as const) {
      const response = await call(refused)
      expect(response.status, refused).toBe(400)
      expect(await response.text(), refused).toContain(reason)
    }
    expect(upstream).not.toHaveBeenCalled()
  })
})

describe('handleRoute error paths', () => {
  it('400s a request with no usable location', async () => {
    passthroughCaches()
    captureFetch()
    const response = await call(`${PVGIS_PATH}?outputformat=json`)
    expect(response.status).toBe(400)
    expect(await response.json()).toMatchObject({ error: expect.stringContaining('location') })
  })

  it("503s with a named cause when the NSRDB secret is unset, and doesn't call upstream", async () => {
    passthroughCaches()
    const spy = vi.fn(() => Promise.resolve(new Response('')))
    vi.stubGlobal('fetch', spy)
    const response = await call(`${NSRDB_PATH}?wkt=POINT(-71.06+42.37)&names=tmy`, {
      ...ENV,
      NSRDB_API_KEY: undefined,
    })
    expect(response.status).toBe(503)
    expect(await response.json()).toEqual({
      error: "nsrdb isn't configured: NSRDB_API_KEY secret is unset",
    })
    expect(spy).not.toHaveBeenCalled()
  })

  it('treats an empty secret as unset rather than sending api_key=', async () => {
    passthroughCaches()
    captureFetch()
    const response = await call(`${NSRDB_PATH}?wkt=POINT(-71.06+42.37)&names=tmy`, {
      ...ENV,
      NSRDB_API_KEY: '',
    })
    expect(response.status).toBe(503)
  })

  it("503s with a named cause when the NSRDB email is unset or empty, and doesn't call upstream", async () => {
    passthroughCaches()
    const spy = vi.fn(() => Promise.resolve(new Response('')))
    vi.stubGlobal('fetch', spy)
    for (const email of [undefined, '']) {
      const response = await call(`${NSRDB_PATH}?wkt=POINT(-71.06+42.37)&names=tmy`, {
        ...ENV,
        NSRDB_EMAIL: email,
      })
      expect(response.status).toBe(503)
      expect(await response.json()).toEqual({
        error: "nsrdb isn't configured: NSRDB_EMAIL secret is unset",
      })
    }
    expect(spy).not.toHaveBeenCalled()
  })

  /**
   * A 4xx keeps its own status and its own words. Collapsing every failure into `502 upstream
   * request failed` would make a bad parameter, a rejected key and a real outage look identical:
   * NSRDB answers 400 naming the parameter it wants, and the caller has to see that
   */
  it('forwards a 4xx upstream status and the reason it gave', async () => {
    passthroughCaches()
    captureFetch(
      new Response('{"errors":["The required \'email\' parameter must be valid"]}', {
        status: 400,
      }),
    )
    const response = await call(`${NSRDB_PATH}?wkt=POINT(-71.06+42.37)&names=tmy`)
    expect(response.status).toBe(400)
    expect(String((await response.json()).error)).toContain('email')
  })

  it('keeps a 5xx as a 502, so a caller is never told THIS service failed', async () => {
    passthroughCaches()
    captureFetch(new Response('upstream exploded', { status: 503 }))
    const response = await call(`${PVGIS_PATH}?lat=42.37&lon=-71.06`)
    expect(response.status).toBe(502)
  })

  it('never lets the key ride back out on an upstream error body', async () => {
    passthroughCaches()
    captureFetch(new Response(`bad request for api_key=${ENV.NSRDB_API_KEY}`, { status: 403 }))
    const response = await call(`${NSRDB_PATH}?wkt=POINT(-71.06+42.37)&names=tmy`)
    const body = String((await response.json()).error)
    expect(body).not.toContain(ENV.NSRDB_API_KEY)
    expect(body).toContain('[redacted]')
  })

  /**
   * The same guard for the paid Open-Meteo key, whose parameter has no underscore. The bare key
   * is the half only the literal match can catch, so the body carries it both ways. A 404 is
   * answered as it stands: only a refused key is asked again on the free host
   */
  it('never lets the paid key ride back out on an upstream error body either', async () => {
    passthroughCaches()
    const fetched = captureFetch(
      new Response(`not found for apikey=${PAID_KEY} and ${PAID_KEY} was echoed`, {
        status: 404,
      }),
    )
    const response = await call(`${METEO_PATH}?${HOURLY_QUERY}`, PAID_ENV)
    expect(response.status).toBe(404)
    expect(new URL(fetched.url()).host).toBe('customer-archive-api.open-meteo.com')
    const body = String((await response.json()).error)
    expect(body).not.toContain(PAID_KEY)
    expect(body).toContain('apikey=[redacted] and [redacted] was echoed')
  })

  it('504s an upstream timeout', async () => {
    passthroughCaches()
    vi.stubGlobal('fetch', () => {
      const error = new Error('timed out')
      error.name = 'TimeoutError'
      return Promise.reject(error)
    })
    const response = await call(`${PVGIS_PATH}?lat=42.37&lon=-71.06`)
    expect(response.status).toBe(504)
    expect(await response.json()).toEqual({ error: 'upstream request timed out' })
  })

  it('502s a network failure', async () => {
    passthroughCaches()
    vi.stubGlobal('fetch', () => Promise.reject(new Error('ECONNREFUSED')))
    const response = await call(`${PVGIS_PATH}?lat=42.37&lon=-71.06`)
    expect(response.status).toBe(502)
  })
})

/**
 * PVGIS in maintenance answers 302 to a notice page, which `fetch` follows to a 200. Every route
 * here answers with data, so a page is an outage
 */
describe('an upstream that answers with a web page', () => {
  /** One PVGIS ask with a body of this type from upstream, and the keys the global tier was given */
  const ask = async (contentType: string) => {
    passthroughCaches()
    captureFetch(new Response('body', { headers: { 'Content-Type': contentType } }))
    const written: string[] = []
    const store: KVStore = {
      getWithMetadata: () => Promise.resolve({ value: null, metadata: null }),
      put: (key) => {
        written.push(key)
        return Promise.resolve()
      },
    }
    const waited: Promise<unknown>[] = []
    const response = await call(
      `${PVGIS_PATH}?lat=42.37&lon=-71.06`,
      { ...ENV, WEATHER_CACHE: store },
      {
        waitUntil: (promise) => {
          waited.push(promise)
        },
      },
    )
    await Promise.all(waited)
    return { response, written }
  }

  it('502s a page for the outage time and keeps it out of KV, and passes JSON and CSV through', async () => {
    for (const type of ['text/html; charset=utf-8', 'Text/HTML']) {
      const { response, written } = await ask(type)
      expect(response.status, type).toBe(502)
      expect(response.headers.get('Cache-Control')).toBe(
        `public, max-age=${String(TTL_OUTAGE_SECONDS)}`,
      )
      expect(await response.json()).toEqual({ error: 'upstream answered with a web page' })
      expect(written).toEqual([])
    }
    for (const type of ['application/json', 'text/csv']) {
      const { response, written } = await ask(type)
      expect(response.status, type).toBe(200)
      expect(response.headers.get('Content-Type')).toBe(type)
      expect(await response.text()).toBe('body')
      expect(written).toHaveLength(1)
    }
  })
})

/**
 * The allowlist pins what can be asked, and nothing stopped one script asking it all day with the
 * NSRDB key. The limit sits after the cache lookup and before the upstream call, so a
 * hit costs nobody anything and what is metered is exactly what spends a quota
 */
describe('the per-caller limit', () => {
  /** A stand-in for the ratelimit binding: a count per key, refusing past the window's limit */
  const fakeLimit = (
    limit: number,
  ): { readonly env: ProxyEnv; readonly keys: () => readonly string[] } => {
    const counts = new Map<string, number>()
    return {
      env: {
        ...ENV,
        PROXY_LIMIT: {
          limit: ({ key }) => {
            const count = (counts.get(key) ?? 0) + 1
            counts.set(key, count)
            return Promise.resolve({ success: count <= limit })
          },
        },
      },
      keys: () => [...counts.keys()],
    }
  }

  /** a fresh upstream body per call, since a Response body can be read once */
  const freshFetch = (): { calls: () => number } => {
    let calls = 0
    vi.stubGlobal('fetch', () => {
      calls += 1
      return Promise.resolve(new Response('upstream body'))
    })
    return { calls: () => calls }
  }

  const from = (address: string, env: ProxyEnv): Promise<Response> => {
    const url = `https://host${PVGIS_PATH}?lat=42.37&lon=-71.06`
    const route = matchRoute(new URL(url).pathname)
    if (route === null) throw new Error('no pvgis route')
    return handleRoute(route, {
      request: new Request(url, { headers: { 'CF-Connecting-IP': address } }),
      env,
      ctx,
    })
  }

  it('turns the 121st upstream call in a minute away, with a minute to wait', async () => {
    passthroughCaches()
    const fetched = freshFetch()
    const limited = fakeLimit(120)
    for (let i = 0; i < 120; i += 1) {
      expect((await from('203.0.113.7', limited.env)).status).toBe(200)
    }
    const refused = await from('203.0.113.7', limited.env)
    expect(refused.status).toBe(429)
    expect(refused.headers.get('Retry-After')).toBe('60')
    expect(await refused.json()).toEqual({
      error: 'too many requests from this address: try again in a minute',
    })
    expect(fetched.calls()).toBe(120)
    // keyed on the connecting address, so another caller isn't turned away with the first
    expect(limited.keys()).toEqual(['203.0.113.7'])
    expect((await from('198.51.100.9', limited.env)).status).toBe(200)
  })

  it("doesn't count a cache hit", async () => {
    const cache = {
      match: () => Promise.resolve(new Response('cached')),
      put: () => Promise.resolve(),
    }
    vi.stubGlobal('caches', { default: cache, open: () => Promise.resolve(cache) })
    const fetched = freshFetch()
    const limited = fakeLimit(0)
    const response = await from('203.0.113.7', limited.env)
    expect(await response.text()).toBe('cached')
    expect(limited.keys()).toEqual([])
    expect(fetched.calls()).toBe(0)
  })

  it("runs with no limit at all where there's no binding, which is local dev", async () => {
    passthroughCaches()
    freshFetch()
    expect((await from('203.0.113.7', ENV)).status).toBe(200)
  })
})

describe('corsHeaders', () => {
  it('echoes an allowed origin and varies on it', () => {
    const headers = corsHeaders(ENV, 'https://garden.example.org')
    expect(headers.get('Access-Control-Allow-Origin')).toBe('https://garden.example.org')
    expect(headers.get('Vary')).toBe('Origin')
    expect(headers.get('Access-Control-Allow-Methods')).toBe('GET, OPTIONS')
  })

  it('tolerates whitespace around configured entries', () => {
    const env = { ...ENV, ALLOWED_ORIGINS: ' https://a.example ,  https://b.example ' }
    expect(corsHeaders(env, 'https://b.example').get('Access-Control-Allow-Origin')).toBe(
      'https://b.example',
    )
  })

  it('omits the header for an origin that is not listed', () => {
    for (const origin of [
      'https://evil.example',
      'https://garden.example.org.evil.example',
      'http://garden.example.org',
      null,
    ]) {
      expect(corsHeaders(ENV, origin).get('Access-Control-Allow-Origin')).toBeNull()
    }
  })

  it('allows nothing when ALLOWED_ORIGINS is empty, and has no wildcard escape', () => {
    for (const allowed of ['', ' ', '*']) {
      const headers = corsHeaders({ ...ENV, ALLOWED_ORIGINS: allowed }, 'https://evil.example')
      expect(headers.get('Access-Control-Allow-Origin')).toBeNull()
    }
  })
})

/**
 * The place-name lookup, which a browser could never have done politely.
 *
 * Three things this leg exists for, and each has a test below. It identifies the application in
 * the way the OSM usage policy asks and a browser is forbidden from doing. It shares one answer
 * between every visitor asking the same question, which is what "cache where possible" means
 * when the callers are thirty people in a room. It keys on the words, because a search is
 * the question that produces a point and has none of its own
 */
describe('the geocoders, which have a policy rather than a rate limit', () => {
  it('routes the three paths src/data actually builds', () => {
    expect(matchRoute(SEARCH_PATH)?.upstream).toBe('nominatim')
    expect(matchRoute(REVERSE_PATH)?.upstream).toBe('nominatim')
    expect(matchRoute(PHOTON_PATH)?.upstream).toBe('photon')
    // and nothing else on those hosts: an allowlist
    expect(matchRoute(`${PROXY_PREFIX}/nominatim/status.php`)).toBeNull()
    expect(matchRoute(`${PROXY_PREFIX}/nominatim/lookup`)).toBeNull()
  })

  it('tells the upstream who is asking, which is the whole reason it is proxied', async () => {
    passthroughCaches()
    let sent: HeadersInit | undefined
    vi.stubGlobal('fetch', (_url: string, init?: RequestInit) => {
      sent = init?.headers
      return Promise.resolve(new Response('[]'))
    })
    await call(`${SEARCH_PATH}?q=amherst`)
    const agent = (sent as Record<string, string> | undefined)?.['User-Agent'] ?? ''
    expect(agent).toContain('agrivoltaic-garden-designer')
    // and says where to find whoever runs it, taken from the origins this proxy serves
    expect(agent).toContain('https://garden.example.org')
  })

  it('falls back to the bare name when no origin is configured to point at', () => {
    expect(identifyingUserAgent({ ...ENV, ALLOWED_ORIGINS: '' })).toBe(
      'agrivoltaic-garden-designer',
    )
  })

  it('forwards the search verbatim to the upstream', async () => {
    passthroughCaches()
    const fetched = captureFetch(new Response('[]'))
    await call(`${SEARCH_PATH}?q=amherst+massachusetts&format=jsonv2&limit=8`)
    const url = new URL(fetched.url())
    expect(url.host).toBe('nominatim.openstreetmap.org')
    expect(url.pathname).toBe('/search')
    expect(url.searchParams.get('q')).toBe('amherst massachusetts')
    expect(url.searchParams.get('format')).toBe('jsonv2')
  })

  /**
   * One question, one cache entry. The upstream can't tell these apart either, and a key that
   * could would mean the classroom case this proxy exists for still cost one request per person
   */
  it('treats the same question written three ways as one question', () => {
    const key = (query: string): string =>
      buildQueryCacheKey({
        upstream: 'nominatim',
        query,
        dataset: 'search',
        variant: '',
        schemaVersion: 1,
      })
    expect(key('Amherst, MA')).toBe(key(' amherst,  ma '))
    expect(key('AMHERST, MA')).toBe(key('Amherst, MA'))
    expect(normalizeQuery('  Two   Words ')).toBe('two words')
    // and two different questions are two entries, which is the half that is easy to break
    expect(key('amherst')).not.toBe(key('northampton'))
  })

  it("keys a search on the words and not on a location it doesn't have", () => {
    const key = buildQueryCacheKey({
      upstream: 'nominatim',
      query: 'amherst',
      dataset: 'search',
      variant: '',
      schemaVersion: 1,
    })
    expect(key).toContain('/q/')
    expect(key).toContain('amherst')
    // encoded, because a cache key is a URL path and a place name can hold a slash or a space
    expect(
      buildQueryCacheKey({
        upstream: 'nominatim',
        query: 'a/b c',
        dataset: 'search',
        variant: '',
        schemaVersion: 1,
      }),
    ).not.toContain('a/b')
  })

  it('refuses a search with nothing in it, rather than asking the upstream for nothing', async () => {
    passthroughCaches()
    captureFetch()
    for (const query of ['', '   ']) {
      const response = await call(`${SEARCH_PATH}?q=${encodeURIComponent(query)}`)
      expect(response.status).toBe(400)
      expect(await response.text()).toContain('query is required')
    }
    expect((await call(SEARCH_PATH)).status).toBe(400)
  })

  /**
   * The allowlist pins the host and the path, so this can never be a general relay. What it can
   * still be asked is anything a geocoder can be asked, and the risk that carries is our origin
   * being the one the upstream blocks
   */
  it('refuses a query long enough to be somebody else using this as their geocoder', async () => {
    passthroughCaches()
    captureFetch()
    const response = await call(`${SEARCH_PATH}?q=${'a'.repeat(QUERY_LIMIT + 1)}`)
    expect(response.status).toBe(400)
    expect(await response.text()).toContain('at most')
    // and the length that is a real place name isn't refused
    expect((await call(`${SEARCH_PATH}?q=${'a'.repeat(QUERY_LIMIT)}`)).status).not.toBe(400)
  })

  /**
   * The other side of the same upstream: a reverse lookup IS about a point, so it keys like
   * everything else here and refuses without one
   */
  it('keys the reverse lookup on the point, and refuses without one', async () => {
    passthroughCaches()
    const fetched = captureFetch(new Response('{}'))
    await call(`${REVERSE_PATH}?lat=42.3736&lon=-72.5199&format=jsonv2`)
    expect(new URL(fetched.url()).pathname).toBe('/reverse')
    expect((await call(REVERSE_PATH)).status).toBe(400)
  })

  /**
   * A week, where a typical year is held for one. A closed fact can't change. A place index
   * gains a street, and a grower typing an address added last month has to find it
   */
  it('holds a place name for a week rather than a year', () => {
    expect(matchRoute(SEARCH_PATH)?.ttlSeconds).toBe(TTL_GEOCODE_SECONDS)
    expect(TTL_GEOCODE_SECONDS).toBeLessThan(TTL_TMY_SECONDS)
  })
})
