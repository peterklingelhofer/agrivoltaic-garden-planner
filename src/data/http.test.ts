import { afterEach, beforeEach, describe, expect, it } from 'bun:test'
import { vi } from '../../test/vi'
import { matchRoute, PROXY_PREFIX, ROUTES } from '../../workers/proxy/routes'
import {
  BROWSER_DIRECT,
  DEFAULT_FETCH_OPTIONS,
  fetchJson,
  MIN_INTERVAL_MS,
  plainUpstreamMessage,
  rateLimitWindow,
  REMEMBERED_CACHE,
  requestUrl,
  PROXIED_DEADLINE_MS,
  RESPONSE_DEADLINE_MS,
  UpstreamError,
  UpstreamTimeout,
  windowResetMs,
  WORKER_PROXIED,
} from './http'

/**
 * `fetch` has no timeout of its own, so without one here an upstream that takes the connection and
 * then says nothing holds the guided setup on "Working..." for as long as the browser will hold the
 * socket. SoilGrids did exactly that (measured: no status line and no bytes after 90 s). What
 * matters in these tests is the pair of properties that fixes it without breaking the large
 * downloads: the wait for the SERVER is bounded, and the wait for the BODY isn't, because the
 * ten-year hourly archive is 4.8 MB and legitimately takes seconds to arrive
 */

const OPTIONS = { ...DEFAULT_FETCH_OPTIONS, deadlineMs: 60, retries: 2 }

const original = globalThis.fetch

afterEach(() => {
  globalThis.fetch = original
  vi.restoreAllMocks()
})

/** Answers headers at once, then takes `bodyMs` to produce the body, and honors the signal */
const slowBody = (bodyMs: number): typeof fetch =>
  vi.fn(async (_url: unknown, init?: { signal?: AbortSignal | null }) => {
    init?.signal?.throwIfAborted()
    return {
      ok: true,
      status: 200,
      json: () =>
        new Promise((resolve, reject) => {
          const timer = setTimeout(() => {
            resolve({ value: 'arrived' })
          }, bodyMs)
          init?.signal?.addEventListener('abort', () => {
            clearTimeout(timer)
            reject(init.signal?.reason)
          })
        }),
    }
  }) as unknown as typeof fetch

/** Never answers at all, and only settles when the caller aborts it */
const silent = (): typeof fetch =>
  vi.fn(
    (_url: unknown, init?: { signal?: AbortSignal | null }) =>
      new Promise((_resolve, reject) => {
        init?.signal?.addEventListener('abort', () => {
          reject(init.signal?.reason)
        })
      }),
  ) as unknown as typeof fetch

const call = (): Promise<unknown> =>
  fetchJson('open-meteo', '/v1/archive', new URLSearchParams({ q: '1' }), OPTIONS)

/** the one the browser reaches itself, so the caller's deadline is the whole of the wait */
const callDirect = (): Promise<unknown> =>
  fetchJson('nasa-power', '/api/temporal/hourly/point', new URLSearchParams({ q: '1' }), OPTIONS)

describe('an upstream that never answers', () => {
  it('is refused once the deadline passes', async () => {
    globalThis.fetch = silent()
    await expect(callDirect()).rejects.toBeInstanceOf(UpstreamTimeout)
  })

  it('is asked exactly once, because a retry only buys another deadline of waiting', async () => {
    const stub = silent()
    globalThis.fetch = stub
    await expect(callDirect()).rejects.toBeInstanceOf(UpstreamTimeout)
    expect(stub).toHaveBeenCalledTimes(1)
  })

  it('names the upstream and reports no status, because there was no status line', async () => {
    globalThis.fetch = silent()
    const error = await callDirect().catch((reason: unknown) => reason)
    expect(error).toBeInstanceOf(UpstreamTimeout)
    expect((error as UpstreamTimeout).upstream).toBe('nasa-power')
    expect((error as UpstreamTimeout).status).toBe(0)
  })

  /**
   * The proxy bounds its own wait for an upstream and answers 504 past it, so a request through
   * it is given that long and a little more, whatever shorter deadline the caller carried: at
   * 12 s a phone gave up on a ten-year archive the proxy received and cached two seconds later
   */
  it("is waited on past the proxy's own timeout when it sits behind the Worker", async () => {
    vi.useFakeTimers()
    try {
      globalThis.fetch = silent()
      let settled = false
      const outcome = call()
        .catch((reason: unknown) => reason)
        .finally(() => {
          settled = true
        })
      // the deadline is set after an await, so it exists once the microtasks have drained
      await vi.advanceTimersByTimeAsync(0)
      await vi.advanceTimersByTimeAsync(PROXIED_DEADLINE_MS - 1)
      expect(settled).toBe(false)
      await vi.advanceTimersByTimeAsync(2)
      expect(await outcome).toBeInstanceOf(UpstreamTimeout)
      expect(PROXIED_DEADLINE_MS).toBeGreaterThan(RESPONSE_DEADLINE_MS)
    } finally {
      vi.useRealTimers()
    }
  })
})

describe('a request straight to a service', () => {
  /**
   * Firefox and Safari ask a service's permission before they send it a header outside the browser's
   * short safe list, and NASA POWER answers that question with a 404, so the request fails there
   */
  it('carries no header a browser asks permission for', async () => {
    const stub = slowBody(0)
    globalThis.fetch = stub
    await callDirect()
    expect(stub).toHaveBeenCalledWith(
      expect.anything(),
      expect.objectContaining({ headers: { Accept: 'application/json' } }),
    )
  })

  it('passes the Worker by where the caller asks, and is given only its own deadline', async () => {
    const stub = silent()
    globalThis.fetch = stub
    const options = { ...OPTIONS, direct: true }
    const request = fetchJson('open-meteo', '/v1/archive', new URLSearchParams({ q: '1' }), options)
    await expect(request).rejects.toThrow(UpstreamTimeout)
    expect(stub).toHaveBeenCalledWith(
      'https://archive-api.open-meteo.com/v1/archive?q=1',
      expect.anything(),
    )
  })
})

describe('an upstream whose body is slower than the deadline', () => {
  it('is read to the end, because the deadline is on the headers and nothing else', async () => {
    globalThis.fetch = slowBody(OPTIONS.deadlineMs * 3)
    await expect(callDirect()).resolves.toEqual({ value: 'arrived' })
  })
})

/**
 * A lookup whose place was typed over ends its download. `AbortSignal.any` came to browsers later
 * than the oldest ones the build is for, so a lookup has to land and to end without it
 */
describe('a request whose caller can end it, in a browser without AbortSignal.any', () => {
  const any = Object.getOwnPropertyDescriptor(AbortSignal, 'any')
  beforeEach(() => {
    Object.defineProperty(AbortSignal, 'any', { value: undefined, configurable: true })
  })
  afterEach(() => {
    if (any !== undefined) Object.defineProperty(AbortSignal, 'any', any)
  })
  const callWith = (signal: AbortSignal): Promise<unknown> =>
    fetchJson('nasa-power', '/api/temporal/hourly/point', new URLSearchParams({ q: '1' }), {
      ...OPTIONS,
      signal,
    })

  it('lands', async () => {
    globalThis.fetch = slowBody(1)
    await expect(callWith(new AbortController().signal)).resolves.toEqual({ value: 'arrived' })
  })

  it('ends while its body is still coming, and is not asked again', async () => {
    const sent = slowBody(60_000)
    const caller = new AbortController()
    globalThis.fetch = ((...request: Parameters<typeof fetch>) => {
      setTimeout(() => {
        caller.abort(new Error('another place'))
      }, 5)
      return sent(...request)
    }) as typeof fetch
    await expect(callWith(caller.signal)).rejects.toThrow('another place')
    expect(sent).toHaveBeenCalledTimes(1)
  })

  it('ends before it starts where the caller had already given up', async () => {
    globalThis.fetch = slowBody(60_000)
    await expect(callWith(AbortSignal.abort(new Error('another place')))).rejects.toThrow(
      'another place',
    )
  })
})

describe('an upstream that answers with an error status', () => {
  it('is still retried, which is what the retries were always for', async () => {
    const stub = vi.fn().mockResolvedValue({ ok: false, status: 503 })
    globalThis.fetch = stub as unknown as typeof fetch
    await expect(call()).rejects.toThrow(/having trouble at its end/)
    expect(stub).toHaveBeenCalledTimes(OPTIONS.retries + 1)
  })

  /**
   * A rate limit is the one error status that must NOT be ridden out. The backoff here is a
   * quarter of a second and these upstreams are free and unauthenticated, so a retry spends two
   * more of the very requests the limit is counting. Measured: a handful of reloads in a minute
   * earns a 429, and each reload was making three requests into it
   */
  it('gives up at once on a rate limit', async () => {
    const stub = vi.fn().mockResolvedValue({ ok: false, status: 429 })
    globalThis.fetch = stub as unknown as typeof fetch
    await expect(call()).rejects.toThrow(/as many requests as it allows/)
    expect(stub).toHaveBeenCalledTimes(1)
  })

  /**
   * Which allowance ran out is in the body, and the sentence and the retry both come off it.
   * Open-Meteo clears its hourly counter in the first minute after the hour and its daily one in
   * the first minute after midnight UTC, so telling everybody to wait a minute would be wrong for
   * fifty-nine minutes of every hour
   */
  it('reads which allowance ran out and says when it comes back', async () => {
    const refused = (reason: string): typeof fetch =>
      vi.fn().mockResolvedValue({
        ok: false,
        status: 429,
        text: () => Promise.resolve(JSON.stringify({ error: true, reason })),
      }) as unknown as typeof fetch

    globalThis.fetch = refused(
      'Hourly API request limit exceeded. Please try again in the next hour.',
    )
    const hourly = (await call().catch((thrown: unknown) => thrown)) as UpstreamError
    expect(hourly.message).toMatch(/this hour/)
    expect(hourly.message).toMatch(/when the hour turns/)
    expect(hourly.retryAfterMs).toBeGreaterThan(60_000)
    expect(hourly.retryAfterMs).toBeLessThanOrEqual(3_660_000)

    globalThis.fetch = refused('Daily API request limit exceeded. Please try again tomorrow.')
    const daily = (await call().catch((thrown: unknown) => thrown)) as UpstreamError
    expect(daily.message).toMatch(/today/)
    expect(daily.message).toMatch(/midnight UTC/)
    expect(daily.retryAfterMs).toBeGreaterThan(60_000)
    expect(daily.retryAfterMs).toBeLessThanOrEqual(86_460_000)

    globalThis.fetch = refused(
      'Minutely API request limit exceeded. Please try again in one minute.',
    )
    const minutely = (await call().catch((thrown: unknown) => thrown)) as UpstreamError
    expect(minutely.message).toMatch(/in a minute/)
    expect(minutely.retryAfterMs).toBe(60_000)
    // the technical version keeps the upstream's own words, for whoever is debugging
    expect(minutely.detail).toContain('Minutely API request limit exceeded')
  })

  it('lands a retry a minute past the boundary the counter is cleared on', () => {
    // 10:20:00 UTC
    const now = Date.UTC(2026, 8, 6, 10, 20, 0)
    expect(windowResetMs('minute', now)).toBe(60_000)
    expect(windowResetMs('hour', now)).toBe(40 * 60_000 + 60_000)
    expect(windowResetMs('day', now)).toBe((13 * 60 + 40) * 60_000 + 60_000)
    expect(rateLimitWindow('Too many concurrent requests')).toBe('minute')
    expect(rateLimitWindow('')).toBe('minute')
  })

  /**
   * What reaches the screen is the sentence, and what reaches a debugger is the status. Both, and
   * in that order: `state/safe.ts` flattens a thrown error to its `message`, so the plain wording
   * has to BE the message or no panel will ever print it
   */
  it('says what went wrong in words, and keeps the technical version beside it', async () => {
    globalThis.fetch = vi
      .fn()
      .mockResolvedValue({ ok: false, status: 503 }) as unknown as typeof fetch
    const error = await call().catch((thrown: unknown) => thrown)
    expect(error).toBeInstanceOf(UpstreamError)
    const upstream = error as UpstreamError
    expect(upstream.message).toBe(plainUpstreamMessage('open-meteo', 503))
    expect(upstream.message).toContain('the weather service')
    expect(upstream.message).not.toContain('open-meteo')
    expect(upstream.detail).toBe('open-meteo responded 503')
    expect(upstream.status).toBe(503)
  })

  it('says in words that a service could not be reached', async () => {
    globalThis.fetch = vi.fn(() =>
      Promise.reject(new TypeError('Failed to fetch')),
    ) as unknown as typeof fetch
    const error = await callDirect().catch((reason: unknown) => reason)
    expect(error).toBeInstanceOf(UpstreamError)
    expect((error as UpstreamError).message).toBe(plainUpstreamMessage('nasa-power', 0))
    expect((error as UpstreamError).detail).toContain('Failed to fetch')
  })

  it('never names a hostname to a grower, whatever the failure was', () => {
    for (const status of [0, 404, 429, 500, 503, 403]) {
      expect(plainUpstreamMessage('open-meteo', status)).not.toMatch(/open-meteo|http|[0-9]{3}/)
    }
  })
})

describe('the default options every caller inherits', () => {
  it('carry a finite deadline, so no caller can ask for an unbounded wait by accident', () => {
    expect(DEFAULT_FETCH_OPTIONS.deadlineMs).toBe(RESPONSE_DEADLINE_MS)
    expect(Number.isFinite(RESPONSE_DEADLINE_MS)).toBe(true)
  })
})

/**
 * The two halves of one contract, checked against each other.
 *
 * `src/data/http.ts` builds the URL and `ROUTES` decides what is reachable, and the tests here run
 * the real code of both. Hardcoded copies would go on passing while a path drifted on either side
 * and the deployed app 404ed: an allowlist that doesn't match the caller is an outage, and a
 * silent one, because nothing in the client can tell a blocked path from a dead upstream
 */
describe('the client and the allowlist agree on every proxied path', () => {
  const CLIENT_CALLS: readonly (readonly [(typeof WORKER_PROXIED)[number], string])[] = [
    ['pvgis', '/api/v5_3/tmy'],
    ['nsrdb', '/api/nsrdb/v2/solar/nsrdb-GOES-tmy-v4-0-0-download.csv'],
    ['nsrdb', '/api/nsrdb/v2/solar/nsrdb-GOES-aggregated-v4-0-0-download.csv'],
    ['open-meteo', '/v1/archive'],
    ['nominatim', '/search'],
    ['nominatim', '/reverse'],
    ['photon', '/api'],
    ['soilgrids', '/soilgrids/v2.0/properties/query'],
  ]

  it('routes every URL the client builds for a proxied upstream', () => {
    for (const [upstream, path] of CLIENT_CALLS) {
      const url = requestUrl(upstream, path, new URLSearchParams({ lat: '1', lon: '2' }))
      const matched = matchRoute(new URL(url, 'https://host').pathname)
      expect(matched?.upstream, `${upstream}${path}`).toBe(upstream)
    }
  })

  it('leaves no route unreachable from the client', () => {
    const reachable = new Set(CLIENT_CALLS.map(([upstream, path]) => `${upstream}${path}`))
    for (const route of ROUTES) {
      expect(
        reachable.has(`${route.upstream}${route.path}`),
        `${route.upstream}${route.path}`,
      ).toBe(true)
    }
  })

  it('sends every proxied upstream through the worker and nothing else', () => {
    for (const upstream of WORKER_PROXIED) {
      expect(requestUrl(upstream, '/x', new URLSearchParams()), upstream).toContain(PROXY_PREFIX)
    }
    // the weather is the one nothing in the app can do without, so it's named.
    // A loop over the list would still pass if the list were emptied
    expect(WORKER_PROXIED).toContain('open-meteo')
    /**
     * And the place-name lookup, named here because Chrome drops the User-Agent a page sets: its
     * Nominatim searches would arrive anonymous against a policy that asks callers to identify
     * themselves, and nothing in the client can fix that
     */
    expect(WORKER_PROXIED).toContain('nominatim')
    expect(WORKER_PROXIED).toContain('photon')
    expect(requestUrl('nominatim', '/search', new URLSearchParams())).toContain(PROXY_PREFIX)
    /**
     * And the soil map, named for the same reason: ISRIC allows 5 calls a minute and promises no
     * uptime, and a lookup asks up to five times. Straight from the browser every page load spent
     * that allowance again, where the edge answers a repeat
     */
    expect(WORKER_PROXIED).toContain('soilgrids')
    expect(BROWSER_DIRECT).not.toContain('soilgrids')
    expect(requestUrl('soilgrids', '/soilgrids/v2.0/properties/query', new URLSearchParams())).toBe(
      `${PROXY_PREFIX}/soilgrids/soilgrids/v2.0/properties/query`,
    )
    // what stays browser-direct stays browser-direct: these have no key and no policy, so putting
    // them behind an edge would buy nothing and cost a hop
    for (const upstream of BROWSER_DIRECT) {
      expect(requestUrl(upstream, '/x', new URLSearchParams()), upstream).not.toContain(
        PROXY_PREFIX,
      )
    }
  })
})

/**
 * A decade of measured weather ending in 2024 can't change, and a lookup that fetched it again on
 * every reload would pay about 314 of Open-Meteo's weighted calls each time, against an allowance
 * of 600 a minute and 5,000 an hour from one address. What is held is the response itself, in the
 * browser's own Cache Storage under the request URL. What is asserted is that the second ask never
 * reaches `fetch`, that the first is stored, and that nothing is stored for a request that didn't
 * ask to be remembered
 */
describe('an answer asked to be remembered', () => {
  const held = new Map<string, Response>()
  const cache = {
    // a real Cache hands back a fresh body on every match. A Map would hand back a read one
    match: (url: string) => Promise.resolve(held.get(url)?.clone()),
    put: (url: string, response: Response) => {
      held.set(url, response)
      return Promise.resolve()
    },
  }

  afterEach(() => {
    held.clear()
    vi.unstubAllGlobals()
  })

  const answering = (): ReturnType<typeof vi.fn> =>
    vi.fn(() => Promise.resolve(new Response(JSON.stringify({ value: 'kept' }), { status: 200 })))

  it('is fetched once and served from this browser after that', async () => {
    const opened = vi.fn(() => Promise.resolve(cache))
    vi.stubGlobal('caches', { open: opened })
    const stub = answering()
    globalThis.fetch = stub as unknown as typeof fetch
    const options = { ...OPTIONS, remember: true }
    const query = new URLSearchParams({ start_date: '2015-01-01' })

    await expect(fetchJson('open-meteo', '/v1/archive', query, options)).resolves.toEqual({
      value: 'kept',
    })
    expect(stub).toHaveBeenCalledTimes(1)
    expect(opened).toHaveBeenCalledWith(REMEMBERED_CACHE)
    expect(held.size).toBe(1)

    await expect(fetchJson('open-meteo', '/v1/archive', query, options)).resolves.toEqual({
      value: 'kept',
    })
    expect(stub).toHaveBeenCalledTimes(1)
  })

  it("stores nothing for a request that didn't ask, and a refusal is never stored", async () => {
    vi.stubGlobal('caches', { open: () => Promise.resolve(cache) })
    globalThis.fetch = answering() as unknown as typeof fetch
    await call()
    expect(held.size).toBe(0)

    globalThis.fetch = vi
      .fn()
      .mockResolvedValue({ ok: false, status: 429 }) as unknown as typeof fetch
    await expect(
      fetchJson('open-meteo', '/v1/archive', new URLSearchParams({ q: '2' }), {
        ...OPTIONS,
        remember: true,
      }),
    ).rejects.toBeInstanceOf(UpstreamError)
    expect(held.size).toBe(0)
  })

  it('tells `onResponse` of a kept answer as it does of a fresh one', async () => {
    vi.stubGlobal('caches', { open: () => Promise.resolve(cache) })
    const stub = answering()
    globalThis.fetch = stub as unknown as typeof fetch
    const onResponse = vi.fn()
    const options = { ...OPTIONS, remember: true, onResponse }
    const query = new URLSearchParams({ q: 'kept' })
    await fetchJson('open-meteo', '/v1/archive', query, options)
    await fetchJson('open-meteo', '/v1/archive', query, options)
    expect(stub).toHaveBeenCalledTimes(1)
    expect(onResponse).toHaveBeenCalledTimes(2)
  })

  it('fetches as it always did where the platform has no Cache Storage', async () => {
    vi.stubGlobal('caches', undefined)
    const stub = answering()
    globalThis.fetch = stub as unknown as typeof fetch
    const options = { ...OPTIONS, remember: true }
    await fetchJson('open-meteo', '/v1/archive', new URLSearchParams({ q: '3' }), options)
    await fetchJson('open-meteo', '/v1/archive', new URLSearchParams({ q: '3' }), options)
    expect(stub).toHaveBeenCalledTimes(2)
  })
})

/**
 * Holds every request until the test lets its headers arrive, and its body until the test finishes
 * it, so what has been sent can be read at each step. `release` lets everything go, what is sent
 * afterwards too, so a failed check leaves no request waiting in a line
 */
const heldFetch = () => {
  const sent: { readonly arrive: () => void; readonly finish: () => void }[] = []
  let released = false
  globalThis.fetch = vi.fn(
    () =>
      new Promise((respond) => {
        let finish: () => void = () => undefined
        const body = new Promise<void>((resolve) => {
          finish = resolve
        })
        const arrive = (): void => {
          respond({
            ok: true,
            status: 200,
            json: () => body.then(() => ({})),
            text: () => body.then(() => ''),
          })
        }
        sent.push({ arrive, finish })
        if (released) {
          arrive()
          finish()
        }
      }),
  ) as unknown as typeof fetch
  const release = (): void => {
    released = true
    for (const request of sent) {
      request.arrive()
      request.finish()
    }
  }
  return { sent, release }
}

const pause = (ms: number): Promise<void> =>
  new Promise((resolve) => {
    setTimeout(resolve, ms)
  })

const query = (q: string): URLSearchParams => new URLSearchParams({ q })

describe('two requests to one service', () => {
  it('are both out at once for Open-Meteo', async () => {
    const { sent, release } = heldFetch()
    const outcomes = [
      fetchJson('open-meteo', '/v1/archive', query('1'), OPTIONS),
      fetchJson('open-meteo', '/v1/archive', query('2'), OPTIONS),
    ]
    try {
      await pause(0)
      expect(sent).toHaveLength(2)
    } finally {
      release()
      await Promise.all(outcomes)
    }
  })

  /** Sends two, and reads that the second stays unsent until the first has its whole body */
  const takeTurns = async (
    upstream: 'nasa-power' | 'open-meteo' | 'soilgrids',
    minIntervalMs: number,
  ): Promise<void> => {
    const { sent, release } = heldFetch()
    const options = { ...OPTIONS, deadlineMs: 5_000, minIntervalMs }
    const outcomes = [
      fetchJson(upstream, '/x', query('1'), options),
      fetchJson(upstream, '/x', query('2'), options),
    ]
    const longer = Math.max(minIntervalMs, MIN_INTERVAL_MS[upstream]) + 50
    try {
      await vi.waitFor(() => expect(sent).toHaveLength(1))
      sent[0]?.arrive()
      await pause(longer)
      expect(sent).toHaveLength(1)
      sent[0]?.finish()
      await vi.waitFor(() => expect(sent).toHaveLength(2))
    } finally {
      release()
      await Promise.all(outcomes)
    }
  }

  it('take turns where the service has an interval', async () => {
    await takeTurns('nasa-power', 0)
  })

  it('take turns for another service with no interval', async () => {
    await takeTurns('soilgrids', 0)
  })

  it('take turns where the caller asks for an interval of its own', async () => {
    await takeTurns('open-meteo', 40)
  })
})

describe('a caller waiting to hear that its request has started to be answered', () => {
  it('is told when the headers arrive, with the body still to be read', async () => {
    const { sent, release } = heldFetch()
    const onResponse = vi.fn()
    let read = false
    const outcome = fetchJson('open-meteo', '/v1/archive', query('1'), {
      ...OPTIONS,
      onResponse,
    }).then(() => {
      read = true
    })
    try {
      await pause(0)
      expect(onResponse).not.toHaveBeenCalled()
      sent[0]?.arrive()
      await pause(0)
      expect(onResponse).toHaveBeenCalledTimes(1)
      expect(read).toBe(false)
    } finally {
      release()
      await outcome
    }
    expect(onResponse).toHaveBeenCalledTimes(1)
  })

  it('is told once for a request that took a retry', async () => {
    globalThis.fetch = vi
      .fn()
      .mockResolvedValueOnce({ ok: false, status: 503 })
      .mockResolvedValueOnce({
        ok: true,
        status: 200,
        json: () => Promise.resolve({}),
      }) as unknown as typeof fetch
    const onResponse = vi.fn()
    await fetchJson('open-meteo', '/v1/archive', query('1'), { ...OPTIONS, onResponse })
    expect(onResponse).toHaveBeenCalledTimes(1)
  })

  it('is never told of a refusal', async () => {
    const onResponse = vi.fn()
    for (const status of [429, 404]) {
      globalThis.fetch = vi.fn().mockResolvedValue({ ok: false, status }) as unknown as typeof fetch
      await expect(
        fetchJson('open-meteo', '/v1/archive', query('1'), { ...OPTIONS, retries: 0, onResponse }),
      ).rejects.toBeInstanceOf(UpstreamError)
    }
    globalThis.fetch = silent()
    await expect(
      fetchJson('nasa-power', '/x', query('1'), { ...OPTIONS, onResponse }),
    ).rejects.toBeInstanceOf(UpstreamTimeout)
    expect(onResponse).not.toHaveBeenCalled()
  })
})
