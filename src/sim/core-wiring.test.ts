import { existsSync, readFileSync } from 'node:fs'
import { afterEach, describe, expect, it } from 'bun:test'
// biome-ignore lint/style/noRestrictedImports: the tables wait is proved with the app's own tables loader, which sits upstream in data
import { loadStaticTables } from '../data/static-tables'
// biome-ignore lint/style/noRestrictedImports: the water seam is proved by calling the app's own runWaterBalance, which sits upstream in data
import { runWaterBalance } from '../data/water'
// biome-ignore lint/style/noRestrictedImports: the plan seam is proved by calling the app's own planBed and autoRecommend, which sit upstream in recommend
import { autoRecommend, planBed } from '../recommend/auto'
// biome-ignore lint/style/noRestrictedImports: the ranking seam is proved by calling the app's own pipeline, which sits upstream in recommend
import { runRecommendationPipeline } from '../recommend/pipeline'
// biome-ignore lint/style/noRestrictedImports: the plan and season fixtures are the app's own, which sit upstream in recommend
import * as fixtures from '../recommend/testkit'
// biome-ignore lint/style/noRestrictedImports: the crop science seam is proved by calling the app's own estimateYield, which sits upstream in recommend
import { estimateYield } from '../recommend/yield'
import { standingOf } from '../simulation/score'
import { simulateSeason } from '../simulation/season'
import { typicalYear } from '../simulation/year'
import { bedId, cropId } from '../types/ids'
import type { EpochMillis, Fraction, Meters, Millibars, Celsius } from '../types/units'
import type { DegreesLatitude, DegreesLongitude } from '../types/units'
import type { SolarPositionSeries, TmySeries } from '../types/weather'
import {
  agroCore,
  installAgroCore,
  installPhysicsCore,
  physicsCore,
  physicsImplementation,
  requireAgroCore,
  requirePhysicsCore,
} from './core'
import { decompose } from './decomposition'
import { rustLaubCurve, rustPlanBed, weatherYearOf } from './rust-agro'
import { type AgroCore, rustCore, type RustCore } from './rust-core'
import {
  awaitAgroCore,
  ensureAgroCore,
  ensurePhysicsCore,
  forgetAgroCore,
  forgetGameCore,
  forgetRustCore,
  loadAgroCore,
  loadGameCore,
  loadRustCore,
  requireMatchingBuild,
  rustCoreEnabled,
  WASM_ABI_VERSION,
} from './rust-core-load'
import { solarPositionSeries, type SpaObserver } from './solar'

/**
 * That the seams are wired, which is a different claim from the one `rust-parity.test.ts` makes.
 *
 * The crate's own tests prove the Rust computes the right numbers. This one proves the application
 * actually reaches the Rust when it's installed, and refuses when it isn't. A perfect port routed
 * to nowhere would pass every one of those tests.
 *
 * The trap this is written around is that a comparison of two runs is vacuous if the core silently
 * failed to install: both sides would be the TypeScript and the assertion would hold for the wrong
 * reason. So each seam is also driven with a core that deliberately answers WRONG, and the wiring
 * is proved by the answer changing. There are two cores in two files, the physics and the crop
 * science, so each has its own wrong core, and each seam is shown to read its own core and never
 * the other's
 */
const WASM = 'target/wasm32-unknown-unknown/release/agv_web.wasm'
const AGRO_WASM = 'target/wasm32-unknown-unknown/release/agv_agro_web.wasm'
const GAME_WASM = 'target/wasm32-unknown-unknown/release/agv_game_web.wasm'
const HAVE_WASM = existsSync(WASM)
const HAVE_AGRO_WASM = existsSync(AGRO_WASM)
const HAVE_GAME_WASM = existsSync(GAME_WASM)
const WASM_REQUIRED = process.env.REQUIRE_RUST_CORE === '1'

const load = async (): Promise<RustCore> => {
  const module = await WebAssembly.compile(readFileSync(WASM))
  return rustCore(await WebAssembly.instantiate(module, {}))
}

const exportsOf = (path: string): readonly string[] =>
  WebAssembly.Module.exports(new WebAssembly.Module(readFileSync(path))).map((entry) => entry.name)

const OBSERVER: SpaObserver = {
  location: { latitudeDeg: 42.3736 as DegreesLatitude, longitudeDeg: -72.5199 as DegreesLongitude },
  elevationM: 90 as Meters,
  pressureMb: 1002 as Millibars,
  temperatureC: 9 as Celsius,
}

const HOURS = 240
const UTC_MILLIS = Float64Array.from({ length: HOURS }, (_unused, index) =>
  Date.UTC(2024, 5, 1, index),
)

const weatherFor = (position: SolarPositionSeries): TmySeries => {
  const ghiWM2 = new Float32Array(HOURS)
  for (let index = 0; index < HOURS; index += 1) {
    const cosz = Math.max(
      0,
      Math.cos(((90 - (position.apparentElevationDeg[index] ?? 0)) * Math.PI) / 180),
    )
    ghiWM2[index] = cosz > 0 ? 1098 * cosz * Math.exp(-0.059 / cosz) * 0.72 : 0
  }
  return {
    source: 'user-upload',
    decomposition: 'passthrough',
    utcOffsetHours: -5,
    startUtcMillis: 0 as EpochMillis,
    utcMillis: UTC_MILLIS,
    irradianceOffsetMs: 0,
    ghiWM2,
    dniWM2: new Float32Array(HOURS),
    dhiWM2: new Float32Array(HOURS),
    dryBulbC: new Float32Array(HOURS),
    dewPointC: new Float32Array(HOURS),
    windSpeedMS: new Float32Array(HOURS),
    pressureMb: new Float32Array(HOURS).fill(1013),
    provenance: {
      datasetLabel: 'wiring fixture',
      yearsCovered: [2024],
      license: 'CC0',
      attribution: 'synthetic',
      retrievedUtcMillis: 0 as EpochMillis,
      isTypicalMeteorologicalYear: false,
    },
  }
}

/**
 * A yield estimate in the shape the core writes, with a band the real core doesn't give the
 * request below
 */
const WRONG_ESTIMATE = {
  cropId: 'kale',
  bedId: 'bed-1',
  laubGroup: 'leafy-vegetables',
  seasonCumulativeRsr: 0.2,
  relativeYield: {
    interval: { lower: 0.42, upper: 0.58 },
    confidence: 0.95,
    intervalKind: 'confidence',
    dominantSource: 'crop-response',
    contributions: [],
  },
  absoluteYieldKgPerM2Season: null,
  waterLimited: false,
  caveats: [],
}

/** A season's balance in the shape the core writes, with 42 stress days where the run has 30 days */
const WRONG_BALANCE = {
  cropEtMm: 4242,
  actualEtMm: 4141,
  deficitMm: 101,
  deficitFraction: 0.0238,
  rainfallMm: 0,
  irrigationMm: 0,
  stressDays: 42,
}

/** A crop's place in a plan, in the shape the core writes, for a crop the catalog doesn't hold */
const wrongPlan = (cropId: string, score: number) => ({
  recommendation: {
    cropId,
    cultivarId: null,
    bedId: 'bed-1',
    supportingRules: [],
    requiresManagement: [],
    outcome: { verdict: 'excluded', limiting: null },
  },
  calendar: { cropId, bedId: 'bed-1' },
  limiting: null,
  score,
})

/** A bed's plan whose order no real ranking gives: two crops the catalog doesn't hold, worst first */
const WRONG_PLAN = {
  bedId: 'bed-1',
  ranked: [wrongPlan('wrong-second', -1), wrongPlan('wrong-first', 0.9)],
  calendar: { bedId: 'bed-1', entries: [] },
}

/** A season whose one planting was lost to frost at a 0.42 harvest share, which nothing could reach */
const WRONG_SEASON = {
  report: {
    season: 1,
    outcomes: [{ bedId: 'bed-1', plantingId: 'wrong', cropId: 'wrong', kind: 'frosted' }],
    harvestIndex: 0.42,
    energyKwh: null,
    energyShare: null,
    advice: { id: 'frosted', text: 'wrong advice', bedId: null },
  },
  records: [],
  tried: [],
}

/** A standing with a verdict no real season writes */
const WRONG_STANDING = {
  seasons: 42,
  food: 0.42,
  energy: null,
  ler: null,
  foodFloorHeld: false,
  complete: true,
  verdict: 'a verdict only the wrong core writes',
}

const WRONG_ANSWERS: Readonly<Record<string, unknown>> = {
  estimate_yield: WRONG_ESTIMATE,
  run_water_balance: WRONG_BALANCE,
  plan_bed: WRONG_PLAN,
  auto_recommend: { frostPercentile: 20, beds: [WRONG_PLAN] },
  run_recommendation_pipeline: [
    { bedId: 'bed-1', ranked: WRONG_PLAN.ranked.map((plan) => plan.recommendation) },
  ],
  simulate_season: WRONG_SEASON,
  standing_of: WRONG_STANDING,
}

/** A physics core that answers, and answers wrongly, so a live seam can't help but show it */
const WRONG_CORE = {
  spaSeriesFlat: (utcMillis: ArrayLike<number>) => new Float64Array(utcMillis.length * 9).fill(7),
  decomposeSeries: (series: { ghiWM2: ArrayLike<number> }) => ({
    ghiWM2: new Float32Array(series.ghiWM2.length).fill(11),
    dniWM2: new Float32Array(series.ghiWM2.length).fill(22),
    dhiWM2: new Float32Array(series.ghiWM2.length).fill(33),
  }),
} as unknown as RustCore

/** The crop-science core's twin of `WRONG_CORE` */
const WRONG_AGRO_CORE: AgroCore = {
  callJson: (name: string) =>
    JSON.stringify(
      name in WRONG_ANSWERS
        ? { ok: WRONG_ANSWERS[name] }
        : {
            err: `this core answers ${Object.keys(WRONG_ANSWERS).join(', ')} only, and was asked ${name}`,
          },
    ),
}

/**
 * The cores `test/setup.ts` installed, put back after any test that swaps them.
 *
 * Null means no physics or no crop science at all, so a test that left either null would take
 * every test after it down with it
 */
const INSTALLED = physicsCore()
const INSTALLED_AGRO = agroCore()

afterEach(() => {
  installPhysicsCore(INSTALLED)
  installAgroCore(INSTALLED_AGRO)
})

describe('the physics core seam', () => {
  it('refuses when nothing is installed', () => {
    installPhysicsCore(null)
    expect(physicsImplementation()).toBe('typescript')
    // the message names both recoverable causes, because neither is obvious from a stack trace
    expect(() => requirePhysicsCore()).toThrow(/bun run rust:wasm/)
    expect(() => requirePhysicsCore()).toThrow(/ensurePhysicsCore/)
    // and the refusal reaches the physics
    expect(() => solarPositionSeries(UTC_MILLIS, OBSERVER, 'nrel-spa')).toThrow(
      /physics core isn't loaded/,
    )
  })

  it("reads the flag as on unless it's exactly `off`", () => {
    // the default is on now: the TypeScript implementations are gone, so an absent variable has
    // to mean the physics runs, and only a deliberate `off` may stop it
    expect(rustCoreEnabled({})).toBe(true)
    expect(rustCoreEnabled({ VITE_RUST_CORE: 'on' })).toBe(true)
    expect(rustCoreEnabled({ VITE_RUST_CORE: 'off' })).toBe(false)
    // a typo must not silently disable the physics, which is why this isn't falsiness
    expect(rustCoreEnabled({ VITE_RUST_CORE: '0' })).toBe(true)
  })

  it('routes solarPositionSeries through the installed core', () => {
    const real = solarPositionSeries(UTC_MILLIS, OBSERVER, 'nrel-spa')
    installPhysicsCore(WRONG_CORE)
    expect(physicsImplementation()).toBe('rust')
    const wrong = solarPositionSeries(UTC_MILLIS, OBSERVER, 'nrel-spa')
    // the seam is live: swapping the core swaps the answer
    expect(wrong.geometricElevationDeg[0]).toBe(7)
    expect(wrong.geometricElevationDeg[0]).not.toBe(real.geometricElevationDeg[0])
  })

  /**
   * Michalsky is kept as an independent cross-check on the SPA and is deliberately not ported, so
   * asking for it has to keep running the TypeScript however the seam is set. If this ever fails,
   * the check and the thing it checks have become the same code and neither means anything
   */
  it('leaves the Michalsky cross-check on the TypeScript', () => {
    const before = solarPositionSeries(UTC_MILLIS, OBSERVER, 'michalsky')
    installPhysicsCore(WRONG_CORE)
    const after = solarPositionSeries(UTC_MILLIS, OBSERVER, 'michalsky')
    expect(after.geometricElevationDeg[0]).toBe(before.geometricElevationDeg[0])
    expect(after.geometricElevationDeg[0]).not.toBe(7)
  })

  it('routes decompose through an installed core', () => {
    const position = solarPositionSeries(UTC_MILLIS, OBSERVER, 'nrel-spa')
    const weather = weatherFor(position)
    installPhysicsCore(WRONG_CORE)
    const wrong = decompose(weather, position, 'dirint')
    expect(wrong.dniWM2[0]).toBe(22)
    expect(wrong.dhiWM2[0]).toBe(33)
    // and the model is still recorded on the series, which is a field the Rust never sees
    expect(wrong.decomposition).toBe('dirint')
  })

  it.skipIf(!WASM_REQUIRED)('is built, where CI said it would be', () => {
    expect(HAVE_WASM, `${WASM} is missing; run \`bun run rust:wasm\``).toBe(true)
    expect(HAVE_AGRO_WASM, `${AGRO_WASM} is missing; run \`bun run rust:wasm\``).toBe(true)
  })

  /**
   * The first paint waits on the physics file and nothing else, so the crop science's JSON
   * boundary has to be in the other file and only there. A build that put `agv_call` back in the
   * physics would pass every seam test above and send the first paint the crop science again
   */
  it.skipIf(!HAVE_WASM || !HAVE_AGRO_WASM)('ships each core in its own file', () => {
    const physics = exportsOf(WASM)
    const agro = exportsOf(AGRO_WASM)
    expect(physics).toContain('agv_spa_series')
    expect(physics).toContain('agv_beam_visibility')
    expect(physics.filter((name) => /_u8$|^agv_call$/.test(name))).toEqual([])
    expect(agro.filter((name) => name.startsWith('agv_')).sort()).toEqual([
      'agv_abi_version',
      'agv_alloc_u8',
      'agv_call',
      'agv_free_u8',
    ])
  })

  /**
   * `decompose` hands the Rust's output arrays straight into `cloneSeries`, and wasm linear memory
   * is reused by the next allocation. Those arrays must be copies. If any of them turned out to be
   * a view of the source, a second call would silently rewrite the first call's answer
   */
  it.skipIf(!HAVE_WASM)("doesn't hand back a view of linear memory", async () => {
    const core = await load()
    installPhysicsCore(core)
    const position = solarPositionSeries(UTC_MILLIS, OBSERVER, 'nrel-spa')
    const weather = weatherFor(position)
    const first = decompose(weather, position, 'dirint')
    const snapshot = Array.from(first.dniWM2)
    decompose(weather, position, 'erbs')
    core.spaSeriesFlat(UTC_MILLIS, {
      latitudeDeg: 0,
      longitudeDeg: 0,
      elevationM: 0,
      pressureMb: 1013,
      temperatureC: 20,
    })
    expect(Array.from(first.dniWM2)).toEqual(snapshot)
  })
})

/** `estimateYield`'s arguments for one bed of kale, for the band the cases below compare */
const KALE_ESTIMATE = [
  cropId('kale'),
  bedId('bed-1'),
  rustLaubCurve('leafy-vegetables', null),
  0.2 as Fraction,
  0 as Fraction,
  false,
  [],
] as const

/**
 * The crop science crosses as JSON through the crop-science core's `callJson`. A body in
 * `src/recommend/yield.ts` or `src/data/water.ts` that still did its own arithmetic would never ask
 * the wrong core, and this would fail. So would a wrapper still reading the physics core
 */
describe('the crop science seam', () => {
  it('refuses when no crop-science core is installed, and names the load to wait for', () => {
    installAgroCore(null)
    expect(() => requireAgroCore()).toThrow(/bun run rust:wasm/)
    expect(() => requireAgroCore()).toThrow(/ensureAgroCore/)
    // and the refusal reaches the crop science, with the physics still standing
    expect(() => estimateYield(...KALE_ESTIMATE)).toThrow(/crop science core isn't loaded/)
    expect(physicsImplementation()).toBe('rust')
    expect(
      solarPositionSeries(UTC_MILLIS, OBSERVER, 'nrel-spa').geometricElevationDeg[12],
    ).toBeGreaterThan(0)
  })

  it('routes estimateYield through the installed crop-science core', () => {
    const real = estimateYield(...KALE_ESTIMATE)
    installAgroCore(WRONG_AGRO_CORE)
    const wrong = estimateYield(...KALE_ESTIMATE)
    // the seam is live: swapping the core swaps the band
    expect(wrong.relativeYield.interval.lower).toBe(0.42)
    expect(wrong.relativeYield.interval.lower).not.toBe(real.relativeYield.interval.lower)
    // and with the real core back, the real figure is back, so nothing kept the wrong one
    installAgroCore(INSTALLED_AGRO)
    expect(estimateYield(...KALE_ESTIMATE)).toEqual(real)
  })

  /**
   * The two seams are two slots. A wrong physics core leaves the band alone and a wrong
   * crop-science core leaves the sun alone, so neither reads the other's core by mistake
   */
  it('keeps each seam on its own core', () => {
    const band = estimateYield(...KALE_ESTIMATE)
    const sun = solarPositionSeries(UTC_MILLIS, OBSERVER, 'nrel-spa')
    installPhysicsCore(WRONG_CORE)
    expect(estimateYield(...KALE_ESTIMATE)).toEqual(band)
    installPhysicsCore(INSTALLED)
    installAgroCore(WRONG_AGRO_CORE)
    expect(solarPositionSeries(UTC_MILLIS, OBSERVER, 'nrel-spa').geometricElevationDeg).toEqual(
      sun.geometricElevationDeg,
    )
  })

  it('routes runWaterBalance through the installed crop-science core', () => {
    const days = Array.from({ length: 30 }, (_unused, day) => ({
      et0Mm: 4 + (day % 5),
      rainfallMm: day % 7 === 0 ? 12 : 0,
      irrigationMm: 0,
      kcb: 0.9,
      canopyCoverFraction: 0.7,
    }))
    const options = {
      totalAvailableWaterMm: 80,
      depletionFraction: 0.5,
      totalEvaporableMm: 20,
      readilyEvaporableMm: 8,
      autoIrrigate: false,
    }
    const real = runWaterBalance(days, options)
    installAgroCore(WRONG_AGRO_CORE)
    const wrong = runWaterBalance(days, options)
    // the seam is live: swapping the core swaps the balance, down to stress days no 30-day run has
    expect(wrong).toEqual(WRONG_BALANCE)
    expect(wrong.stressDays).not.toBe(real.stressDays)
    // and with the real core back, the real balance is back, so nothing kept the wrong one
    installAgroCore(INSTALLED_AGRO)
    expect(runWaterBalance(days, options)).toEqual(real)
  })
})

/** One bed of the testkit's plot under a tenth of shade, planned four ways below */
const PLAN_SITE = fixtures.siteFixture()
const PLAN_PLOT = fixtures.plotFixture([fixtures.bedFixture('bed-1')])
const PLAN_LIGHT = fixtures.bedLightFixture('bed-1', 0.1)

const cropOrder = (ranked: readonly { readonly recommendation: { readonly cropId: string } }[]) =>
  ranked.map((plan) => plan.recommendation.cropId)

/**
 * The plan, the season and the standing cross as JSON through the crop-science core's `callJson`,
 * each by its own call. A body in `src/recommend` or `src/simulation` that still ranked, ran or
 * judged in TypeScript would never ask the wrong core, so each answer here would hold, and this
 * would fail
 */
describe('the plan, the season and the standing seams', () => {
  it('sends the Rust a year with the closure its series names', () => {
    const series = fixtures.tmyFixture()
    expect('closureComponent' in weatherYearOf(series)).toBe(false)
    expect(weatherYearOf({ ...series, closureComponent: 'beam' }).closureComponent).toBe('beam')
  })

  it("routes the finder's bed, the garden and the design search's ranking through the installed core", () => {
    const input = { site: PLAN_SITE, plot: PLAN_PLOT, frostPercentile: 20 as const }
    const real = planBed(input, PLAN_LIGHT)
    const garden = autoRecommend({ ...input, bedLight: [PLAN_LIGHT] })
    const sets = runRecommendationPipeline({
      ...input,
      bedLight: [PLAN_LIGHT],
      preferredCropIds: [],
    })
    expect(real.ranked.length).toBeGreaterThan(2)
    installAgroCore(WRONG_AGRO_CORE)
    // the seam is live: swapping the core swaps the order, to one no real ranking gives
    expect(cropOrder(planBed(input, PLAN_LIGHT).ranked)).toEqual(['wrong-second', 'wrong-first'])
    expect(
      cropOrder(autoRecommend({ ...input, bedLight: [PLAN_LIGHT] }).beds[0]?.ranked ?? []),
    ).toEqual(['wrong-second', 'wrong-first'])
    expect(
      runRecommendationPipeline({
        ...input,
        bedLight: [PLAN_LIGHT],
        preferredCropIds: [],
      })[0]?.ranked.map((entry) => entry.cropId),
    ).toEqual(['wrong-second', 'wrong-first'])
    // and with the real core back, the real order is back, so nothing kept the wrong one
    installAgroCore(INSTALLED_AGRO)
    expect(cropOrder(planBed(input, PLAN_LIGHT).ranked)).toEqual(cropOrder(real.ranked))
    expect(cropOrder(garden.beds[0]?.ranked ?? [])).toEqual(cropOrder(real.ranked))
    expect(sets[0]?.ranked.length).toBe(real.ranked.length)
  })

  it("routes a season and the garden's standing through the installed core", () => {
    const year = typicalYear(PLAN_SITE, fixtures.tmyFixture())
    const plot = fixtures.plotFixture([
      fixtures.bedFixture('bed-1', {
        plantings: [
          {
            id: 'planting-1',
            bedId: 'bed-1',
            cropId: 'kale',
            cultivarId: null,
            role: 'target-crop',
            tier: 'herb-ground',
            sowDay: 100,
            harvestStartDay: 160,
            harvestEndDay: 200,
            plantCount: 6,
          },
        ] as never,
      }),
    ])
    const input = {
      site: PLAN_SITE,
      year,
      plot,
      bedLight: [PLAN_LIGHT],
      history: [],
      season: 1,
      seed: 1,
      frostPercentile: 20 as const,
      retailPrice: null,
      economyInputs: { perKwh: null, currency: 'USD', installedCost: null },
    }
    const real = simulateSeason(input)
    const standing = standingOf([real.report])
    expect(real.report.outcomes.length).toBe(1)
    installAgroCore(WRONG_AGRO_CORE)
    // the seam is live: the season's one planting comes back frosted at a share it can't reach
    const wrong = simulateSeason(input)
    expect(wrong.report.outcomes[0]?.kind).toBe('frosted')
    expect(wrong.report.harvestIndex).toBe(0.42)
    expect(wrong.report.harvestIndex).not.toBe(real.report.harvestIndex)
    // and the standing's verdict is the wrong core's, kept answers or not
    expect(standingOf([real.report]).verdict).toBe(WRONG_STANDING.verdict)
    expect(standing.verdict).not.toBe(WRONG_STANDING.verdict)
    // with the real core back, the real season and standing are back
    installAgroCore(INSTALLED_AGRO)
    expect(simulateSeason(input)).toEqual(real)
    expect(standingOf([real.report]).verdict).toBe(standing.verdict)
  })
})

/**
 * The loader, which is the only part of this that talks to the network.
 *
 * Every case here is a way the wasm can fail to arrive, and every one of them has to end with the
 * loader resolving to null. A physics core that can't be fetched isn't an error condition here.
 * It's the ordinary state of every build that hasn't run `bun run rust:wasm`
 */
describe('loading the compiled core', () => {
  const withFetch = async (
    stub: typeof globalThis.fetch,
    run: () => Promise<void>,
  ): Promise<void> => {
    const original = globalThis.fetch
    globalThis.fetch = stub
    try {
      await run()
    } finally {
      globalThis.fetch = original
      forgetRustCore()
      installPhysicsCore(null)
    }
  }

  afterEach(forgetRustCore)

  it("doesn't reach the network at all when the flag says off", async () => {
    let called = 0
    await withFetch(
      (async () => {
        called += 1
        return new Response(null, { status: 404 })
      }) as unknown as typeof globalThis.fetch,
      async () => {
        expect(await loadRustCore({ VITE_RUST_CORE: 'off' })).toBeNull()
        // not merely null: a 404 here would write a console error on every page load, and several
        // e2e specs assert there are none
        expect(called).toBe(0)
      },
    )
  })

  it("resolves to null when the file isn't there", async () => {
    await withFetch(
      (async () => new Response(null, { status: 404 })) as unknown as typeof globalThis.fetch,
      async () => {
        expect(await loadRustCore({ VITE_RUST_CORE: 'on' })).toBeNull()
      },
    )
  })

  it("resolves to null when the bytes aren't a module", async () => {
    await withFetch(
      (async () =>
        new Response(new Uint8Array([1, 2, 3, 4]))) as unknown as typeof globalThis.fetch,
      async () => {
        expect(await loadRustCore({ VITE_RUST_CORE: 'on' })).toBeNull()
      },
    )
  })

  /**
   * `ensurePhysicsCore` installs only on success, which is what stops a failed fetch from replacing
   * a working core with nothing. That matters, because null means no physics at all
   */
  it('leaves an already-installed core alone when a later fetch fails', async () => {
    await withFetch(
      (async () => {
        throw new Error('offline')
      }) as unknown as typeof globalThis.fetch,
      async () => {
        const before = physicsCore()
        await ensurePhysicsCore({ VITE_RUST_CORE: 'on' })
        expect(physicsCore()).toBe(before)
      },
    )
  })

  it.skipIf(!HAVE_WASM)('installs a working core from real bytes, once', async () => {
    let fetched = 0
    await withFetch(
      (async () => {
        fetched += 1
        return new Response(readFileSync(WASM))
      }) as unknown as typeof globalThis.fetch,
      async () => {
        await ensurePhysicsCore({ VITE_RUST_CORE: 'on' })
        expect(physicsImplementation()).toBe('rust')
        const position = solarPositionSeries(UTC_MILLIS, OBSERVER, 'nrel-spa')
        expect(position.geometricElevationDeg[12]).toBeGreaterThan(0)
        // a worker runs many simulations and must instantiate for none of them but the first
        await ensurePhysicsCore({ VITE_RUST_CORE: 'on' })
        expect(fetched).toBe(1)
      },
    )
  })
})

/**
 * A page loaded before a deploy can fetch a core built after it, since the files keep their names
 * and the bundle does not. Each core reports a version, and the loader refuses one that isn't the
 * page's with a sentence that says to reload
 */
describe("refusing a core from another build than the page's", () => {
  /** A module with one export, `agv_abi_version`, answering `version`, or with no export where it is null */
  const moduleReporting = (version: number | null): Uint8Array<ArrayBuffer> => {
    const header = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]
    if (version === null) return new Uint8Array(header)
    const name = [...'agv_abi_version'].map((letter) => letter.charCodeAt(0))
    return new Uint8Array([
      ...header,
      // the type: no parameters, one i32
      ...[0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7f],
      // one function of that type
      ...[0x03, 0x02, 0x01, 0x00],
      // exported under its name
      ...[0x07, name.length + 4, 0x01, name.length, ...name, 0x00, 0x00],
      // and returning the constant
      ...[0x0a, 0x06, 0x01, 0x04, 0x00, 0x41, version, 0x0b],
    ])
  }

  const served = (bytes: Uint8Array<ArrayBuffer>): typeof globalThis.fetch =>
    (async () => new Response(bytes)) as unknown as typeof globalThis.fetch

  const cores = [
    ['physics', loadRustCore, forgetRustCore],
    ['crop science', loadAgroCore, forgetAgroCore],
    ['game', loadGameCore, forgetGameCore],
  ] as const

  for (const [name, load, forget] of cores) {
    it(`rejects the ${name} core of another version, and says to reload`, async () => {
      const original = globalThis.fetch
      globalThis.fetch = served(moduleReporting(WASM_ABI_VERSION + 1))
      try {
        const failure = await load({ VITE_RUST_CORE: 'on' }).then(
          () => null,
          (error: unknown) => error,
        )
        expect(failure).toBeInstanceOf(Error)
        expect(String((failure as Error).message)).toContain('Reload the page')
        expect(String((failure as Error).message)).toContain(`version ${WASM_ABI_VERSION + 1}`)
      } finally {
        globalThis.fetch = original
        forget()
      }
    })

    it(`rejects a ${name} core from before the check, which reports no version`, async () => {
      const original = globalThis.fetch
      globalThis.fetch = served(moduleReporting(null))
      try {
        await expect(load({ VITE_RUST_CORE: 'on' })).rejects.toThrow('reports no version')
      } finally {
        globalThis.fetch = original
        forget()
      }
    })
  }

  it("accepts a core that reports the page's version", () => {
    const instance = new WebAssembly.Instance(
      new WebAssembly.Module(moduleReporting(WASM_ABI_VERSION)),
      {},
    )
    expect(() => requireMatchingBuild(instance, '/agv-sim.wasm')).not.toThrow()
  })

  /** The two constants are written apart, so a bump on one side only fails here */
  it.skipIf(!HAVE_WASM || !HAVE_AGRO_WASM || !HAVE_GAME_WASM)(
    "finds the version of every shipped core to be the page's",
    () => {
      for (const path of [WASM, AGRO_WASM, GAME_WASM]) {
        const instance = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(path)), {})
        expect(() => requireMatchingBuild(instance, path)).not.toThrow()
      }
    },
  )
})

/**
 * The crop-science core's loader, the same cases on the second file, and the one wait a lookup
 * holds on. The page fetches this file after its first paint, so the cases that matter most are a
 * load in flight and a load that never lands
 */
describe('loading the crop-science core', () => {
  const withFetch = async (
    stub: typeof globalThis.fetch,
    run: () => Promise<void>,
  ): Promise<void> => {
    const original = globalThis.fetch
    globalThis.fetch = stub
    try {
      await run()
    } finally {
      globalThis.fetch = original
      forgetAgroCore()
      installAgroCore(null)
    }
  }

  const counting = (respond: () => Response): { fetched: () => number; stub: typeof fetch } => {
    let calls = 0
    return {
      fetched: () => calls,
      stub: (async () => {
        calls += 1
        return respond()
      }) as unknown as typeof globalThis.fetch,
    }
  }

  afterEach(forgetAgroCore)

  it("doesn't reach the network at all when the flag says off", async () => {
    const { fetched, stub } = counting(() => new Response(null, { status: 404 }))
    await withFetch(stub, async () => {
      expect(await loadAgroCore({ VITE_RUST_CORE: 'off' })).toBeNull()
      expect(fetched()).toBe(0)
    })
  })

  it("resolves to null when the file isn't there", async () => {
    await withFetch(
      (async () => new Response(null, { status: 404 })) as unknown as typeof globalThis.fetch,
      async () => {
        expect(await loadAgroCore({ VITE_RUST_CORE: 'on' })).toBeNull()
      },
    )
  })

  it('leaves an already-installed core alone when a later fetch fails', async () => {
    await withFetch(
      (async () => {
        throw new Error('offline')
      }) as unknown as typeof globalThis.fetch,
      async () => {
        await ensureAgroCore({ VITE_RUST_CORE: 'on' })
        expect(agroCore()).toBe(INSTALLED_AGRO)
      },
    )
  })

  it.skipIf(!HAVE_AGRO_WASM)('installs a working core from real bytes, once', async () => {
    const { fetched, stub } = counting(() => new Response(readFileSync(AGRO_WASM)))
    await withFetch(stub, async () => {
      installAgroCore(null)
      await ensureAgroCore({ VITE_RUST_CORE: 'on' })
      expect(agroCore()).not.toBeNull()
      expect(agroCore()).not.toBe(INSTALLED_AGRO)
      expect(estimateYield(...KALE_ESTIMATE).relativeYield.interval.lower).toBeGreaterThan(0)
      await ensureAgroCore({ VITE_RUST_CORE: 'on' })
      expect(fetched()).toBe(1)
    })
  })

  it('lets a lookup through at once on a core already installed, fetching nothing', async () => {
    const { fetched, stub } = counting(() => new Response(null, { status: 404 }))
    await withFetch(stub, async () => {
      expect(await awaitAgroCore({ VITE_RUST_CORE: 'on' })).toBe(INSTALLED_AGRO!)
      expect(fetched()).toBe(0)
    })
  })

  it.skipIf(!HAVE_AGRO_WASM)('holds a lookup until the load in flight lands', async () => {
    const { fetched, stub } = counting(() => new Response(readFileSync(AGRO_WASM)))
    await withFetch(stub, async () => {
      installAgroCore(null)
      // the page's entry starts the load and a lookup asks before it lands: one fetch serves both
      const entry = ensureAgroCore({ VITE_RUST_CORE: 'on' })
      const core = await awaitAgroCore({ VITE_RUST_CORE: 'on' })
      await entry
      expect(core).toBe(agroCore()!)
      expect(fetched()).toBe(1)
    })
  })

  /**
   * A resolved site means a core with its tables: the lookup that holds on the core holds on the
   * tables the page's entry handed the load as well, so a coarse call after it never meets an empty
   * install. The tables here are held back until the core has landed, which a wait for the core
   * alone would have let through
   */
  it.skipIf(!HAVE_AGRO_WASM)(
    'holds a lookup until the tables the entry installs have landed',
    async () => {
      const { stub } = counting(() => new Response(readFileSync(AGRO_WASM)))
      await withFetch(stub, async () => {
        installAgroCore(null)
        let release = (): void => undefined
        const held = new Promise<void>((resolve) => {
          release = resolve
        })
        const entry = ensureAgroCore({ VITE_RUST_CORE: 'on' }, undefined, async () => {
          await held
          return loadStaticTables()
        })
        let planned: number | null = null
        const lookup = awaitAgroCore({ VITE_RUST_CORE: 'on' }).then(() => {
          planned = rustPlanBed({ site: PLAN_SITE, plot: PLAN_PLOT }, PLAN_LIGHT).ranked.length
        })
        // a compile lands on a task of its own, so each wait yields one
        while (agroCore() === null) await new Promise((resolve) => setTimeout(resolve, 1))
        // the core is in and its tables aren't, and the lookup is still waiting
        expect(planned).toBeNull()
        release()
        await lookup
        await entry
        expect(planned).toBeGreaterThan(2)
      })
    },
  )

  it('refuses a lookup with the core refusal when the load never lands', async () => {
    await withFetch(
      (async () => new Response(null, { status: 404 })) as unknown as typeof globalThis.fetch,
      async () => {
        installAgroCore(null)
        await expect(awaitAgroCore({ VITE_RUST_CORE: 'on' })).rejects.toThrow(
          /crop science core isn't loaded/,
        )
        // and a build with the flag off refuses the same way, without a request
        forgetAgroCore()
        await expect(awaitAgroCore({ VITE_RUST_CORE: 'off' })).rejects.toThrow(/ensureAgroCore/)
      },
    )
  })
})
