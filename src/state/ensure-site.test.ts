import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { beforeEach, describe, expect, it, mock } from 'bun:test'
import { vi } from '../../test/vi'
import type { LatitudeBand } from '../data/timezone-bands'
import { siteFixture, tmyFixture } from '../recommend/testkit'
import type { LatLon } from '../types/geo'
import type { SoilProfile } from '../types/site'
import { arrayId, bedId, cropId } from '../types/ids'
import { degrees, degreesLatitude, degreesLongitude, epochMillis } from '../types/units'
import { vec2 } from './geom'

const resolveSite = vi.fn()

/* captured before the mock is installed, so the spread carries the real module */
const actualSite = await import('../data/site')
mock.module('../data/site', () => ({ ...actualSite, resolveSite }))

/**
 * The layout search itself isn't the subject here, only that the site is settled before it. Left
 * real it runs five annual bakes to prove a retry, which is slow enough alone and behaves
 * differently under the whole suite's parallelism
 */
const actualDesignBridge = await import('./design-bridge')
const runDesignSuggestions = vi.fn(
  (): Promise<unknown> => Promise.resolve({ ok: false, message: 'not the subject' }),
)
mock.module('./design-bridge', () => ({ ...actualDesignBridge, runDesignSuggestions }))

/** The worker client, so a light check can be left at work and landed later */
let landBake: (result: unknown) => void = () => undefined
const lightResult = {
  raster: { quality: { subdivision: 'reinhart-mf4' } },
  bedLight: [],
  elapsedMs: 1,
  physics: 'rust-wasm',
}
const cancelAll = vi.fn()
const actualWorkerClient = await import('../sim/worker/client')
mock.module('../sim/worker/client', () => ({
  ...actualWorkerClient,
  createSimClient: () => ({
    run: () =>
      new Promise((resolve) => {
        landBake = resolve
      }),
    cancelAll,
    terminate: () => undefined,
  }),
}))

const { DEFAULT_TIME, resetAppStore, showingExample, useAppStore } = await import('./store')
const { DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL, DEFAULT_ROW_GEOMETRY, makeArray } = await import(
  './defaults'
)
const { lightGeometryKey } = await import('./light-freshness')
const { undo } = await import('./history')
const { ACID_SOIL, scenarioSetFixture } = await import('./testkit')
const { STORAGE_KEY, viewOf, WRITE_DELAY_MS } = await import('./persist')

const state = (): ReturnType<typeof useAppStore.getState> => useAppStore.getState()

beforeEach(() => {
  localStorage.clear()
  resetAppStore()
  resolveSite.mockReset()
  resolveSite.mockResolvedValue({ site: siteFixture(), weather: tmyFixture(), years: [] })
  cancelAll.mockReset()
})

/**
 * With no unusual action at all, a design restored without its site can show its town in the
 * toolbar, a fully baked garden in the scene and ready in the header, while the sidebar has no site
 * and seven panels refuse to work.
 *
 * `PersistedDesign` carries `location` without `site`, so every route that restores a design
 * without going through the questions restores everything DERIVED from a site while leaving the
 * site itself unresolved: the example, "Skip to the full editor", and any reload of a saved
 * garden. What follows is the promise that fixes it: the app looks up the place it has been
 * naming on screen since the first frame
 */
describe('the place the app is already showing gets looked up', () => {
  it('resolves the location nobody has resolved yet', async () => {
    expect(state().site.status).toBe('idle')
    await state().ensureSite()
    expect(resolveSite).toHaveBeenCalledTimes(1)
    // no country: the boot lookup has no geocoder answer to take one from. The signal ends its
    // weather download when another place takes over, and the function at the end is the store
    // listening for each part of the lookup to land
    expect(resolveSite).toHaveBeenCalledWith(
      DEFAULT_LOCATION,
      DEFAULT_LOCATION_LABEL,
      expect.any(AbortSignal),
      null,
      expect.any(Function),
    )
    expect(state().site.status).toBe('ready')
    expect(state().weather.status).toBe('ready')
  })

  /** Safe to call from anywhere is the whole point, so calling it twice must cost one lookup */
  it("doesn't look the same place up twice", async () => {
    await state().ensureSite()
    await state().ensureSite()
    await state().ensureSite()
    expect(resolveSite).toHaveBeenCalledTimes(1)
  })

  /**
   * A failure stays failed. Retrying on every render would put a site lookup on a timer against
   * an upstream that has already said no, and the visitor's own remedy is the Resolve control
   */
  it('leaves a failed lookup alone', async () => {
    resolveSite.mockRejectedValueOnce(new Error('upstream said no'))
    await state().ensureSite()
    expect(state().site.status).toBe('error')
    await state().ensureSite()
    expect(resolveSite).toHaveBeenCalledTimes(1)
  })

  /**
   * The layout search settles the editor's site before it runs, so the two can never disagree about
   * the place the answers named. Left alone the engine resolves a site of its own and never hands
   * it back, and the visitor would reach a results step quoting real kWh and DLI for their town
   * while the sidebar one click away still said nothing had been looked up
   */
  it('settles the site before the layout search, including after a failed lookup', async () => {
    resolveSite.mockRejectedValueOnce(new Error('upstream said no'))
    await state().ensureSite()
    expect(state().site.status).toBe('error')

    // a press is the visitor asking, which is the retry `ensureSite` deliberately won't do
    await state().suggestDesigns()
    expect(resolveSite).toHaveBeenCalledTimes(2)
    expect(state().site.status).toBe('ready')
  })

  /**
   * The press is answered before the lookup it has to run first lands. That lookup is seconds on a
   * phone, and a button that shows nothing for that long reads as broken
   */
  it('shows the search as running while the lookup it needs first is still out', async () => {
    resolveSite.mockRejectedValueOnce(new Error('upstream said no'))
    await state().ensureSite()
    let land: (value: unknown) => void = () => undefined
    resolveSite.mockReturnValueOnce(
      new Promise((resolve) => {
        land = resolve
      }),
    )
    const press = state().suggestDesigns()
    await Promise.resolve()
    expect(state().onboarding.designs.status).toBe('loading')
    expect(state().sidebarStep).toBe('panels')
    land({ site: siteFixture(), weather: tmyFixture(), years: [] })
    await press
    expect(state().site.status).toBe('ready')
  })

  /** A lookup that fails again ends the search with its own sentence, without running twice */
  it("fails the search with the lookup's sentence when the place can't be looked up", async () => {
    resolveSite.mockRejectedValue(new Error('upstream said no'))
    await state().ensureSite()
    await state().suggestDesigns()
    expect(resolveSite).toHaveBeenCalledTimes(2)
    const designs = state().onboarding.designs
    const site = state().site
    expect(designs.status).toBe('error')
    expect(site.status).toBe('error')
    if (designs.status === 'error' && site.status === 'error') {
      expect(designs.message).toBe(site.message)
    }
  })

  /** And it never overrides a place the visitor actually chose */
  it('leaves a resolved site alone', async () => {
    await state().resolveSite(
      { latitudeDeg: degreesLatitude(1.35), longitudeDeg: degreesLongitude(103.8) },
      'Singapore',
    )
    expect(resolveSite).toHaveBeenCalledTimes(1)
    await state().ensureSite()
    expect(resolveSite).toHaveBeenCalledTimes(1)
    expect(state().locationLabel).toBe('Singapore')
  })
})

describe('a new place is a new sky', () => {
  // the resolver answers for the place it was asked about, as the real one does
  beforeEach(() => {
    resolveSite.mockImplementation((location: LatLon) =>
      Promise.resolve({ site: siteFixture({ location }), weather: tmyFixture(), years: [] }),
    )
  })
  const baked = (): void => {
    const plot = state().plot
    useAppStore.setState((s) => ({
      ...s,
      raster: { status: 'ready', value: {} as never },
      bedLight: [{ bedId: 'bed-1' } as never],
      lightGeometry: plot === null ? null : lightGeometryKey(plot),
    }))
  }

  /**
   * `lightGeometryKey` reads the plot alone, so on the key alone a raster baked for one town would
   * stay "ready", with its ranking, after another was typed over it. The lookup of a different
   * place idles the light, and the automatic run works the new sky out once the lookup lands
   */
  it.each([
    ['another latitude', degreesLatitude(42.32), DEFAULT_LOCATION.longitudeDeg],
    ['another longitude', DEFAULT_LOCATION.latitudeDeg, degreesLongitude(-80)],
  ])('idles the light when the site moves to %s', async (_, latitudeDeg, longitudeDeg) => {
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    baked()
    await state().resolveSite({ latitudeDeg, longitudeDeg }, 'Elsewhere')
    expect(state().raster.status).toBe('idle')
    expect(state().bedLight).toEqual([])
    expect(state().lightGeometry).toBeNull()
  })

  /**
   * The assistant's panel waits for a light run to end and starts the next one, so it may not see
   * the run gone while the last place's site is still there to run it over
   */
  it("takes the last place's run off the screen together with its site", async () => {
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    useAppStore.setState({ progress: { passesDone: 40, passesTotal: 100, elapsedMs: 9 } })
    const sites: string[] = []
    const stop = useAppStore.subscribe((s, previous) => {
      if (previous.progress !== null && s.progress === null) sites.push(s.site.status)
    })
    await state().resolveSite(northampton, 'Northampton')
    stop()
    expect(sites).toEqual(['loading'])
  })

  /** The example's own town at startup, or coordinates looked up twice: nothing to throw away */
  it('keeps the light when the same place is looked up again', async () => {
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    baked()
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    expect(state().raster.status).toBe('ready')
    expect(state().bedLight.length).toBe(1)
  })

  const northampton = {
    latitudeDeg: degreesLatitude(42.32),
    longitudeDeg: degreesLongitude(-72.63),
  }
  const layouts = { ok: true, value: scenarioSetFixture() }

  /** A run at work was started for the last place, so it ends with that place's light */
  it('ends the light check and the search at work for the last place', async () => {
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    let landSearch: (value: unknown) => void = () => undefined
    runDesignSuggestions.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          landSearch = resolve
        }),
    )
    const checking = state().runFinal()
    const searching = state().suggestDesigns()
    useAppStore.setState({ onboarding: { ...state().onboarding, progress: {} as never } })

    await state().resolveSite(northampton, 'Northampton')
    // the editor's client and the search's own
    expect(cancelAll).toHaveBeenCalledTimes(2)
    landBake(lightResult)
    landSearch(layouts)
    await Promise.all([checking, searching])
    expect(state().raster.status).toBe('idle')
    expect(state().onboarding.designs.status).toBe('idle')
    expect(state().onboarding.progress).toBeNull()
  })

  it("drops the last place's layouts, their preview and the precise check", async () => {
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    runDesignSuggestions.mockImplementationOnce(() => Promise.resolve(layouts))
    await state().suggestDesigns()
    state().previewScenario('balanced')
    expect(state().previewPlot).not.toBeNull()
    useAppStore.setState({ precise: { status: 'error', message: 'out of memory' } })

    await state().resolveSite(northampton, 'Northampton')
    expect(state().onboarding.designs.status).toBe('idle')
    expect(state().previewPlot).toBeNull()
    expect(state().previewArchetype).toBeNull()
    expect(state().precise.status).toBe('idle')
  })

  /**
   * The soil map can answer the second time it's asked, and the lookup then writes its pH onto the
   * beds. Nobody edited the garden, so the suggestion somebody is looking at stays drawn
   */
  it('leaves a suggested layout drawn when the light lands, and a second lookup of the place', async () => {
    const lookUp = (phUnits: number, sourceId: SoilProfile['sourceId']): Promise<void> => {
      const soil = { ...ACID_SOIL, phUnits, sourceId }
      const site = siteFixture({ location: DEFAULT_LOCATION, soil })
      resolveSite.mockResolvedValueOnce({ site, weather: tmyFixture(), years: [] })
      return state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    }
    await lookUp(6.5, 'default')
    runDesignSuggestions.mockImplementationOnce(() => Promise.resolve(layouts))
    await state().suggestDesigns()
    state().previewScenario('balanced')
    const drawn = state().previewPlot
    expect(drawn).not.toBeNull()

    const checking = state().runFinal()
    landBake(lightResult)
    await checking
    expect(state().raster.status).toBe('ready')
    expect(state().previewPlot).toBe(drawn)

    await lookUp(7.2, 'soilgrids')
    expect(state().plot?.beds.every((bed) => bed.soil.phUnits === 7.2)).toBe(true)
    expect(state().previewPlot).toBe(drawn)
    expect(state().previewArchetype).toBe('balanced')
  })

  /** The failed lookup leaves no site to compare with, and the last place's light still stands */
  it("drops the last place's light after a second lookup of it failed", async () => {
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    const checking = state().runFinal()
    landBake(lightResult)
    await checking
    resolveSite.mockRejectedValueOnce(new Error('offline'))
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    expect(state().site.status).toBe('error')
    expect(state().raster.status).toBe('ready')

    await state().resolveSite(northampton, 'Northampton')
    expect(state().raster.status).toBe('idle')
  })

  it('ends the light check and the search at work for a design that was forgotten', async () => {
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    let landSearch: (value: unknown) => void = () => undefined
    runDesignSuggestions.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          landSearch = resolve
        }),
    )
    const checking = state().runFinal()
    const searching = state().suggestDesigns()

    state().clearDesign()
    expect(cancelAll).toHaveBeenCalledTimes(2)
    landBake(lightResult)
    landSearch(layouts)
    await Promise.all([checking, searching])
    expect(state().raster.status).toBe('idle')
    expect(state().onboarding.designs.status).toBe('idle')
  })

  /** The search looks its own place up where there's no site, which may be a new one by then */
  it("runs a search whose own lookup drops the last place's light", async () => {
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    baked()
    resolveSite.mockRejectedValueOnce(new Error('offline'))
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    expect(state().raster.status).toBe('ready')
    state().setLocation(northampton, 'Northampton')

    runDesignSuggestions.mockImplementationOnce(() => Promise.resolve(layouts))
    await state().suggestDesigns()
    expect(state().raster.status).toBe('idle')
    expect(state().onboarding.designs.status).toBe('ready')
  })

  /** The first lookup of a new town drops what the last place left, so a second has nothing to drop */
  it('keeps what a search says when its new town is looked up again', async () => {
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    resolveSite.mockRejectedValueOnce(new Error('offline'))
    await state().resolveSite(northampton, 'Northampton')
    resolveSite.mockRejectedValueOnce(new Error('offline'))
    await state().suggestDesigns()
    expect(state().onboarding.designs.status).toBe('error')

    await state().resolveSite(northampton, 'Northampton')
    expect(state().site.status).toBe('ready')
    expect(state().onboarding.designs.status).toBe('error')
  })

  /** The search's own lookup where there's no site yet, and the same place looked up again */
  it('keeps the light check and the layouts when the place is the same', async () => {
    runDesignSuggestions.mockImplementationOnce(() => Promise.resolve(layouts))
    await state().suggestDesigns()
    expect(state().onboarding.designs.status).toBe('ready')
    const checking = state().runFinal()

    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    expect(cancelAll).not.toHaveBeenCalled()
    landBake(lightResult)
    await checking
    expect(state().raster.status).toBe('ready')
    expect(state().onboarding.designs.status).toBe('ready')
  })
})

/**
 * The area's own pH is worth defaulting to. Every new bed starts at
 * `DEFAULT_SOIL`, which nobody chose, so a site resolving is this app finally having an answer
 * of its own. A pH the visitor set, by typing or through an earlier lookup, is a different story
 */
describe('soil pH from the place', () => {
  const soilAt = (phUnits: number, sourceId: SoilProfile['sourceId']): SoilProfile => ({
    ...ACID_SOIL,
    phUnits,
    sourceId,
  })

  it('gives every default bed the site pH once the place resolves', async () => {
    resolveSite.mockResolvedValue({
      site: siteFixture({ soil: soilAt(7.23, 'soilgrids') }),
      weather: tmyFixture(),
      years: [],
    })
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    const beds = state().plot?.beds ?? []
    expect(beds.length).toBeGreaterThan(0)
    // rounded to 0.1, and the site's own source, with no bare 'user' left over
    expect(beds.every((bed) => bed.soil.phUnits === 7.2 && bed.soil.sourceId === 'soilgrids')).toBe(
      true,
    )
  })

  /** A copied default is still a default, and the bed panel reads the source to say so */
  it('stamps a copied default as the default it is', async () => {
    resolveSite.mockResolvedValue({
      site: siteFixture({ soil: soilAt(6.5, 'default') }),
      weather: tmyFixture(),
      years: [],
    })
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    const beds = state().plot?.beds ?? []
    expect(beds.length).toBeGreaterThan(0)
    expect(beds.every((bed) => bed.soil.sourceId === 'default' && bed.soil.phUnits === 6.5)).toBe(
      true,
    )
  })

  it('leaves a pH the visitor typed alone', async () => {
    const bed = state().plot?.beds[0]
    if (bed === undefined) throw new Error('no bed to test against')
    state().upsertBed({ ...bed, soil: { ...bed.soil, phUnits: 5.8, sourceId: 'user' } })

    resolveSite.mockResolvedValue({
      site: siteFixture({ soil: soilAt(7.2, 'soilgrids') }),
      weather: tmyFixture(),
      years: [],
    })
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)

    const after = state().plot?.beds.find((entry) => entry.id === bed.id)
    expect(after?.soil.phUnits).toBe(5.8)
    expect(after?.soil.sourceId).toBe('user')
  })

  /** A reading from the town before this one is still a reading nobody typed, so it follows */
  it("a bed carrying an earlier place's reading follows the new lookup", async () => {
    const bed = state().plot?.beds[0]
    if (bed === undefined) throw new Error('no bed to test against')
    state().upsertBed({ ...bed, soil: { ...bed.soil, phUnits: 4.9, sourceId: 'soilgrids' } })

    resolveSite.mockResolvedValue({
      site: siteFixture({ soil: soilAt(7.2, 'soilgrids') }),
      weather: tmyFixture(),
      years: [],
    })
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)

    const after = state().plot?.beds.find((entry) => entry.id === bed.id)
    expect(after?.soil.phUnits).toBe(7.2)
    expect(after?.soil.sourceId).toBe('soilgrids')
  })

  it('leaves a typed 6.5 alone', async () => {
    const bed = state().plot?.beds[0]
    if (bed === undefined) throw new Error('no bed to test against')
    state().upsertBed({ ...bed, soil: { ...bed.soil, phUnits: 6.5, sourceId: 'user' } })

    resolveSite.mockResolvedValue({
      site: siteFixture({ soil: soilAt(7.2, 'soilgrids') }),
      weather: tmyFixture(),
      years: [],
    })
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)

    const after = state().plot?.beds.find((entry) => entry.id === bed.id)
    expect(after?.soil.phUnits).toBe(6.5)
    expect(after?.soil.sourceId).toBe('user')
  })

  /**
   * The copy-in is the store's own edit. Counted as the visitor's, it would save the design 600 ms
   * after the lookup landed over a garden nobody had touched, and a notice that the browser's old
   * design couldn't be read would turn into "Saved" before they did anything
   */
  it('copies the pH without saving anything, and the next real edit carries it out', async () => {
    vi.useFakeTimers()
    try {
      resolveSite.mockResolvedValue({
        site: siteFixture({ soil: soilAt(7.2, 'soilgrids') }),
        weather: tmyFixture(),
        years: [],
      })
      await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
      expect(state().plot?.beds.every((bed) => bed.soil.sourceId === 'soilgrids')).toBe(true)
      vi.advanceTimersByTime(WRITE_DELAY_MS * 2)
      expect(localStorage.getItem(STORAGE_KEY)).toBeNull()
      expect(state().storage.outcome).toBe('idle')

      state().setPlantYear(3)
      vi.advanceTimersByTime(WRITE_DELAY_MS)
      const written = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? '{}') as {
        design?: { plot?: { beds?: readonly { soil: SoilProfile }[] } }
      }
      const beds = written.design?.plot?.beds ?? []
      expect(beds.length).toBeGreaterThan(0)
      expect(beds.every((bed) => bed.soil.sourceId === 'soilgrids')).toBe(true)
    } finally {
      vi.useRealTimers()
    }
  })
})

describe('the shipped example through its own lookup', () => {
  /**
   * At startup the lookup is under way before the asset has arrived. If it lands first and the pH
   * copy-in rebuilds the default plot, the loader reads that as an edit of the visitor's and bails,
   * and a slow connection never sees the example at all
   */
  it.each([
    ['with no step opened', 'place'],
    ['with a step opened first', 'plants'],
  ] as const)('still shows the example when the lookup lands first, %s', async (_, step) => {
    const realFetch = globalThis.fetch
    let release: () => void = () => {}
    const gate = new Promise<void>((resolve) => {
      release = resolve
    })
    globalThis.fetch = vi.fn(async (input: RequestInfo | URL) => {
      await gate
      const url = String(input)
      const name = url.slice(url.lastIndexOf('/') + 1)
      return new Response(readFileSync(join(process.cwd(), 'public', 'data', name)), {
        status: 200,
      })
    }) as never
    try {
      const pending = state().loadExample()
      state().setSidebarStep(step)
      resolveSite.mockResolvedValue({
        site: siteFixture({ soil: { ...ACID_SOIL, phUnits: 7.2, sourceId: 'soilgrids' } }),
        weather: tmyFixture(),
        years: [],
      })
      await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
      expect(state().plot?.beds.every((bed) => bed.soil.sourceId === 'soilgrids')).toBe(true)
      release()
      await pending
      expect(state().example).toBe('showing')
      expect(showingExample(state())).toBe(true)
      expect(state().sidebarStep).toBe(step)
    } finally {
      globalThis.fetch = realFetch
    }
  })

  /** The band's own example off the disk, whatever time zone this runs in */
  const withExample = async (band: LatitudeBand, run: () => Promise<void>): Promise<void> => {
    const realFetch = globalThis.fetch
    globalThis.fetch = vi.fn(async (input: RequestInfo | URL) => {
      const name = String(input).split('/').at(-1) ?? ''
      const served = name.replace(/low|temperate|high/, band)
      return new Response(readFileSync(join(process.cwd(), 'public', 'data', served)))
    }) as never
    try {
      await run()
    } finally {
      globalThis.fetch = realFetch
    }
  }
  const answerFor = (location: LatLon): unknown => ({
    site: siteFixture({ location }),
    weather: tmyFixture(),
    years: [],
  })
  const siteLocation = (): LatLon | null => {
    const { site } = state()
    return site.status === 'ready' ? site.value.location : null
  }

  /**
   * The browser's time zone picks the example, and two of the three aren't where the page opens.
   * Kept, the startup lookup would rank Phoenix's crops on Amherst's climate
   */
  it.each([
    ['before', true],
    ['after', false],
  ])("looks up the example's own town when the first lookup lands %s it", async (_, first) => {
    let landStartup: () => void = () => undefined
    resolveSite.mockImplementation((location: LatLon) =>
      location === DEFAULT_LOCATION
        ? new Promise((resolve) => {
            landStartup = () => resolve(answerFor(location))
          })
        : Promise.resolve(answerFor(location)),
    )
    await withExample('low', async () => {
      const startup = state().ensureSite()
      if (first) {
        landStartup()
        await startup
      }
      await state().loadExample()
      const [, , signal] = resolveSite.mock.calls[0] as [LatLon, string, AbortSignal]
      expect(signal.aborted).toBe(true)
      landStartup()
      await startup
      expect(state().locationLabel).toBe('Phoenix, Arizona')
      const posed = state().timeUtcMillis
      // what has `useAutoRecommend` ask for the town now named
      expect(state().site.status).toBe('idle')
      expect(state().weather.status).toBe('idle')
      await state().ensureSite()
      expect(siteLocation()).toEqual(state().location)
      // and the scene keeps its light and the hour it was posed at
      expect(state().timeUtcMillis).toBe(posed)
      expect(state().raster.status).toBe('ready')
      expect(showingExample(state())).toBe(true)
    })
  })

  it('looks nothing up again for an example where the page opens, or when it is cleared', async () => {
    await withExample('temperate', async () => {
      await state().ensureSite()
      await state().loadExample()
      expect(state().example).toBe('showing')
      expect(state().site.status).toBe('ready')
      state().clearExample()
      expect(state().site.status).toBe('ready')
    })
  })

  /**
   * The writer saves whatever moves the design. The example isn't the visitor's until they edit it,
   * and a browser that saved it would open on it next time as their own garden, with no light
   */
  it.each([['low'], ['temperate'], ['high']] as const)(
    'saves nothing for a visit that only looks around, nor for a cleared example, in the %s band',
    async (band) => {
      resolveSite.mockImplementation(async (location: LatLon) => answerFor(location))
      const saved = (): string | null => {
        vi.advanceTimersByTime(WRITE_DELAY_MS * 2)
        return localStorage.getItem(STORAGE_KEY)
      }
      vi.useFakeTimers()
      try {
        await withExample(band, async () => {
          const startup = state().ensureSite()
          await state().loadExample()
          expect(state().example).toBe('showing')
          expect(saved()).toBeNull()
          await startup
          await state().ensureSite()
          expect(saved()).toBeNull()
          state().setSidebarStep('plants')
          expect(saved()).toBeNull()
          state().clearExample()
          expect(saved()).toBeNull()
        })
      } finally {
        vi.useRealTimers()
      }
    },
  )

  /**
   * The app answers a press before the example's file is in, and what's only looked at is saved
   * with the design. A first visit that saved it would never be shown the example again
   */
  it.each([
    ['opened a step', () => state().setSidebarStep('plants')],
    ['switched to feet', () => state().setLengthUnit('ft')],
    ['selected a bed', () => state().selectBed(bedId('bed-2'))],
    ['selected the panels', () => state().selectArray(arrayId('array-1'))],
    ['changed the ground colors', () => state().setOverlay({ opacity: 0.5 })],
    [
      'changed how the scene is drawn',
      () => {
        state().setImagery(true)
        state().setLighting('low')
        state().setEffects({ ambientOcclusion: false })
      },
    ],
  ])('shows the example to a visitor who %s first, and saves nothing', async (_, look) => {
    const saved = (): string | null => {
      vi.advanceTimersByTime(WRITE_DELAY_MS * 2)
      return localStorage.getItem(STORAGE_KEY)
    }
    vi.useFakeTimers()
    try {
      await withExample('temperate', async () => {
        const pending = state().loadExample()
        look()
        const view = viewOf(state())
        expect(saved()).toBeNull()
        await pending
        expect(state().example).toBe('showing')
        expect(viewOf(state())).toEqual(view)
        state().setSidebarStep('light')
        expect(saved()).toBeNull()
      })
    } finally {
      vi.useRealTimers()
    }
  })

  /** None of these has changed the garden yet, and each one is the visitor's */
  it.each([
    ['a layout search', () => void state().suggestDesigns()],
    [
      'a precise check',
      () => useAppStore.setState({ precise: { status: 'running', progress: null } }),
    ],
    ['a shape being drawn', () => state().pushDraftVertex(vec2(0, 0))],
    ['a drag', () => state().setDragging(true)],
    ['a crop being carried', () => state().carry(cropId('tomato'))],
    [
      'a crop let go over a bed',
      () => {
        state().carry(cropId('tomato'))
        state().dropOnBed(bedId('bed-2'))
      },
    ],
    ['a saved design', () => state().saveDesign()],
  ])('gives way to %s while it was on the way', async (_, act) => {
    await withExample('temperate', async () => {
      const pending = state().loadExample()
      act()
      await pending
      expect(state().example).toBe('absent')
    })
  })

  /** Saved and then undone, the starting garden has to replace the edit in storage */
  it('keeps a saved copy up to date when the edit is undone', () => {
    const savedPlantYear = (): unknown => {
      vi.advanceTimersByTime(WRITE_DELAY_MS * 2)
      return JSON.parse(localStorage.getItem(STORAGE_KEY) ?? '{}').design?.plantYear
    }
    vi.useFakeTimers()
    try {
      state().setPlantYear(3)
      expect(savedPlantYear()).toBe(3)
      undo()
      expect(savedPlantYear()).toBe(1)
    } finally {
      vi.useRealTimers()
    }
  })

  /** Left alone, the copy would open on the next visit as the visitor's own garden */
  it('saves the cleared garden over a copy the visitor saved of the example', async () => {
    vi.useFakeTimers()
    try {
      await withExample('temperate', async () => {
        await state().loadExample()
        state().saveDesign()
        const saved = (): string => localStorage.getItem(STORAGE_KEY) ?? ''
        expect(saved()).toContain('"cropId"')
        state().clearExample()
        vi.advanceTimersByTime(WRITE_DELAY_MS * 2)
        expect(saved()).toContain('"plot"')
        expect(saved()).not.toContain('"cropId"')
      })
    } finally {
      vi.useRealTimers()
    }
  })

  /** The retry of the startup lookup names the town the example names, in an object of its own */
  it('saves nothing when the first lookup fails and its retry lands', async () => {
    vi.useFakeTimers()
    try {
      await withExample('temperate', async () => {
        resolveSite.mockRejectedValueOnce(new Error('offline'))
        await state().ensureSite()
        await state().loadExample()
        expect(state().site.status).toBe('error')
        await vi.advanceTimersByTimeAsync(60_000)
        expect(state().site.status).toBe('ready')
        expect(showingExample(state())).toBe(true)
        vi.advanceTimersByTime(WRITE_DELAY_MS * 2)
        expect(localStorage.getItem(STORAGE_KEY)).toBeNull()
      })
    } finally {
      vi.useRealTimers()
    }
  })

  /** On a slow connection the example can land over a run that has started, and it ends them all */
  it("leaves nothing on screen of the starting garden's runs", async () => {
    await withExample('temperate', async () => {
      const progress = { passesDone: 40, passesTotal: 100, elapsedMs: 9 }
      useAppStore.setState({
        progress,
        energy: { status: 'ready', value: {} as never },
      })
      await state().loadExample()
      expect(state().progress).toBeNull()
      expect(state().energy.status).toBe('idle')
    })
  })

  /** As a town typed over it does, for the assistant's panel, which starts the next run */
  it('takes a run off the screen together with its site, coming and going', async () => {
    await withExample('low', async () => {
      const progress = { passesDone: 40, passesTotal: 100, elapsedMs: 9 }
      const sites: string[] = []
      const stop = useAppStore.subscribe((s, previous) => {
        if (previous.progress !== null && s.progress === null) sites.push(s.site.status)
      })
      await state().ensureSite()
      useAppStore.setState({ progress })
      await state().loadExample()
      await state().ensureSite()
      useAppStore.setState({ progress })
      state().clearExample()
      stop()
      expect(sites).toEqual(['idle', 'idle'])
    })
  })

  it('goes back to the starting town, site and all, when that example is cleared', async () => {
    resolveSite.mockImplementation(async (location: LatLon) => answerFor(location))
    await withExample('low', async () => {
      await state().loadExample()
      await state().ensureSite()
      // coordinates typed and not looked up leave the site where it was, at the example's town
      state().setLocation(DEFAULT_LOCATION, 'typed')
      state().clearExample()
      expect(state().locationLabel).toBe(DEFAULT_LOCATION_LABEL)
      expect(state().site.status).toBe('idle')
      await state().ensureSite()
      expect(siteLocation()).toEqual(DEFAULT_LOCATION)
    })
  })

  it('asks for the town typed over that example and for no other', async () => {
    resolveSite.mockImplementation(async (location: LatLon) => answerFor(location))
    const northampton = {
      latitudeDeg: degreesLatitude(42.32),
      longitudeDeg: degreesLongitude(-72.63),
    }
    await withExample('low', async () => {
      await state().loadExample()
      await state().ensureSite()
      resolveSite.mockClear()
      await state().resolveSite(northampton, 'Northampton')
      expect(resolveSite).toHaveBeenCalledTimes(1)
      expect(siteLocation()).toEqual(northampton)
      expect(state().locationLabel).toBe('Northampton')
      expect(showingExample(state())).toBe(false)
      // noon, as the starting garden opens, on this town's clock, five hours behind UTC all year
      expect(state().timeUtcMillis).toBe(epochMillis(Date.UTC(2024, 6, 23, 17, 0)))
    })
  })

  /** On a slow connection the first check can start before the example has arrived */
  it("keeps the example's light when the starting garden's check lands after it", async () => {
    await withExample('temperate', async () => {
      await state().ensureSite()
      const checking = state().runFinal()
      await state().loadExample()
      const shipped = state().raster
      landBake(lightResult)
      await checking
      expect(state().raster).toBe(shipped)
    })
  })

  it('ends a light check at work for an example that was cleared', async () => {
    await withExample('temperate', async () => {
      await state().loadExample()
      await state().ensureSite()
      const checking = state().runFinal()
      state().clearExample()
      landBake(lightResult)
      await checking
      expect(state().raster.status).toBe('idle')
    })
  })

  /** Once it's edited the example no longer gives way whole, and its light is still its own town's */
  it('drops the light of an edited example when a new town is typed before its own lookup lands', async () => {
    const realFetch = globalThis.fetch
    globalThis.fetch = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      const name = url.slice(url.lastIndexOf('/') + 1)
      return new Response(readFileSync(join(process.cwd(), 'public', 'data', name)))
    }) as never
    try {
      await state().loadExample()
      const bed = state().plot?.beds[0]
      if (bed === undefined) throw new Error('no bed')
      state().upsertBed({ ...bed, label: 'Mine' })
      expect(showingExample(state())).toBe(false)
      expect(state().raster.status).toBe('ready')
      const northampton = {
        latitudeDeg: degreesLatitude(42.32),
        longitudeDeg: degreesLongitude(-72.63),
      }
      resolveSite.mockResolvedValue({
        site: siteFixture({ location: northampton }),
        weather: tmyFixture(),
        years: [],
      })
      await state().resolveSite(northampton, 'Northampton')
      expect(state().raster.status).toBe('idle')
      expect(state().bedLight).toEqual([])
    } finally {
      globalThis.fetch = realFetch
    }
  })

  /**
   * The example looks its own place up at startup, and `showingExample` knows the example by the
   * plot object's identity: a pH default that rebuilt the plot would take the banner off the
   * screen. The assets are the real ones on disk
   */
  it('keeps the plot exactly as shipped, pH included', async () => {
    const realFetch = globalThis.fetch
    globalThis.fetch = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      const name = url.slice(url.lastIndexOf('/') + 1)
      return new Response(readFileSync(join(process.cwd(), 'public', 'data', name)), {
        status: 200,
      })
    }) as never
    try {
      await state().loadExample()
      expect(showingExample(state())).toBe(true)
      const before = state().plot
      resolveSite.mockResolvedValue({
        site: siteFixture({ soil: { ...ACID_SOIL, phUnits: 7.2, sourceId: 'soilgrids' } }),
        weather: tmyFixture(),
        years: [],
      })
      await state().resolveSite(state().location, state().locationLabel)
      expect(state().site.status).toBe('ready')
      expect(state().plot).toBe(before)
      expect(showingExample(state())).toBe(true)
      // the checks are the store's, run over the shipped raster and rerun once the town resolves
      expect(state().compliance.length).toBeGreaterThan(0)
    } finally {
      globalThis.fetch = realFetch
    }
  })
})

/**
 * The starting array faces south, which is away from the sun south of the equator. A place that
 * resolves south of the equator turns an array still on a starting direction, and nothing somebody
 * pointed by hand. Without that turn, Melbourne on the coordinates path would bake the example's
 * south-facing rows and read a bed as sunny
 */
describe('which way the starting array faces', () => {
  const sydney = {
    latitudeDeg: degreesLatitude(-33.87),
    longitudeDeg: degreesLongitude(151.21),
  }
  const resolvesAt = (location: LatLon): void => {
    resolveSite.mockResolvedValue({
      site: siteFixture({ location }),
      weather: tmyFixture(),
      years: [],
    })
  }
  /** Which way the array at this place in the list faces, or null where it's not a fixed array */
  const facing = (index = 0): number | null => {
    const tracker = state().plot?.arrays[index]?.tracker
    return tracker !== undefined && tracker.mode === 'fixed' ? tracker.surfaceAzimuthDeg : null
  }

  it('turns the starting array to face the equator south of it', async () => {
    resolvesAt(sydney)
    expect(facing()).toBe(180)
    await state().resolveSite(sydney, 'Sydney')
    expect(facing()).toBe(0)
  })

  it('leaves an array somebody pointed by hand alone', async () => {
    const plot = state().plot
    if (plot === null) throw new Error('no plot')
    useAppStore.setState({
      plot: {
        ...plot,
        arrays: plot.arrays.map((array) => ({
          ...array,
          tracker: { ...array.tracker, surfaceAzimuthDeg: 135 as never },
        })),
      },
    })
    resolvesAt(sydney)
    await state().resolveSite(sydney, 'Sydney')
    expect(facing()).toBe(135)
  })

  it('changes nothing north of the equator', async () => {
    const before = state().plot
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    expect(facing()).toBe(180)
    expect(state().plot?.arrays).toBe(before?.arrays)
  })

  it.each([
    ['south of the equator, facing south', sydney, 180, 0],
    ['north of it, facing south', DEFAULT_LOCATION, 180, 180],
    ['north of it, facing north', DEFAULT_LOCATION, 0, 180],
  ])('turns an array added %s to face the equator', (_, location, handed, turned) => {
    state().setLocation(location, 'a place')
    state().upsertArray(
      makeArray(2, {
        tracker: { mode: 'fixed', tiltDeg: degrees(25), surfaceAzimuthDeg: degrees(handed) },
      }),
    )
    expect(facing(1)).toBe(turned)
  })

  it('keeps a facing typed by hand on an array already in the plot', async () => {
    resolvesAt(sydney)
    await state().resolveSite(sydney, 'Sydney')
    const array = state().plot?.arrays[0]
    if (array?.tracker.mode !== 'fixed') throw new Error('the plot has no fixed array')
    // the facing field writes the array back under its own id
    state().upsertArray({
      ...array,
      tracker: { ...array.tracker, surfaceAzimuthDeg: degrees(180) },
    })
    expect(facing()).toBe(180)
  })

  it('keeps the facing of an added array that is on no starting direction', () => {
    state().setLocation(sydney, 'Sydney')
    state().upsertArray(
      makeArray(2, {
        // rows running north to south, which a facing of 90 is square to
        geometry: { ...DEFAULT_ROW_GEOMETRY, rowAzimuthDeg: degrees(0) },
        tracker: { mode: 'fixed', tiltDeg: degrees(25), surfaceAzimuthDeg: degrees(90) },
      }),
    )
    expect(facing(1)).toBe(90)
  })
})

/**
 * Two lookups in flight at once: the boot lookup of the example's town and a search typed within
 * seconds of opening. If whichever finished last won, a quick visitor could get the example town's
 * ground under their own town's weather. The later lookup is the place on screen
 */
describe('a lookup that lands after a later one', () => {
  it('is dropped, and the later one stands', async () => {
    const sydney = {
      latitudeDeg: degreesLatitude(-33.87),
      longitudeDeg: degreesLongitude(151.21),
    }
    let finishFirst: (value: unknown) => void = () => undefined
    const first = new Promise((resolve) => {
      finishFirst = resolve
    })
    resolveSite.mockImplementationOnce(() => first)
    resolveSite.mockResolvedValueOnce({
      site: siteFixture({ location: sydney, label: 'Sydney' }),
      weather: tmyFixture(),
      years: [],
    })
    const slow = state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    await state().resolveSite(sydney, 'Sydney')
    const labelOf = (): string | null => {
      const site = state().site
      return site.status === 'ready' ? site.value.label : null
    }
    expect(labelOf()).toBe('Sydney')
    finishFirst({ site: siteFixture({ label: 'Amherst' }), weather: tmyFixture(), years: [] })
    await slow
    expect(labelOf()).toBe('Sydney')
    expect(state().location).toEqual(sydney)
  })

  /** A lookup out at the default place until `end` says how it ends, and every later one landing */
  const startupOut = (): { readonly end: (how: Promise<unknown>) => void } => {
    let end: (how: Promise<unknown>) => void = () => undefined
    resolveSite.mockImplementation((location: LatLon) =>
      Promise.resolve({ site: siteFixture({ location }), weather: tmyFixture(), years: [] }),
    )
    resolveSite.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          end = resolve
        }),
    )
    return { end: (how) => end(how) }
  }
  const denver = {
    latitudeDeg: degreesLatitude(39.74),
    longitudeDeg: degreesLongitude(-104.99),
  }

  /** The way a dropped lookup ends once its download is ended */
  it('puts no error of its own on the later one', async () => {
    const startup = startupOut()
    const slow = state().ensureSite()
    await state().resolveSite(denver, 'Denver')
    startup.end(Promise.reject(new Error('the page ended it')))
    await slow
    expect(state().site.status).toBe('ready')
    expect(state().locationLabel).toBe('Denver')
  })

  /** The weather record is megabytes, and a second press used to send for it from the start */
  it('is the same lookup when the same place is asked for again', async () => {
    const startup = startupOut()
    runDesignSuggestions.mockClear()
    const first = state().ensureSite()
    // coordinates typed in between give way to the place, as they do to any other lookup
    state().setLocation(denver, '39.7400, -104.9900')
    const picked = { ...DEFAULT_LOCATION }
    // what the assistant finds when the place it asked for is done
    const again = state()
      .resolveSite(picked, DEFAULT_LOCATION_LABEL)
      .then(() => state().site.status)
    // and the pick is the visitor's, which the writer tells by its object
    expect(state().location).toBe(picked)
    expect(state().locationLabel).toBe(DEFAULT_LOCATION_LABEL)
    const searching = state().suggestDesigns()
    startup.end(Promise.resolve({ site: siteFixture(), weather: tmyFixture(), years: [] }))
    await Promise.all([first, searching])
    expect(await again).toBe('ready')
    expect(resolveSite).toHaveBeenCalledTimes(1)
    const [, , signal] = resolveSite.mock.calls[0] as [LatLon, string, AbortSignal]
    expect(signal.aborted).toBe(false)
    expect(state().site.status).toBe('ready')
    expect(runDesignSuggestions).toHaveBeenCalledTimes(1)
  })

  it.each([
    ['under another name', DEFAULT_LOCATION, 'Home'],
    ['for another place of that name', denver, DEFAULT_LOCATION_LABEL],
  ])('is another lookup %s', async (_, location, label) => {
    const startup = startupOut()
    const first = state().ensureSite()
    await state().resolveSite(location, label)
    startup.end(Promise.reject(new Error('the page ended it')))
    await first
    expect(resolveSite).toHaveBeenCalledTimes(2)
    expect(state().site.status).toBe('ready')
    expect(state().location).toEqual(location)
    expect(state().locationLabel).toBe(label)
  })

  it('runs a search that waited on the first one for the place that lands', async () => {
    const startup = startupOut()
    let land: (value: unknown) => void = () => undefined
    resolveSite.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          land = resolve
        }),
    )
    runDesignSuggestions.mockClear()
    const searching = state().suggestDesigns()
    const later = state().resolveSite(denver, 'Denver')
    startup.end(Promise.reject(new Error('the page ended it')))
    // the first one is over by now, and the later one is still out
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(state().onboarding.designs.status).toBe('loading')
    land({ site: siteFixture({ location: denver }), weather: tmyFixture(), years: [] })
    await Promise.all([searching, later])
    const calls = runDesignSuggestions.mock.calls as unknown as [{ location: LatLon }][]
    expect(calls.map(([answers]) => answers.location)).toEqual([denver])
  })

  it.each([
    ['while one is out that then fails', true],
    ['after one has failed', false],
  ])('sends for nothing by itself where coordinates were typed %s', async (_, early) => {
    const typed = (): void => state().setLocation(denver, '39.7400, -104.9900')
    vi.useFakeTimers()
    try {
      const startup = startupOut()
      const first = state().ensureSite()
      if (early) typed()
      startup.end(Promise.reject(new Error('offline')))
      await first
      expect(state().site.status).toBe('error')
      expect(state().siteRetryAt === null).toBe(early)
      if (!early) typed()
      expect(state().siteRetryAt).toBeNull()
      await vi.advanceTimersByTimeAsync(60_000)
      expect(resolveSite).toHaveBeenCalledTimes(1)
      expect(state().location).toEqual(denver)
    } finally {
      vi.useRealTimers()
    }
  })
})

/**
 * The clock keeps the wall-clock hour it was reading when the place under it changes. Left at the
 * same UTC instant, a garden read at noon in New York would read 19:00 the moment Nairobi resolved
 * over it, which is how a scene that opened in daylight opens in the dark for a visitor east of
 * whichever place was there first
 */
describe('the clock across a change of place', () => {
  it('keeps the same wall-clock reading at the new place', async () => {
    resolveSite.mockResolvedValueOnce({
      site: siteFixture({ timezone: 'America/New_York', utcOffsetHours: -4 }),
      weather: tmyFixture(),
      years: [],
    })
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    expect(state().timeUtcMillis).toBe(epochMillis(Date.UTC(2024, 6, 23, 16, 0)))

    const nairobi = { latitudeDeg: degreesLatitude(-1.29), longitudeDeg: degreesLongitude(36.82) }
    resolveSite.mockResolvedValueOnce({
      site: siteFixture({ location: nairobi, timezone: 'Africa/Nairobi', utcOffsetHours: 3 }),
      weather: tmyFixture(),
      years: [],
    })
    await state().resolveSite(nairobi, 'Nairobi')
    /*
      Nairobi is at -1.29, south of the equator by the rule `growingWindowFor` mirrors crop
      windows on, so the move also carries the date six months, from July 23 to January 23 (see
      `describe('a place across the equator opens the scene in its own season')` below). Nairobi
      keeps the same offset all year, so the hour this test was already asserting, 9 o'clock, is
      untouched by the date moving under it
    */
    expect(state().timeUtcMillis).toBe(epochMillis(Date.UTC(2024, 0, 23, 9, 0)))
  })

  // a town typed before the first lookup has landed: the clock stands at noon in Amherst, where
  // the page starts, and stays at noon in Nairobi
  it("reads the starting town's hours when no place has resolved yet", async () => {
    const nairobi = { latitudeDeg: degreesLatitude(-1.29), longitudeDeg: degreesLongitude(36.82) }
    resolveSite.mockResolvedValueOnce({
      site: siteFixture({ location: nairobi, timezone: 'Africa/Nairobi', utcOffsetHours: 3 }),
      weather: tmyFixture(),
      years: [],
    })
    await state().resolveSite(nairobi, 'Nairobi')
    // Amherst (DEFAULT_LOCATION) is north and Nairobi is south, so this move also carries the
    // date to January 23, exactly as the two-step move above does
    expect(state().timeUtcMillis).toBe(epochMillis(Date.UTC(2024, 0, 23, 9, 0)))
  })

  /**
   * The page names a town from the moment it's asked for, and only its landing sets the clock. A
   * clock read by the town on the page would open Sydney at 2 in the night, in winter
   */
  it.each([
    ['whose first lookup failed', 'fails'],
    ['asked for while another was out', 'is dropped'],
    ['whose coordinates were typed ahead of the lookup', 'is typed'],
  ])('opens a town %s at noon, as it does when it lands at once', async (_, way) => {
    const at = { latitudeDeg: degreesLatitude(-33.87), longitudeDeg: degreesLongitude(151.21) }
    if (way === 'fails') {
      resolveSite.mockRejectedValueOnce(new Error('offline'))
      await state().resolveSite(at, 'Sydney')
    }
    if (way === 'is dropped') {
      resolveSite.mockReturnValueOnce(new Promise(() => undefined))
      const denver = { latitudeDeg: degreesLatitude(39.74), longitudeDeg: degreesLongitude(-105) }
      void state().resolveSite(denver, 'Denver')
    }
    if (way === 'is typed') state().setLocation(at, 'Sydney')
    resolveSite.mockResolvedValueOnce({
      site: siteFixture({ location: at, timezone: 'Australia/Sydney', utcOffsetHours: 10 }),
      weather: tmyFixture(),
      years: [],
    })
    await state().resolveSite(at, 'Sydney')
    // noon on January 23, with Sydney 11 hours ahead of UTC in its summer
    expect(state().timeUtcMillis).toBe(epochMillis(Date.UTC(2024, 0, 23, 1, 0)))
  })

  it('keeps an hour set by hand while the place was out', async () => {
    const at = { latitudeDeg: degreesLatitude(-33.87), longitudeDeg: degreesLongitude(151.21) }
    resolveSite.mockRejectedValueOnce(new Error('offline'))
    await state().resolveSite(at, 'Sydney')
    const set = epochMillis(Date.UTC(2024, 6, 24, 2, 0))
    state().setTime(set)
    resolveSite.mockResolvedValueOnce({
      site: siteFixture({ location: at, timezone: 'Australia/Sydney', utcOffsetHours: 10 }),
      weather: tmyFixture(),
      years: [],
    })
    await state().resolveSite(at, 'Sydney')
    expect(state().timeUtcMillis).toBe(set)
  })
})

/**
 * A place across the equator from the last one opens the scene in its own summer. DEFAULT_TIME is
 * July 23, midwinter south of the equator, and the scene draws every planting at its growth stage
 * for the date, so a garden resolving there would otherwise open bare
 */
describe('a place across the equator opens the scene in its own season', () => {
  const christchurch = {
    latitudeDeg: degreesLatitude(-43.53),
    longitudeDeg: degreesLongitude(172.64),
  }
  const sydney = { latitudeDeg: degreesLatitude(-33.87), longitudeDeg: degreesLongitude(151.21) }

  it('moves July 23 to January 23 crossing from New York to Christchurch, and keeps the hour', async () => {
    resolveSite.mockResolvedValueOnce({
      site: siteFixture({ timezone: 'America/New_York', utcOffsetHours: -4 }),
      weather: tmyFixture(),
      years: [],
    })
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    expect(state().timeUtcMillis).toBe(epochMillis(Date.UTC(2024, 6, 23, 16, 0)))

    resolveSite.mockResolvedValueOnce({
      site: siteFixture({
        location: christchurch,
        timezone: 'Pacific/Auckland',
        utcOffsetHours: 12,
      }),
      weather: tmyFixture(),
      years: [],
    })
    await state().resolveSite(christchurch, 'Christchurch')
    /*
      New York was reading local noon (16:00 UTC, -4 in July), and Christchurch is 13 hours ahead
      in January (NZDT): noon on the 23rd there is 23:00 UTC on the 22nd, since 22:00 + 13:00
      rolls into the next day. The zone's own clock still reads noon on the 23rd, which is the
      hour and the date this test is about. The UTC calendar day is simply a different way of
      naming the same instant
    */
    expect(state().timeUtcMillis).toBe(epochMillis(Date.UTC(2024, 0, 22, 23, 0)))
  })

  it("doesn't move the date again between two places on the same side of the equator", async () => {
    resolveSite.mockResolvedValueOnce({
      site: siteFixture({
        location: christchurch,
        timezone: 'Pacific/Auckland',
        utcOffsetHours: 12,
      }),
      weather: tmyFixture(),
      years: [],
    })
    await state().resolveSite(christchurch, 'Christchurch')
    expect(state().timeUtcMillis).toBe(epochMillis(Date.UTC(2024, 0, 22, 23, 0)))

    resolveSite.mockResolvedValueOnce({
      site: siteFixture({ location: sydney, timezone: 'Australia/Sydney', utcOffsetHours: 10 }),
      weather: tmyFixture(),
      years: [],
    })
    await state().resolveSite(sydney, 'Sydney')
    // Christchurch and Sydney are both south, so only the wall-clock hour carries across the
    // move, exactly as it does between two places on the same side of the equator. The date
    // stays in January
    expect(state().timeUtcMillis).toBe(epochMillis(Date.UTC(2024, 0, 23, 1, 0)))
  })

  /** The starting town's own lookup, and the example's of its own, move nothing, the date included */
  it("doesn't move the date for a lookup of the place the clock already reads", async () => {
    await state().resolveSite(DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL)
    expect(state().timeUtcMillis).toBe(DEFAULT_TIME)
  })

  /**
   * `sixMonthsOn` moves the day of the month across, and a day the target month is too short for
   * clamps to that month's own last day, so it stays in that month: August 31 lands on
   * February 29. Nairobi keeps the same offset all year, so
   * the hour this test already knows how to read is a plain check that only the date moved
   */
  it('clamps the day where the target month is shorter, landing on February 29', async () => {
    const nairobi = { latitudeDeg: degreesLatitude(-1.29), longitudeDeg: degreesLongitude(36.82) }
    useAppStore.setState({ timeUtcMillis: epochMillis(Date.UTC(2024, 7, 31, 17, 0)) })
    resolveSite.mockResolvedValueOnce({
      site: siteFixture({ location: nairobi, timezone: 'Africa/Nairobi', utcOffsetHours: 3 }),
      weather: tmyFixture(),
      years: [],
    })
    await state().resolveSite(nairobi, 'Nairobi')
    expect(state().timeUtcMillis).toBe(epochMillis(Date.UTC(2024, 1, 29, 10, 0)))
  })
})
