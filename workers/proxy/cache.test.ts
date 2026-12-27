import { afterEach, describe, expect, it } from 'bun:test'
import { vi } from '../../test/vi'
import {
  buildCacheKey,
  cacheRequestUrl,
  isWebPage,
  KV_BODY_LIMIT_BYTES,
  quantizeCoordinate,
  TTL_ERROR_SECONDS,
  TTL_OUTAGE_SECONDS,
  TTL_TMY_SECONDS,
  withCache,
} from './cache'
import type { ExecutionContextLike, KVStore } from './env'

const stubCaches = (): { store: Map<string, Response>; waited: Promise<unknown>[] } => {
  const store = new Map<string, Response>()
  const cache = {
    match: (request: Request) => Promise.resolve(store.get(request.url)?.clone()),
    put: (request: Request, response: Response) => {
      store.set(request.url, response)
      return Promise.resolve()
    },
  }
  vi.stubGlobal('caches', { default: cache, open: () => Promise.resolve(cache) })
  return { store, waited: [] }
}

const contextWith = (waited: Promise<unknown>[]): ExecutionContextLike => ({
  waitUntil: (promise) => {
    waited.push(promise)
  },
})

interface Stored {
  readonly value: ArrayBuffer
  readonly metadata: unknown
  readonly expirationTtl: number
}

/** A stand-in for the KV namespace that remembers what it was given and for how long */
const fakeStore = (): { store: KVStore; entries: Map<string, Stored> } => {
  const entries = new Map<string, Stored>()
  return {
    entries,
    store: {
      getWithMetadata: (key) => {
        const held = entries.get(key)
        return Promise.resolve(
          held === undefined
            ? { value: null, metadata: null }
            : { value: held.value, metadata: held.metadata },
        )
      },
      put: (key, value, options) => {
        entries.set(key, {
          value,
          metadata: options.metadata,
          expirationTtl: options.expirationTtl,
        })
        return Promise.resolve()
      },
    },
  }
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('quantizeCoordinate', () => {
  it('collapses coordinates inside one 0.01 deg cell', () => {
    expect(quantizeCoordinate(42.3736).toFixed(2)).toBe('42.37')
    expect(quantizeCoordinate(42.3701).toFixed(2)).toBe('42.37')
  })

  it('keeps the sign of southern and western coordinates', () => {
    expect(quantizeCoordinate(-71.0589).toFixed(2)).toBe('-71.06')
    expect(quantizeCoordinate(-33.87).toFixed(2)).toBe('-33.87')
  })

  it("doesn't split the equator or prime meridian across a signed zero", () => {
    expect(quantizeCoordinate(-0.004).toFixed(2)).toBe(quantizeCoordinate(0.004).toFixed(2))
  })
})

describe('buildCacheKey', () => {
  const parts = {
    upstream: 'pvgis',
    latitudeDeg: 42.3736,
    longitudeDeg: -71.0589,
    dataset: 'tmy',
    variant: 'default',
    schemaVersion: 1,
  } as const

  it('renders the documented v{n}/{upstream}/{lat}/{lon}/{dataset}/{years} scheme', () => {
    expect(buildCacheKey(parts)).toBe('v1/pvgis/42.37/-71.06/tmy/default')
  })

  it('gives two points in the same 0.01 deg cell the same key', () => {
    expect(buildCacheKey({ ...parts, latitudeDeg: 42.3701 })).toBe(buildCacheKey(parts))
  })

  it('separates upstreams, datasets, year ranges and schema versions', () => {
    const keys = new Set([
      buildCacheKey(parts),
      buildCacheKey({ ...parts, upstream: 'nsrdb' }),
      buildCacheKey({ ...parts, dataset: 'psm3-tmy' }),
      buildCacheKey({ ...parts, variant: 'tmy' }),
      buildCacheKey({ ...parts, schemaVersion: 2 }),
    ])
    expect(keys.size).toBe(5)
  })

  it("materializes as a synthetic request url that can't resolve on the network", () => {
    expect(cacheRequestUrl(buildCacheKey(parts))).toBe(
      'https://cache.invalid/v1/pvgis/42.37/-71.06/tmy/default',
    )
  })
})

/**
 * A route that sets no precision keeps two decimals, and the keys already held depend on it: a
 * changed byte in one is a cold cache for every place the deployment has answered. The literal
 * below is the weather's key as it has always been written
 */
describe('buildCacheKey, coordinate precision', () => {
  const meteo = {
    upstream: 'open-meteo',
    latitudeDeg: 42.3736,
    longitudeDeg: -72.5199,
    dataset: 'era5-archive',
    variant: 'end_date=2024-12-31&hourly=shortwave_radiation&start_date=2015-01-01&timezone=UTC',
    schemaVersion: 1,
  } as const

  it('keeps the open-meteo key byte for byte, at its half-cell boundaries and its signed zero', () => {
    expect(buildCacheKey(meteo)).toBe(
      'v1/open-meteo/42.37/-72.52/era5-archive/end_date=2024-12-31&hourly=shortwave_radiation&start_date=2015-01-01&timezone=UTC',
    )
    expect(buildCacheKey({ ...meteo, latitudeDeg: 42.375, longitudeDeg: -72.525 })).toContain(
      '/42.38/-72.52/',
    )
    expect(buildCacheKey({ ...meteo, latitudeDeg: -0.0049, longitudeDeg: -179.995 })).toContain(
      '/0.00/-179.99/',
    )
  })

  const soil = {
    upstream: 'soilgrids',
    latitudeDeg: 42.3736,
    longitudeDeg: -72.5199,
    dataset: 'properties',
    variant: 'value=mean',
    schemaVersion: 1,
  } as const

  it('keys to the decimals a route asks for', () => {
    const fine = { ...soil, coordinateDecimals: 3 }
    expect(buildCacheKey(fine)).toBe('v1/soilgrids/42.374/-72.520/properties/value=mean')
    expect(quantizeCoordinate(42.3736, 3).toFixed(3)).toBe('42.374')
    // 55 m north is the same cell and 220 m north is the next one
    expect(buildCacheKey({ ...fine, latitudeDeg: 42.3741 })).toBe(buildCacheKey(fine))
    expect(buildCacheKey({ ...fine, latitudeDeg: 42.3756 })).not.toBe(buildCacheKey(fine))
  })

  it('gives two gardens 280 m apart a key each at three decimals, where two decimals gave one', () => {
    const north = { ...soil, latitudeDeg: 42.3711 }
    expect(buildCacheKey(north)).toBe(buildCacheKey(soil))
    expect(buildCacheKey({ ...north, coordinateDecimals: 3 })).not.toBe(
      buildCacheKey({ ...soil, coordinateDecimals: 3 }),
    )
  })

  it("doesn't split the equator or prime meridian across a signed zero at three decimals either", () => {
    const fine = { ...soil, coordinateDecimals: 3 }
    expect(buildCacheKey({ ...fine, latitudeDeg: -0.0004, longitudeDeg: -0.0004 })).toBe(
      buildCacheKey({ ...fine, latitudeDeg: 0.0004, longitudeDeg: 0.0004 }),
    )
  })
})

describe('withCache', () => {
  it('calls the producer once and serves the second read from cache', async () => {
    const { waited } = stubCaches()
    const produce = vi.fn(() => Promise.resolve(new Response('body', { status: 200 })))

    const first = await withCache('k', TTL_TMY_SECONDS, contextWith(waited), produce)
    expect(await first.text()).toBe('body')
    await Promise.all(waited)

    const second = await withCache('k', TTL_TMY_SECONDS, contextWith(waited), produce)
    expect(await second.text()).toBe('body')
    expect(produce).toHaveBeenCalledTimes(1)
  })

  it('stores a successful response for the full ttl', async () => {
    const { waited } = stubCaches()
    const response = await withCache('ok', TTL_TMY_SECONDS, contextWith(waited), () =>
      Promise.resolve(new Response('body')),
    )
    expect(response.headers.get('Cache-Control')).toBe(`public, max-age=${String(TTL_TMY_SECONDS)}`)
    expect(TTL_TMY_SECONDS).toBe(31_536_000)
  })

  it('pins a refusal for 60 s, not a year', async () => {
    const { waited } = stubCaches()
    const response = await withCache('bad', TTL_TMY_SECONDS, contextWith(waited), () =>
      Promise.resolve(new Response('slow down', { status: 429 })),
    )
    expect(response.status).toBe(429)
    expect(response.headers.get('Cache-Control')).toBe(
      `public, max-age=${String(TTL_ERROR_SECONDS)}`,
    )
    expect(TTL_ERROR_SECONDS).toBe(60)
  })

  /**
   * The client schedules its first retry a minute after a failure, so an outage held for a
   * minute answered that retry with the failure it had already read
   */
  it('holds an outage for less than the minute the client waits to ask again', async () => {
    const { waited } = stubCaches()
    for (const status of [502, 504]) {
      const response = await withCache(
        `down-${String(status)}`,
        TTL_TMY_SECONDS,
        contextWith(waited),
        () => Promise.resolve(new Response('nope', { status })),
      )
      expect(response.status).toBe(status)
      expect(response.headers.get('Cache-Control')).toBe(
        `public, max-age=${String(TTL_OUTAGE_SECONDS)}`,
      )
    }
    expect(TTL_OUTAGE_SECONDS).toBeLessThan(60)
  })

  it('strips upstream Set-Cookie, which both breaks cache.put and leaks onto our origin', async () => {
    const { waited } = stubCaches()
    const upstream = new Response('body', {
      headers: {
        'Content-Type': 'application/json',
        'Set-Cookie': 'jrc_cookie=secret; Secure',
        'Content-Security-Policy': "default-src 'self' https://europa.eu",
        'Strict-Transport-Security': 'max-age=31536000',
      },
    })
    const response = await withCache('cookies', TTL_TMY_SECONDS, contextWith(waited), () =>
      Promise.resolve(upstream),
    )
    expect(response.headers.get('Set-Cookie')).toBeNull()
    expect(response.headers.get('Content-Security-Policy')).toBeNull()
    expect(response.headers.get('Strict-Transport-Security')).toBeNull()
    expect(response.headers.get('Content-Type')).toBe('application/json')
    expect(response.headers.get('X-Content-Type-Options')).toBe('nosniff')
  })

  it('defers the cache write to waitUntil rather than the response path', async () => {
    const { waited, store } = stubCaches()
    await withCache('deferred', TTL_TMY_SECONDS, contextWith(waited), () =>
      Promise.resolve(new Response('body')),
    )
    // the upstream's answer, then the write
    expect(waited).toHaveLength(2)
    await Promise.all(waited)
    expect(store.has(cacheRequestUrl('deferred'))).toBe(true)
  })

  it("holds the upstream's answer while it's on its way, so both tiers get it though the asker has left", async () => {
    const { waited, store } = stubCaches()
    const global = fakeStore()
    const turn = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 0))
    let arrive: (response: Response) => void = () => undefined
    // never awaited: the asker is gone, and only what `waitUntil` holds still runs
    void withCache(
      'left',
      TTL_TMY_SECONDS,
      contextWith(waited),
      () =>
        new Promise<Response>((resolve) => {
          arrive = resolve
        }),
      { store: global.store },
    )
    await turn()
    expect(waited).toHaveLength(1)
    const hold = waited[0]
    let holding = true
    void hold?.then(() => {
      holding = false
    })
    await turn()
    expect(holding).toBe(true)

    arrive(new Response('body'))
    await hold
    // both writes were handed over before the hold let go
    expect(waited).toHaveLength(3)
    await Promise.all(waited)
    expect(store.has(cacheRequestUrl('left'))).toBe(true)
    expect(global.entries.has('left')).toBe(true)
  })
})

/**
 * The Cache API is per data center. A visitor in Frankfurt and one in Sydney asking about the
 * same town were two upstream requests, and the open-meteo allowance is pooled behind this
 * Worker's egress, so the second was paid for by everybody. KV is one store for every data
 * center, read on a local miss and written on an upstream answer
 */
describe('withCache, the global tier', () => {
  it('serves a local miss from the global tier, and warms the local cache from it', async () => {
    const { waited, store } = stubCaches()
    const global = fakeStore()
    global.entries.set('global', {
      value: await new Response('from kv').arrayBuffer(),
      metadata: { contentType: 'text/csv' },
      expirationTtl: TTL_TMY_SECONDS,
    })
    const produce = vi.fn(() => Promise.resolve(new Response('from upstream')))

    const response = await withCache('global', TTL_TMY_SECONDS, contextWith(waited), produce, {
      store: global.store,
    })
    expect(await response.text()).toBe('from kv')
    expect(response.headers.get('Content-Type')).toBe('text/csv')
    expect(response.headers.get('Cache-Control')).toBe(`public, max-age=${String(TTL_TMY_SECONDS)}`)
    expect(produce).not.toHaveBeenCalled()
    await Promise.all(waited)
    expect(store.has(cacheRequestUrl('global'))).toBe(true)
  })

  it('writes an upstream answer to both tiers, for the route ttl, with its content type', async () => {
    const { waited, store } = stubCaches()
    const global = fakeStore()
    await withCache(
      'both',
      TTL_TMY_SECONDS,
      contextWith(waited),
      () =>
        Promise.resolve(new Response('body', { headers: { 'Content-Type': 'application/json' } })),
      { store: global.store },
    )
    await Promise.all(waited)
    expect(store.has(cacheRequestUrl('both'))).toBe(true)
    const held = global.entries.get('both')
    expect(new TextDecoder().decode(held?.value)).toBe('body')
    expect(held?.metadata).toEqual({ contentType: 'application/json' })
    expect(held?.expirationTtl).toBe(TTL_TMY_SECONDS)
  })

  it('never writes an upstream failure to the global tier', async () => {
    const { waited, store } = stubCaches()
    const global = fakeStore()
    await withCache(
      'failed',
      TTL_TMY_SECONDS,
      contextWith(waited),
      () => Promise.resolve(new Response('nope', { status: 502 })),
      { store: global.store },
    )
    await Promise.all(waited)
    // the local 60 s pin still applies. The global tier is for answers
    expect(store.has(cacheRequestUrl('failed'))).toBe(true)
    expect(global.entries.size).toBe(0)
  })

  it("skips the global tier for a body it couldn't hold", async () => {
    const { waited } = stubCaches()
    const global = fakeStore()
    await withCache(
      'large',
      TTL_TMY_SECONDS,
      contextWith(waited),
      () => Promise.resolve(new Response(new Uint8Array(KV_BODY_LIMIT_BYTES + 1))),
      { store: global.store },
    )
    await Promise.all(waited)
    expect(global.entries.size).toBe(0)
    expect(KV_BODY_LIMIT_BYTES).toBe(20 * 1024 * 1024)
  })

  it('treats a failing global tier as a miss, and a rejected write as nothing', async () => {
    const { waited } = stubCaches()
    const logged = vi.spyOn(console, 'error').mockImplementation(() => undefined)
    const broken: KVStore = {
      getWithMetadata: () => Promise.reject(new Error('KV GET failed')),
      put: () => Promise.reject(new Error('KV PUT failed: 429')),
    }
    const response = await withCache(
      'broken',
      TTL_TMY_SECONDS,
      contextWith(waited),
      () => Promise.resolve(new Response('body')),
      { store: broken },
    )
    expect(await response.text()).toBe('body')
    await Promise.all(waited)
    expect(logged).toHaveBeenCalledTimes(2)
    logged.mockRestore()
  })
})

describe('isWebPage', () => {
  it('tells a web page from data by the content type, in any case and with parameters', () => {
    for (const type of [
      'text/html',
      'text/html; charset=utf-8',
      'TEXT/HTML',
      'application/xhtml+xml',
      // what `Headers.get` gives for a header sent twice
      'text/html, text/html; charset=UTF-8',
      'application/json, text/html',
    ]) {
      expect(isWebPage(type), type).toBe(true)
    }
    for (const type of ['application/json', 'text/csv', 'text/plain', 'text/htmlx', null]) {
      expect(isWebPage(type), String(type)).toBe(false)
    }
  })
})

/**
 * PVGIS in maintenance redirects to a notice page, which `fetch` follows to a 200, and a tier
 * holding that page would hand it out for the whole ttl
 */
describe('withCache, a web page already held', () => {
  const NOTICE = '<!doctype html><title>Maintenance</title>'
  const PAGE_TYPE = 'text/html; charset=utf-8'
  const ANSWER = '{"outputs":{}}'
  const answering = () =>
    vi.fn(() =>
      Promise.resolve(new Response(ANSWER, { headers: { 'Content-Type': 'application/json' } })),
    )

  it('asks again when the edge holds a page, and puts the answer over it', async () => {
    const { waited, store } = stubCaches()
    store.set(
      cacheRequestUrl('page'),
      new Response(NOTICE, { headers: { 'Content-Type': PAGE_TYPE } }),
    )
    const produce = answering()

    const response = await withCache('page', TTL_TMY_SECONDS, contextWith(waited), produce)
    expect(await response.text()).toBe(ANSWER)
    expect(produce).toHaveBeenCalledTimes(1)
    await Promise.all(waited)
    expect(await store.get(cacheRequestUrl('page'))?.text()).toBe(ANSWER)
  })

  it('asks again when the global tier holds a page, and puts the answer in both tiers', async () => {
    const { waited, store } = stubCaches()
    const global = fakeStore()
    global.entries.set('page', {
      value: await new Response(NOTICE).arrayBuffer(),
      metadata: { contentType: PAGE_TYPE },
      expirationTtl: TTL_TMY_SECONDS,
    })
    const produce = answering()

    const response = await withCache('page', TTL_TMY_SECONDS, contextWith(waited), produce, {
      store: global.store,
    })
    expect(await response.text()).toBe(ANSWER)
    expect(produce).toHaveBeenCalledTimes(1)
    await Promise.all(waited)
    expect(await store.get(cacheRequestUrl('page'))?.text()).toBe(ANSWER)
    const held = global.entries.get('page')
    expect(new TextDecoder().decode(held?.value)).toBe(ANSWER)
    expect(held?.metadata).toEqual({ contentType: 'application/json' })
  })
})

/**
 * Where the per-caller limit sits: after every tier has missed and before the upstream is asked,
 * so a hit costs nobody anything and a refusal is cached nowhere
 */
describe('withCache, admission', () => {
  it('returns a refusal as it stands, asks no upstream and caches nothing', async () => {
    const { waited, store } = stubCaches()
    const produce = vi.fn(() => Promise.resolve(new Response('body')))
    const response = await withCache('refused', TTL_TMY_SECONDS, contextWith(waited), produce, {
      admit: () => Promise.resolve(new Response('slow down', { status: 429 })),
    })
    expect(response.status).toBe(429)
    expect(produce).not.toHaveBeenCalled()
    expect(waited).toHaveLength(0)
    expect(store.size).toBe(0)
  })

  it("isn't asked on a hit in either tier", async () => {
    const { waited } = stubCaches()
    const admit = vi.fn(() => Promise.resolve(null))
    const global = fakeStore()
    global.entries.set('held', {
      value: await new Response('from kv').arrayBuffer(),
      metadata: { contentType: 'text/plain' },
      expirationTtl: TTL_TMY_SECONDS,
    })
    const produce = (): Promise<Response> => Promise.resolve(new Response('from upstream'))
    await withCache('held', TTL_TMY_SECONDS, contextWith(waited), produce, {
      store: global.store,
      admit,
    })
    await Promise.all(waited)
    // and by now it is in the local tier too
    await withCache('held', TTL_TMY_SECONDS, contextWith(waited), produce, { admit })
    expect(admit).not.toHaveBeenCalled()
  })

  it('lets an admitted caller through to the upstream', async () => {
    const { waited } = stubCaches()
    const response = await withCache(
      'admitted',
      TTL_TMY_SECONDS,
      contextWith(waited),
      () => Promise.resolve(new Response('body')),
      { admit: () => Promise.resolve(null) },
    )
    expect(await response.text()).toBe('body')
  })
})
