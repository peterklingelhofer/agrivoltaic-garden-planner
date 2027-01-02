import { describe, expect, it } from 'bun:test'
import { cropById, loadCropCatalog } from '../data/crops'
import type { CropCalendar } from '../types/calendar'
import type { Crop } from '../types/crop'
import type { CropId } from '../types/ids'
import type { ExceedancePercentile, Site } from '../types/site'
import type {
  Celsius,
  DayOfYear,
  Days,
  DegreeDaysC,
  DegreesLatitude,
  DegreesLongitude,
  Millimeters,
  MolPerM2Day,
} from '../types/units'
import { frostExceedanceCurve } from '../data/agronomy'
import {
  adequateLightWindow,
  CALENDAR_PROVENANCE_NOTE,
  citationsFor,
  cropCalendar,
  forwardDays,
  FROST_FREE_NOTE,
  frostHardy,
  INDOOR_RAISING_DAYS,
  seasonAnchors,
  seasonOrigin,
  shortDayHarvestLag,
  siteMaturityDays,
  SOIL_PROXY_NOTE,
  successionDays,
  wetSeasonNote,
} from './calendar'
import { climateGate, photoperiodGate } from './stages/climate-gate'
import {
  bedLightFixture,
  dailyMinimaFixture,
  FROST_EVERY_YEAR,
  frostFreeSiteFixture,
  hotDesertSiteFixture,
  monthly,
  seasonAtEveryLevel,
  siteFixture,
} from './testkit'

const catalogPromise = loadCropCatalog()

const need = (catalog: readonly Crop[], id: string): Crop => {
  const crop = cropById(catalog, id as CropId)
  if (crop === undefined) throw new Error(`missing fixture crop ${id}`)
  return crop
}

const withThermal = (crop: Crop, overrides: Partial<NonNullable<Crop['thermal']>>): Crop => {
  if (crop.thermal === null) throw new Error('crop has no thermal requirement')
  return { ...crop, thermal: { ...crop.thermal, ...overrides } }
}

const calendarFor = (
  crop: Crop,
  percentile: ExceedancePercentile = 20,
  rsr = 0,
  site = siteFixture(),
): CropCalendar => cropCalendar({ crop, site, light: bedLightFixture('bed-a', rsr), percentile })

const sowDay = (calendar: CropCalendar): number => {
  const window = calendar.plantings.find((planting) => planting.method !== 'start-indoors')
  if (window === undefined) throw new Error('no sowing window')
  return window.recommended
}

/** Each planting's method with its first and last day */
const windowsOf = (calendar: CropCalendar) =>
  calendar.plantings.map(({ method, earliest, latest }) => [method, earliest, latest])

/** Days from the first thing the gardener does to the first thing they pick */
const seedToHarvestDays = (calendar: CropCalendar): number =>
  forwardDays(calendar.plantings[0]?.recommended ?? 0, calendar.harvest.start)

describe('frost-anchored dates', () => {
  it('moves every date with the risk percentile and never hardcodes one', async () => {
    const crop = need(await catalogPromise, 'lettuce-leaf')
    const days = ([10, 20, 30, 40, 50] as const).map((percentile) =>
      sowDay(calendarFor(crop, percentile)),
    )
    // the fixture curve moves the last spring freeze 130 -> 110 as risk rises
    expect(days).toEqual([...days].sort((a, b) => b - a))
    expect(days[0]).toBeGreaterThan(days[4] ?? 0)
    for (const percentile of [10, 20, 30, 40, 50] as const) {
      expect(calendarFor(crop, percentile).frostRiskPercentile).toBe(percentile)
    }
  })

  it('offsets a hardy crop before the last frost and a tender crop after it', async () => {
    const catalog = await catalogPromise
    const anchors = seasonAnchors(siteFixture(), 20)
    expect(anchors.lastSpringFreeze).toBe(125)
    expect(anchors.frostFreeDays).toBe(155)

    const pea = need(catalog, 'pea-garden')
    expect(pea.frostOffsetDays).toBeLessThan(0)
    const basis = calendarFor(pea).plantings[0]?.basis
    expect(basis?.kind).toBe('frost-offset')
    expect(basis?.kind === 'frost-offset' ? basis.percentile : null).toBe(20)
    expect(sowDay(calendarFor(pea))).toBe(anchors.lastSpringFreeze + pea.frostOffsetDays)
    // the frost date is credited to the service that answered with the normals
    const nasa = siteFixture({ normals: { ...siteFixture().normals, source: 'nasa-power' } })
    expect(calendarFor(pea, 20, 0, nasa).plantings[0]?.citations).toEqual(['nasa-power'])

    const tomato = need(catalog, 'tomato')
    expect(tomato.frostOffsetDays).toBeGreaterThan(0)
    expect(sowDay(calendarFor(tomato))).toBe(anchors.lastSpringFreeze + tomato.frostOffsetDays)
  })

  it('reads a southern-hemisphere season that wraps the year boundary', () => {
    const southern = siteFixture({
      location: { latitudeDeg: -33.9 as DegreesLatitude, longitudeDeg: 151 as never },
      frost: [
        {
          ...FROST_EVERY_YEAR,
          thresholdC: 0 as Celsius,
          lastSpringFreeze: { 10: 288, 20: 283, 30: 278, 40: 273, 50: 268 } as never,
          firstFallFreeze: { 10: 100, 20: 105, 30: 110, 40: 115, 50: 120 } as never,
          frostFreeDays: { 10: 177, 20: 187, 30: 197, 40: 207, 50: 217 } as never,
        },
      ],
      normals: {
        ...siteFixture().normals,
        monthlyMeanTempC: [24, 23, 19, 12, 6, 0, -2, 0, 5, 11, 17, 22].map((v) => v as Celsius),
      },
    })
    const anchors = seasonAnchors(southern, 20)
    expect(anchors.frostFreeDays).toBe(187)
    expect(forwardDays(anchors.lastSpringFreeze, anchors.firstFallFreeze)).toBe(187)
  })
})

/**
 * Every date here is a forward distance from the season origin, so an origin that lands inside the
 * season it is meant to precede reverses the pair it separates. A fixed lead before the last spring
 * freeze does exactly that at a hot site: Phoenix freezes on day 35, so a 120 day lead would wrap
 * back to day 280 and a cucumber with a 164 day planting window would be refused `season-too-short`
 * by 201 days at a site with a 305 day frost-free season
 */
describe('the season origin', () => {
  const PHOENIX_MEAN_TEMP_C = [11.7, 13.7, 17.7, 22.3, 27.6, 33, 35, 34.2, 30.9, 24.2, 16.9, 11.3]

  const phoenix = (): ReturnType<typeof siteFixture> =>
    siteFixture({
      location: { latitudeDeg: 33.45 as DegreesLatitude, longitudeDeg: -112.07 as never },
      koppenCode: 'BWh',
      heatDaysAbove30C: 198,
      hardiness: [{ scheme: 'usda-2023', extremeMinTempC: -3 as Celsius, zoneLabel: '9b' }],
      normals: {
        ...siteFixture().normals,
        monthlyMeanTempC: PHOENIX_MEAN_TEMP_C.map((v) => v as Celsius),
        monthlyMeanDliMolM2Day: [
          25.4, 32.3, 43.6, 54.4, 60.2, 62.5, 55.6, 50.5, 44.9, 37.1, 28, 22.9,
        ],
      },
      frost: [
        {
          ...FROST_EVERY_YEAR,
          thresholdC: 0 as Celsius,
          lastSpringFreeze: { 10: 40, 20: 35, 30: 23, 40: 17, 50: 9 } as never,
          firstFallFreeze: { 10: 334, 20: 340, 30: 347, 40: 351, 50: 353 } as never,
          frostFreeDays: { 10: 294, 20: 305, 30: 324, 40: 334, 50: 344 } as never,
        },
      ],
      seasonGdd: seasonAtEveryLevel(6609, 4170),
    })

  it('sits at the coldest point of the year, with no fixed lead into it', () => {
    // December is Phoenix's coldest month, and its midpoint is day 350
    expect(seasonOrigin(PHOENIX_MEAN_TEMP_C)).toBe(350)
    expect(seasonAnchors(phoenix(), 20).origin).toBe(350)
  })

  it("doesn't move with the risk percentile, unlike everything else on the anchors", () => {
    const site = phoenix()
    const origins = ([10, 20, 30, 40, 50] as const).map((p) => seasonAnchors(site, p).origin)
    expect(new Set(origins).size).toBe(1)
  })

  it('leaves a long hot season open, read front to back', async () => {
    const site = phoenix()
    const light = bedLightFixture('bed-a', 0, 60)
    for (const id of ['cucumber', 'bean-runner', 'eggplant']) {
      const crop = need(await catalogPromise, id)
      for (const percentile of [20, 50] as const) {
        const calendar = cropCalendar({ crop, site, light, percentile })
        expect(calendar.feasibility.kind, `${id} at p${String(percentile)}`).not.toBe(
          'season-too-short',
        )
        expect(calendar.plantings.length, `${id} at p${String(percentile)}`).toBeGreaterThan(0)
      }
    }
  })

  it('is defined wherever a coldest month is, including a flat tropical year', () => {
    expect(seasonOrigin([26, 26, 26, 26, 26, 26, 26, 26, 26, 26, 26, 26])).toBe(16)
    // southern hemisphere: the year turns over in July
    expect(seasonOrigin([24, 23, 19, 12, 6, 0, -2, 0, 5, 11, 17, 22])).toBe(197)
  })
})

/**
 * Seville: a winter mild enough that the last spring freeze, day 17, falls a day after the day 16
 * origin. A cool-season crop's negative frost offset then reaches back past the origin: unclamped,
 * pea's -14 days lands on day 3, which reads as 352 days forward from the origin and leaves the
 * planting window negative
 */
describe('a mild-winter site where the frost offset reaches past the origin', () => {
  const seville = (): ReturnType<typeof siteFixture> =>
    siteFixture({
      location: { latitudeDeg: 37.39 as DegreesLatitude, longitudeDeg: -5.99 as never },
      normals: {
        ...siteFixture().normals,
        monthlyMeanTempC: [11, 12.6, 15.4, 17.3, 21, 25.2, 28.2, 28, 25, 20.4, 15.1, 12.2].map(
          (v) => v as Celsius,
        ),
        monthlyMinTempC: [5.7, 6.9, 9.3, 11, 14.3, 18, 20.3, 20.4, 18.5, 14.8, 10, 7.2].map(
          (v) => v as Celsius,
        ),
        monthlyMaxTempC: [16.3, 18.3, 21.8, 23.6, 27.6, 32.5, 36, 35.6, 31.6, 26, 20.2, 17.1].map(
          (v) => v as Celsius,
        ),
      },
      frost: [
        {
          ...siteFixture().frost[0]!,
          lastSpringFreeze: { 10: 17, 20: 17, 30: 17, 40: 17, 50: 17 } as never,
          firstFallFreeze: { 10: 365, 20: 365, 30: 365, 40: 365, 50: 365 } as never,
          frostFreeDays: { 10: 348, 20: 348, 30: 348, 40: 348, 50: 348 } as never,
        },
      ],
      seasonGdd: seasonAtEveryLevel(5500, 3400),
    })
  const light = bedLightFixture('bed-1', 0, 40, [18, 24, 32, 40, 46, 50, 50, 45, 37, 27, 20, 16])

  it('fits a cool-season crop and plants a hardy perennial in its own spring window', async () => {
    const catalog = await catalogPromise
    const site = seville()

    const pea = cropCalendar({ crop: need(catalog, 'pea-garden'), site, light, percentile: 20 })
    expect(pea.feasibility.kind).toBe('fits')
    expect(pea.plantings.length).toBeGreaterThan(0)

    const anchors = seasonAnchors(site, 20)
    const thyme = cropCalendar({ crop: need(catalog, 'thyme'), site, light, percentile: 20 })
    const transplant = thyme.plantings.find((planting) => planting.method === 'transplant-out')
    if (transplant === undefined) throw new Error('no transplant window')
    // thyme's own catalog window opens in April (day 91, 75 days forward of the origin) once the
    // clamp stops the frost candidate from outrunning it. Unclamped this lands on day 361
    expect(forwardDays(anchors.origin, transplant.recommended)).toBeLessThanOrEqual(100)
  })
})

describe('dtmReference', () => {
  it('adds the raising period to a direct sow only when the DTM starts at transplant', async () => {
    const catalog = await catalogPromise
    const base = need(catalog, 'tomato')
    const raising = INDOOR_RAISING_DAYS[base.dliClass]
    expect(raising).toBeGreaterThan(0)

    const fromTransplant = calendarFor(withThermal(base, { dtmReference: 'transplant' }))
    const fromSow = calendarFor(withThermal(base, { dtmReference: 'sow' }))

    // same crop, same site: the reference point alone moves seed to harvest by the raising period
    expect(seedToHarvestDays(fromTransplant) - seedToHarvestDays(fromSow)).toBe(raising)
    expect(seedToHarvestDays(fromSow)).toBe(siteMaturityDays(base, siteFixture(), 20))
  })

  it('starts a transplant-referenced crop indoors ahead of the transplant date', async () => {
    const crop = need(await catalogPromise, 'tomato')
    const calendar = calendarFor(crop)
    const indoors = calendar.plantings.find((planting) => planting.method === 'start-indoors')
    const out = calendar.plantings.find((planting) => planting.method === 'transplant-out')
    expect(indoors).toBeDefined()
    expect(out).toBeDefined()
    expect(forwardDays(indoors?.recommended ?? 0, out?.recommended ?? 0)).toBe(
      INDOOR_RAISING_DAYS[crop.dliClass],
    )
  })

  it('never double counts the raising period on a sow-referenced crop', async () => {
    const crop = need(await catalogPromise, 'bean-bush')
    const calendar = calendarFor(crop)
    expect(crop.thermal?.dtmReference).toBe('sow')
    expect(calendar.plantings.some((planting) => planting.method === 'start-indoors')).toBe(false)
    expect(
      calendar.harvest.basis.kind === 'days-to-maturity' ? calendar.harvest.basis.backedOffDays : 0,
    ).toBe(siteMaturityDays(crop, siteFixture(), 20))
  })

  it('picks a tomato sooner than at the old heat need, never before its catalog days', async () => {
    const tomato = need(await catalogPromise, 'tomato')
    const calendar = calendarFor(tomato)
    const setOut = calendar.plantings.find((planting) => planting.method === 'transplant-out')
    const days = forwardDays(setOut?.recommended ?? 0, calendar.harvest.start)
    // at 12 degree-days a catalog day this site's 1600 over 155 days gave 93
    expect(days).toBeLessThan(93)
    expect(days).toBeGreaterThanOrEqual(tomato.thermal?.daysToMaturity ?? Number.NaN)
  })
})

describe('feasibility', () => {
  it('reports season-too-short with a shortfall, and gives no optimistic date', async () => {
    const crop = need(await catalogPromise, 'watermelon')
    const short = siteFixture({
      frost: [
        {
          ...FROST_EVERY_YEAR,
          thresholdC: 0 as Celsius,
          lastSpringFreeze: { 10: 150, 20: 148, 30: 146, 40: 144, 50: 142 } as never,
          firstFallFreeze: { 10: 220, 20: 222, 30: 224, 40: 226, 50: 228 } as never,
          frostFreeDays: { 10: 70, 20: 74, 30: 78, 40: 82, 50: 86 } as never,
        },
      ],
      seasonGdd: seasonAtEveryLevel(900, 600),
    })
    const calendar = cropCalendar({
      crop,
      site: short,
      light: bedLightFixture('bed-a', 0),
      percentile: 20,
    })
    expect(calendar.feasibility.kind).toBe('season-too-short')
    if (calendar.feasibility.kind === 'season-too-short') {
      expect(calendar.feasibility.shortfallDays).toBeGreaterThan(0)
    }
    expect(calendar.plantings).toEqual([])
    expect(calendar.successions).toEqual([])
  })

  it('asks for an indoor start when only a transplant fits the season', async () => {
    const crop = withThermal(need(await catalogPromise, 'pepper-sweet'), { dtmReference: 'sow' })
    const site = siteFixture({
      frost: [
        {
          ...FROST_EVERY_YEAR,
          thresholdC: 0 as Celsius,
          lastSpringFreeze: { 10: 152, 20: 150, 30: 148, 40: 146, 50: 144 } as never,
          firstFallFreeze: { 10: 208, 20: 210, 30: 212, 40: 214, 50: 216 } as never,
          frostFreeDays: { 10: 56, 20: 60, 30: 64, 40: 68, 50: 72 } as never,
        },
      ],
    })
    const calendar = cropCalendar({
      crop,
      site,
      light: bedLightFixture('bed-a', 0),
      percentile: 20,
    })
    expect(calendar.feasibility.kind).toBe('needs-indoor-start')
    if (calendar.feasibility.kind === 'needs-indoor-start') {
      expect(calendar.feasibility.weeksBefore).toBeGreaterThan(0)
    }
    expect(calendar.plantings[0]?.method).toBe('start-indoors')
    // the DTM already runs from sowing, so raising indoors must not extend it
    expect(seedToHarvestDays(calendar)).toBe(siteMaturityDays(crop, site, 20))
  })

  /**
   * A crop after a cold spring. The last freeze is on day 110 and the soil proxy reaches basil's
   * 13 C on day 151, so 79 of the 120 frost-free days are left from its first planting day. `supply`
   * is the season's degree-days over 10 C, against basil's need of 600
   */
  const afterAColdSpring = (crop: Crop, supply: number): CropCalendar => {
    const every = (day: number) => ({ 10: day, 20: day, 30: day, 40: day, 50: day }) as never
    const site = siteFixture({
      frost: [
        {
          ...FROST_EVERY_YEAR,
          thresholdC: 0 as Celsius,
          lastSpringFreeze: every(110),
          firstFallFreeze: every(230),
          frostFreeDays: every(120),
        },
      ],
      normals: {
        ...siteFixture().normals,
        monthlyMeanTempC: [-4, -2, 2, 7, 11, 15, 18, 17, 13, 8, 3, -2].map((v) => v as Celsius),
      },
      seasonGdd: seasonAtEveryLevel(1800, supply),
    })
    return calendarFor(crop, 20, 0, site)
  }

  it('falls back to an indoor start when a crop that passes the count has no room sown outside', async () => {
    // 100 days from sowing at 6 degree-days a day pass the count against 120 frost-free days and
    // run 21 past the freeze from day 151. With 28 of them under cover, 72 in the field fit
    const basil = need(await catalogPromise, 'basil')
    const calendar = afterAColdSpring(basil, 720)
    expect(calendar.feasibility).toEqual({ kind: 'needs-indoor-start', weeksBefore: 4 })
    expect(windowsOf(calendar)).toEqual([
      ['start-indoors', 123, 130],
      ['transplant-out', 151, 158],
    ])
    expect(calendar.harvest).toMatchObject({ start: 223, end: 230 })
    expect(calendar.notes).toEqual([
      CALENDAR_PROVENANCE_NOTE,
      "The heat supply here stretches maturity from the catalog's 60 days to about 100",
      SOIL_PROXY_NOTE,
    ])
    // 120 days at 5 a day are too many either way, and the shortfall is the one sown outside
    const neither = afterAColdSpring(basil, 600)
    expect(neither.feasibility).toEqual({
      kind: 'season-too-short',
      shortfallDays: 41 as Days,
      reason: 'frost',
    })
    expect(neither.plantings).toEqual([])
  })

  it('sows a crop outside when it fits from its first planting day', async () => {
    const calendar = afterAColdSpring(need(await catalogPromise, 'basil'), 1200)
    expect(calendar.feasibility).toEqual({ kind: 'fits', slackDays: 19 as Days })
    expect(windowsOf(calendar)).toEqual([['direct-sow', 151, 170]])
    expect(calendar.harvest).toMatchObject({ start: 211, end: 230 })
  })

  /**
   * Okra with its heat written out, so a change to the catalog leaves these cases be. Its 432
   * degree-days over 12.8 C in 60 days are 600 over 10 C, the need the season gate holds
   */
  const okra = async (): Promise<Crop> =>
    withThermal(need(await catalogPromise, 'okra'), {
      gddBaseC: 12.8 as Celsius,
      gddToMaturity: 432 as DegreeDaysC,
      daysToMaturity: 60 as Days,
    })

  /** The test site's 155-day season with this many degree-days over 10 C */
  const seasonOf = (supply: number) =>
    siteFixture({
      seasonGdd: seasonAtEveryLevel(1406, supply),
    })

  it('gives no dates to a crop the season gate refuses on heat', async () => {
    const cool = seasonOf(579)
    // 600 degree-days at 579 in 155 days take 161
    const calendar = calendarFor(await okra(), 20, 0, cool)
    expect(calendar.feasibility).toEqual({
      kind: 'season-too-short',
      shortfallDays: 6 as Days,
      reason: 'frost',
    })
    expect(calendar.plantings).toEqual([])
    expect(calendar.successions).toEqual([])
    expect(calendar.notes).toEqual([
      CALENDAR_PROVENANCE_NOTE,
      "The heat supply here stretches maturity from the catalog's 60 days to about 161",
      "The season supplies about 579 degree-days (each day's warmth above a base temperature, added up) and this crop needs 600",
    ])
    // its own 432 come in 88 days at 590 in 120, which leave room for an indoor start, and it gets
    // none: the 600 take 123
    const sownEarly: Crop = { ...(await okra()), minSoilTempC: 13 as Celsius }
    const refused = afterAColdSpring(sownEarly, 590)
    expect(refused.feasibility).toEqual({
      kind: 'season-too-short',
      shortfallDays: 3 as Days,
      reason: 'frost',
    })
    expect(refused.plantings).toEqual([])
    expect(afterAColdSpring(sownEarly, 600).feasibility.kind).toBe('needs-indoor-start')
    // and the same for every crop the calendar dates by itself
    for (const crop of (await catalogPromise).filter((one) => one.sowWindow === null)) {
      if (climateGate(crop, cool, 20).limiting?.cause.kind !== 'season-gdd') continue
      expect(calendarFor(crop, 20, 0, cool).plantings, crop.id).toEqual([])
    }
  })

  it('dates the same crop once the season holds its need', async () => {
    // its own 432 at 4 a day come in 108 days
    const calendar = calendarFor(await okra(), 20, 0, seasonOf(620))
    expect(calendar.feasibility).toEqual({ kind: 'fits', slackDays: 20 as Days })
    expect(windowsOf(calendar)).toEqual([['direct-sow', 152, 172]])
    expect(calendar.harvest).toMatchObject({ start: 260, end: 280 })
    expect(calendar.notes).toEqual([
      CALENDAR_PROVENANCE_NOTE,
      "The heat supply here stretches maturity from the catalog's 60 days to about 108",
    ])
    // a season of 600 is enough too, as the gate has it
    expect(calendarFor(await okra(), 20, 0, seasonOf(600)).feasibility.kind).toBe('fits')
  })

  /**
   * Garlic goes in in October and comes out the next summer, so it's in the ground through months
   * the frost-free season's heat leaves out. The season gate refuses it on 900 degree-days over
   * 4.4 C in 155 days, and the calendar leaves its own sow window alone. The note on maturity says
   * how long the season's warmth a day stretches it, and no note says the season falls short
   */
  it('keeps the dates of a crop with its own sow window on a season short of its heat', async () => {
    const garlic = need(await catalogPromise, 'garlic')
    if (garlic.sowWindow === null) throw new Error('garlic lost its sow window')
    const { earliest, latest } = garlic.sowWindow
    const cool = siteFixture({
      seasonGdd: seasonAtEveryLevel(900, 579),
    })
    expect(climateGate(garlic, cool, 20).limiting?.cause.kind).toBe('season-gdd')
    const calendar = calendarFor(garlic, 20, 0, cool)
    expect(windowsOf(calendar)).toEqual([['direct-sow', earliest, latest]])
    expect(calendar.feasibility.kind).toBe('fits')
    expect(calendar.notes).toEqual([
      CALENDAR_PROVENANCE_NOTE,
      "The heat supply here stretches maturity from the catalog's 270 days to about 419",
    ])
  })

  it("counts days to maturity in the season at the grower's own frost risk", async () => {
    // Amherst's saved weather holds 1,534 degree-days over 10 C in its 150 frost-free days at the 20
    // percent level, and 1,625 in 172 days at 50 percent
    const crop = withThermal(need(await catalogPromise, 'tomato'), {
      gddBaseC: 10 as Celsius,
      gddToMaturity: 800 as DegreeDaysC,
      daysToMaturity: 80 as Days,
    })
    const site = siteFixture({
      frost: [
        {
          ...FROST_EVERY_YEAR,
          thresholdC: 0 as Celsius,
          lastSpringFreeze: { 10: 135, 20: 130, 30: 126, 40: 122, 50: 118 } as never,
          firstFallFreeze: { 10: 275, 20: 280, 30: 284, 40: 287, 50: 290 } as never,
          frostFreeDays: { 10: 140, 20: 150, 30: 158, 40: 165, 50: 172 } as never,
        },
      ],
      seasonGdd: {
        ...seasonAtEveryLevel(2300, 1534),
        50: { base4C: 2400 as DegreeDaysC, base10C: 1625 as DegreeDaysC },
      },
    })
    expect(siteMaturityDays(crop, site, 20)).toBe(80)
    expect(siteMaturityDays(crop, site, 50)).toBe(85)
    // garlic is planted in October and ripens in July whatever that risk is. On Bergen's 1,332
    // degree-days over 4.4 C in 153 days its 2,430 take 280, where the 50 percent season's take 298
    const garlic = need(await catalogPromise, 'garlic')
    const cool = siteFixture({
      frost: [
        {
          ...FROST_EVERY_YEAR,
          thresholdC: 0 as Celsius,
          lastSpringFreeze: { 10: 117, 20: 112, 30: 108, 40: 104, 50: 98 } as never,
          firstFallFreeze: { 10: 260, 20: 265, 30: 267, 40: 269, 50: 271 } as never,
          frostFreeDays: { 10: 143, 20: 153, 30: 159, 40: 165, 50: 173 } as never,
        },
      ],
      seasonGdd: {
        ...seasonAtEveryLevel(1332, 559),
        50: { base4C: 1412 as DegreeDaysC, base10C: 578 as DegreeDaysC },
      },
    })
    expect(siteMaturityDays(garlic, cool, 20)).toBe(280)
    expect(siteMaturityDays(garlic, cool, 50)).toBe(280)
  })

  it("holds a crop to the heat of the season at the grower's own frost risk", async () => {
    // okra needs 600 over 10 C
    const site = siteFixture({
      seasonGdd: {
        ...seasonAtEveryLevel(1406, 579),
        50: { base4C: 1406 as DegreeDaysC, base10C: 620 as DegreeDaysC },
      },
    })
    expect(calendarFor(await okra(), 20, 0, site).feasibility.kind).toBe('season-too-short')
    expect(calendarFor(await okra(), 50, 0, site).feasibility.kind).toBe('fits')
    // a season too short for the crop's days says what it holds at that risk as well
    const short = siteFixture({
      frost: [
        {
          ...FROST_EVERY_YEAR,
          thresholdC: 0 as Celsius,
          lastSpringFreeze: { 10: 150, 20: 150, 30: 150, 40: 150, 50: 150 } as never,
          firstFallFreeze: { 10: 170, 20: 170, 30: 170, 40: 170, 50: 170 } as never,
          frostFreeDays: { 10: 20, 20: 20, 30: 20, 40: 20, 50: 20 } as never,
        },
      ],
      seasonGdd: {
        ...seasonAtEveryLevel(900, 40),
        50: { base4C: 900 as DegreeDaysC, base10C: 60 as DegreeDaysC },
      },
    })
    expect(calendarFor(await okra(), 50, 0, short).notes.at(-1)).toContain('about 60 degree-days')
  })

  it('closes the window under a bed that never reaches the crop minimum', async () => {
    const crop = need(await catalogPromise, 'tomato')
    const open = calendarFor(crop, 20, 0)
    const shaded = calendarFor(crop, 20, 0.85)
    expect(open.feasibility.kind).not.toBe('light-limited')
    expect(shaded.feasibility.kind).toBe('light-limited')
    if (shaded.feasibility.kind === 'light-limited') {
      expect(shaded.feasibility.month).toBeGreaterThanOrEqual(1)
      expect(shaded.feasibility.month).toBeLessThanOrEqual(12)
    }
    expect(shaded.plantings).toEqual([])
  })

  it('narrows a partly shaded bed to the months that clear the minimum', async () => {
    const base = need(await catalogPromise, 'lettuce-leaf')
    const crop = { ...base, window: { startMonth: 3, endMonth: 10 } }
    const site = siteFixture()
    const light = {
      ...bedLightFixture('bed-a', 0),
      // only June to August clear the 6 mol/m2/d leafy-green minimum in this bed
      monthlyMeanDliMolM2Day: monthly(
        [1, 1, 2, 3, 4, 14, 16, 15, 4, 2, 1, 1].map((value) => value as MolPerM2Day),
      ),
    }
    const window = adequateLightWindow(crop, site, light)
    expect(window).toEqual({ firstMonth: 6, lastMonth: 8 })
    const calendar = cropCalendar({ crop, site, light, percentile: 20 })
    const basis = calendar.plantings[0]?.basis
    expect(basis?.kind).toBe('light-window')
    expect(basis?.kind === 'light-window' ? basis.firstAdequateMonth : 0).toBe(6)
    expect(sowDay(calendar)).toBe(152)
  })

  /**
   * Apple now carries an extension harvest calendar (`perennialHarvest`), so its own harvest is
   * no longer the catalog window: see the `perennial harvest dating` tests below for the dates
   * a crop with and without that figure get
   */
  it('gives a perennial a planting window and no invented maturity date', async () => {
    const crop = need(await catalogPromise, 'apple')
    const calendar = calendarFor(crop)
    expect(crop.thermal).toBeNull()
    expect(calendar.feasibility.kind).toBe('no-thermal-data')
    expect(calendar.plantings[0]?.method).toBe('transplant-out')
    expect(calendar.harvest.basis.kind).toBe('harvest-calendar')
  })

  /**
   * Dated from the spring floor, Brussels sprouts would be transplanted on April 3 and harvested in
   * the July heat, where every Extension sheet for the northeast sows them in late May for October.
   * A `fallHarvest` crop is dated from the autumn end: the one sowing is the latest that finishes
   * by the first fall freeze, and the harvest runs up to it
   */
  it('dates a fall-harvest crop from the first fall freeze, and offers no spring sowing', async () => {
    const sprouts = need(await catalogPromise, 'brussels-sprouts')
    expect(sprouts.fallHarvest).toBe(true)
    const calendar = calendarFor(sprouts)
    const anchors = seasonAnchors(siteFixture(), 20)
    expect(calendar.feasibility.kind).toBe('fits')
    const transplant = calendar.plantings.find((planting) => planting.method === 'transplant-out')
    if (transplant === undefined) throw new Error('no transplant window')
    // one sowing, with no separate spring and autumn ones
    expect(
      calendar.plantings.filter((planting) => planting.method !== 'start-indoors'),
    ).toHaveLength(1)
    // late spring at the earliest, and the harvest closes at the frost
    expect(forwardDays(anchors.lastSpringFreeze, transplant.recommended)).toBeGreaterThan(30)
    expect(calendar.harvest.end).toBe(anchors.firstFallFreeze)
    expect(transplant.basis.kind).toBe('days-to-maturity')
    // the crop that is not a fall crop keeps its spring floor
    const spring = calendarFor({ ...sprouts, fallHarvest: false })
    expect(sowDay(spring) - anchors.lastSpringFreeze).toBeLessThan(30)
  })

  it('sows garlic in October for a site whose first fall freeze falls in late October', async () => {
    const garlic = need(await catalogPromise, 'garlic')
    const lateOctoberFrost = siteFixture({
      frost: [
        {
          ...FROST_EVERY_YEAR,
          thresholdC: 0 as Celsius,
          lastSpringFreeze: { 10: 130, 20: 125, 30: 120, 40: 115, 50: 110 } as never,
          firstFallFreeze: { 10: 295, 20: 301, 30: 305, 40: 309, 50: 313 } as never,
          frostFreeDays: { 10: 165, 20: 176, 30: 185, 40: 194, 50: 203 } as never,
        },
      ],
    })
    const calendar = calendarFor(garlic, 20, 0, lateOctoberFrost)
    expect(calendar.feasibility.kind).toBe('fits')
    expect(calendar.plantings.some((planting) => planting.method === 'start-indoors')).toBe(false)
    const day = sowDay(calendar)
    // October: day 274 is the 1st, day 304 the 31st
    expect(day).toBeGreaterThanOrEqual(274)
    expect(day).toBeLessThanOrEqual(304)
    // a clove sown in autumn is lifted the following summer
    expect(forwardDays(day, calendar.harvest.start)).toBeGreaterThan(200)
  })
})

/**
 * 64 perennials carry a figure from an extension harvest calendar, each read against the source
 * region's own median last spring freeze and median frost-free season, so the harvest sits on the
 * site's median season whatever frost risk the grower sets. The rest keep the catalog growing
 * window
 */
describe('perennial harvest dating', () => {
  it("starts an after-last-freeze crop's harvest at the same share of the median season the source holds of its own", async () => {
    const strawberry = need(await catalogPromise, 'strawberry')
    if (strawberry.perennialHarvest?.kind !== 'after-last-freeze') {
      throw new Error('fixture crop lost its after-last-freeze harvest override')
    }
    const { afterFreezeDays, sourceSeasonDays } = strawberry.perennialHarvest
    const median = seasonAnchors(siteFixture(), 50)
    const calendar = calendarFor(strawberry)
    const expectedOffset = Math.round((afterFreezeDays * median.frostFreeDays) / sourceSeasonDays)
    expect(forwardDays(median.lastSpringFreeze, calendar.harvest.start)).toBe(expectedOffset)
    expect(forwardDays(calendar.harvest.start, calendar.harvest.end)).toBe(
      strawberry.harvestDurationDays,
    )
    expect(calendar.harvest.basis).toEqual({
      kind: 'harvest-calendar',
      afterFreezeDays,
      sourceSeasonDays,
      percentile: 50,
    })
    // the frost-risk setting moves planting and leaves the ripening alone
    expect(calendarFor(strawberry, 10).harvest).toEqual(calendar.harvest)
  })

  /**
   * Apple's source picks 89 of its own 212 day season off the freeze, a 42% share. A garden
   * season a world away from Oregon's should still start the picking at that same share of its
   * own season, whether that season runs short or long, so this checks the same crop at two sites
   * whose median seasons differ by nearly twice
   */
  it('places the harvest start at the same share of the season at two sites whose season lengths differ', async () => {
    const apple = need(await catalogPromise, 'apple')
    if (apple.perennialHarvest?.kind !== 'after-last-freeze') {
      throw new Error('fixture crop lost its after-last-freeze harvest override')
    }
    const { afterFreezeDays, sourceSeasonDays } = apple.perennialHarvest

    const shortSeasonSite = siteFixture()
    const longSeasonSite = siteFixture({
      frost: [
        {
          ...FROST_EVERY_YEAR,
          thresholdC: 0 as Celsius,
          lastSpringFreeze: { 10: 30, 20: 25, 30: 20, 40: 18, 50: 15 } as never,
          firstFallFreeze: { 10: 325, 20: 330, 30: 335, 40: 340, 50: 345 } as never,
          frostFreeDays: { 10: 295, 20: 305, 30: 315, 40: 322, 50: 330 } as never,
        },
      ],
    })

    const shortMedian = seasonAnchors(shortSeasonSite, 50)
    const longMedian = seasonAnchors(longSeasonSite, 50)
    expect(longMedian.frostFreeDays).toBeGreaterThan(shortMedian.frostFreeDays * 1.5)

    const shortCalendar = calendarFor(apple, 20, 0, shortSeasonSite)
    const longCalendar = calendarFor(apple, 20, 0, longSeasonSite)
    const shortOffset = forwardDays(shortMedian.lastSpringFreeze, shortCalendar.harvest.start)
    const longOffset = forwardDays(longMedian.lastSpringFreeze, longCalendar.harvest.start)

    expect(shortOffset).toBe(
      Math.round((afterFreezeDays * shortMedian.frostFreeDays) / sourceSeasonDays),
    )
    expect(longOffset).toBe(
      Math.round((afterFreezeDays * longMedian.frostFreeDays) / sourceSeasonDays),
    )
    // the same share of each season, within the rounding a whole day introduces
    expect(
      Math.abs(shortOffset / shortMedian.frostFreeDays - longOffset / longMedian.frostFreeDays),
    ).toBeLessThan(0.01)
  })

  /**
   * Horseradish is dug 185 days off the freeze against a source season of 178, 7 days past the
   * source's own fall freeze: the ground there has started freezing by the time it's dug, so that
   * excess counts on from the site's own fall freeze unscaled, the same 7 days wherever it's grown
   */
  it('places horseradish, whose source count runs past its own season, that many days after the median first fall freeze', async () => {
    const horseradish = need(await catalogPromise, 'horseradish')
    if (horseradish.perennialHarvest?.kind !== 'after-last-freeze') {
      throw new Error('fixture crop lost its after-last-freeze harvest override')
    }
    const { afterFreezeDays, sourceSeasonDays } = horseradish.perennialHarvest
    expect(afterFreezeDays).toBeGreaterThan(sourceSeasonDays)
    const median = seasonAnchors(siteFixture(), 50)
    const calendar = calendarFor(horseradish)
    expect(forwardDays(median.firstFallFreeze, calendar.harvest.start)).toBe(
      afterFreezeDays - sourceSeasonDays,
    )
    expect(forwardDays(calendar.harvest.start, calendar.harvest.end)).toBe(
      horseradish.harvestDurationDays,
    )
  })

  it('runs a whole-season crop from the median last spring freeze to the median first fall freeze', async () => {
    const thyme = need(await catalogPromise, 'thyme')
    expect(thyme.perennialHarvest?.kind).toBe('whole-season')
    const median = seasonAnchors(siteFixture(), 50)
    const calendar = calendarFor(thyme)
    expect(calendar.harvest.start).toBe(median.lastSpringFreeze)
    expect(calendar.harvest.end).toBe(median.firstFallFreeze)
    expect(calendar.harvest.basis).toEqual({
      kind: 'harvest-calendar',
      afterFreezeDays: null,
      sourceSeasonDays: null,
      percentile: 50,
    })
  })

  it('keeps the catalog window for a perennial with no extension harvest calendar', async () => {
    const oregano = need(await catalogPromise, 'oregano')
    expect(oregano.perennialHarvest).toBeNull()
    const calendar = calendarFor(oregano)
    expect(calendar.harvest.basis.kind).toBe('catalog-window')
  })
})

/**
 * Pune: no frost in the thirty-year record. Read as a frost on January 1 and another on 31
 * December, the sentinel pair the curve answers with would make every annual measured from it
 * `season-too-short`, and "Plant every bed" would plant nothing. With no frost there is nothing to
 * offset from: every date is a soil-temperature date
 */
describe('a site with no frost in the record', () => {
  const pune = frostFreeSiteFixture()
  const ownLight = (rsr = 0): ReturnType<typeof bedLightFixture> =>
    bedLightFixture('bed-a', rsr, 36, pune.normals.monthlyMeanDliMolM2Day)
  const at = (crop: Crop, rsr = 0): CropCalendar =>
    cropCalendar({ crop, site: pune, light: ownLight(rsr), percentile: 20 })

  it('anchors the season on the coldest point of the year and spans the whole of it', () => {
    const anchors = seasonAnchors(pune, 20)
    expect(anchors.frostFree).toBe(true)
    expect(anchors.frostYears).toBe(0)
    expect(anchors.frostFreeDays).toBe(365)
    expect(anchors.lastSpringFreeze).toBe(anchors.origin)
    expect(anchors.firstFallFreeze).toBe(anchors.origin)
  })

  it('dates a tender crop by soil temperature alone, on the run below its heat cutoff', async () => {
    const tomato = need(await catalogPromise, 'tomato')
    const calendar = at(tomato)
    expect(calendar.feasibility.kind).toBe('fits')
    expect(calendar.plantings.every((planting) => planting.basis.kind !== 'frost-offset')).toBe(
      true,
    )
    const out = calendar.plantings.find((planting) => planting.method === 'transplant-out')
    if (out === undefined) throw new Error('no transplant window')
    expect(out.basis).toEqual({ kind: 'soil-temperature', minSoilTempC: 13, frostFree: true })
    // the warm archetype's 30 C cutoff rules out mid April to mid May, so the run opens in May
    expect(out.recommended).toBe(136)
    expect(forwardDays(out.earliest, out.latest)).toBeGreaterThan(200)
    // the raising period ahead of it, on the same basis
    expect(calendar.plantings[0]?.method).toBe('start-indoors')
    expect(forwardDays(calendar.plantings[0]?.recommended ?? 0, out.recommended)).toBe(
      INDOOR_RAISING_DAYS[tomato.dliClass],
    )
    // no frost cuts the harvest short
    expect(forwardDays(calendar.harvest.start, calendar.harvest.end)).toBe(
      tomato.harvestDurationDays,
    )
    expect(forwardDays(out.recommended, calendar.harvest.start)).toBeGreaterThanOrEqual(
      tomato.thermal?.daysToMaturity ?? 0,
    )
  })

  /**
   * Soybean needs 1,400 degree-days over 10 C, its figures written out here so a change to the
   * catalog leaves this be. At an even 14 C the monthly means give it 4 a day, so it's ready in 350
   * days. The season gate reads the weather year's own heat, and 1,387 is 5% under what the means
   * add up to: at that rate the 1,400 take 369 days, 4 more than a year. Where the year holds the
   * need, the dates are the means' own
   */
  it('gives no dates without frost to a crop the season gate refuses on heat', async () => {
    const catalog = await catalogPromise
    const soybean = withThermal(need(catalog, 'soybean'), {
      gddBaseC: 10 as Celsius,
      gddToMaturity: 1400 as DegreeDaysC,
      daysToMaturity: 140 as Days,
    })
    const yearOf = (supply: number) =>
      frostFreeSiteFixture({
        normals: {
          ...pune.normals,
          monthlyMeanTempC: Array.from({ length: 12 }, () => 14 as Celsius),
          monthlyPrecipMm: Array.from({ length: 12 }, () => 60 as Millimeters),
        },
        seasonGdd: seasonAtEveryLevel(3329, supply),
      })
    const dates = (crop: Crop, site: Site) =>
      cropCalendar({ crop, site, light: ownLight(), percentile: 20 })
    const cool = yearOf(1387)
    const refused = dates(soybean, cool)
    expect(refused.feasibility).toEqual({
      kind: 'season-too-short',
      shortfallDays: 4 as Days,
      reason: 'warmth',
    })
    expect(refused.plantings).toEqual([])
    expect(refused.successions).toEqual([])
    expect(refused.notes).toEqual([
      FROST_FREE_NOTE,
      "The heat supply here stretches maturity from the catalog's 140 days to about 369",
      "The season supplies about 1387 degree-days (each day's warmth above a base temperature, added up) and this crop needs 1400",
    ])
    for (const crop of catalog.filter((one) => one.sowWindow === null)) {
      if (climateGate(crop, cool, 20).limiting?.cause.kind !== 'season-gdd') continue
      expect(dates(crop, cool).plantings, crop.id).toEqual([])
    }
    const dated = dates(soybean, yearOf(1400))
    expect(dated.feasibility.kind).toBe('fits')
    expect(windowsOf(dated)).toEqual([['direct-sow', 1, 365]])
    expect(dated.harvest.start).toBe(351 as DayOfYear)
  })

  it('sows a crop the whole year suits at the start of the wet season Pune names', async () => {
    const lettuce = need(await catalogPromise, 'lettuce-leaf')
    const calendar = at(lettuce)
    const window = calendar.plantings[0]
    if (window === undefined) throw new Error('no sowing window')
    // Pune names a wet season, June to October, so the year-round window starts there, on 1
    // June, day 152. Without it the start would be the coldest month, December 1, day 335
    expect(window.recommended).toBe(152)
    expect(window.earliest).toBe(152)
    expect(window.latest).toBe(151)
    expect(calendar.feasibility).toEqual({ kind: 'fits', slackDays: 364 })
    expect(calendar.successions.length).toBeGreaterThan(20)
    expect(calendar.notes).toContain(
      'The rains here fall mostly in June to October, and the sowing dates start with them',
    )
    expect(window.basis).toEqual({
      kind: 'soil-temperature',
      minSoilTempC: 5,
      frostFree: true,
      rains: true,
    })
  })

  it('gives a perennial a dated window in place of "no thermal data"', async () => {
    const moringa = need(await catalogPromise, 'moringa')
    const calendar = at(moringa)
    expect(calendar.feasibility.kind).toBe('fits')
    expect(calendar.plantings[0]?.method).toBe('transplant-out')
    expect(calendar.plantings[0]?.basis.kind).toBe('soil-temperature')
    expect(calendar.harvest.basis.kind).toBe('catalog-window')
  })

  it('closes the window on a bed too dark for the crop, as a light limit', async () => {
    const tomato = need(await catalogPromise, 'tomato')
    expect(at(tomato, 0.6).feasibility.kind).toBe('light-limited')
  })

  it("says how the dates were made and that the rains aren't modeled", async () => {
    const calendar = at(need(await catalogPromise, 'tomato'))
    expect(calendar.notes).toContain(FROST_FREE_NOTE)
    expect(calendar.notes).not.toContain(CALENDAR_PROVENANCE_NOTE)
    // Pune's October also sits above its monthly mean, so the named run runs through it
    expect(calendar.notes).toContain(
      "The rains here fall mostly in June to October. This calendar doesn't model them, so sow with the rains as local practice says",
    )
    // Amherst's rain is even through the year, so it gets no such sentence
    expect(wetSeasonNote(siteFixture().normals.monthlyPrecipMm)).toBeNull()
  })

  it('gives every crop in the catalog a window in a bright bed', async () => {
    const barren = (await catalogPromise).filter((crop) => at(crop).plantings.length === 0)
    expect(barren.map((crop) => crop.id)).toEqual([])
  })
})

/**
 * Nairobi has two rainy seasons, long rains March to May and short rains October/November to
 * December, and a rule keyed to the single wettest run of months would never name the second one
 */
describe('wetSeasonNote', () => {
  it("names both of a bimodal climate's rainy seasons, in calendar order", () => {
    expect(wetSeasonNote([50, 40, 90, 200, 150, 30, 15, 20, 25, 50, 150, 90])).toBe(
      "The rains here fall mostly in March to May and November to December. This calendar doesn't model them, so sow with the rains as local practice says",
    )
  })

  it('names no season where the months above the mean hold under 70% of the rain', () => {
    // seven months above the mean, holding 68% of the year's rain: too diffuse to call a season
    expect(wetSeasonNote([90, 90, 90, 90, 90, 90, 90, 60, 60, 60, 60, 60])).toBeNull()
  })
})

/**
 * A frost-free site's year-round window starts on the coldest month by default, which for
 * Nairobi is July, deep in its cool dry season, while its rains fall mostly March to May and
 * November to December. Where a wet season is named, the window starts there instead, at the
 * wetter of the two, watered or not: the coolest safe day the soil offers is worth less than the
 * day the rains actually start
 */
describe('a frost-free site whose year-round window follows the rains', () => {
  const nairobiLike = (): ReturnType<typeof frostFreeSiteFixture> =>
    frostFreeSiteFixture({
      normals: {
        ...frostFreeSiteFixture().normals,
        monthlyPrecipMm: [20, 20, 120, 200, 150, 20, 10, 10, 15, 20, 90, 65].map(
          (v) => v as Millimeters,
        ),
      },
    })

  it('starts the field window on March 1, the wetter of two named rainy seasons, and still spans the year', async () => {
    const site = nairobiLike()
    expect(wetSeasonNote(site.normals.monthlyPrecipMm)).toBe(
      "The rains here fall mostly in March to May and November to December. This calendar doesn't model them, so sow with the rains as local practice says",
    )
    const lettuce = need(await catalogPromise, 'lettuce-leaf')
    const light = bedLightFixture('bed-a', 0, 36, site.normals.monthlyMeanDliMolM2Day)
    const calendar = cropCalendar({ crop: lettuce, site, light, percentile: 20 })
    const window = calendar.plantings[0]
    if (window === undefined) throw new Error('no sowing window')
    // March 1 is day 60
    expect(window.recommended).toBe(60)
    expect(window.earliest).toBe(60)
    expect(window.latest).toBe(59)
    expect(calendar.feasibility).toEqual({ kind: 'fits', slackDays: 364 })
    expect(calendar.notes).toContain(
      'The rains here fall mostly in March to May and November to December, and the sowing dates start with the March to May rains, the wettest of them',
    )
    expect(window.basis).toEqual({
      kind: 'soil-temperature',
      minSoilTempC: 5,
      frostFree: true,
      rains: true,
    })
  })

  it('keeps the coldest-month start where a frost-free site names no wet season', async () => {
    const site = frostFreeSiteFixture({
      normals: {
        ...frostFreeSiteFixture().normals,
        monthlyPrecipMm: new Array(12).fill(60).map((v) => v as Millimeters),
      },
    })
    expect(wetSeasonNote(site.normals.monthlyPrecipMm)).toBeNull()
    const lettuce = need(await catalogPromise, 'lettuce-leaf')
    const light = bedLightFixture('bed-a', 0, 36, site.normals.monthlyMeanDliMolM2Day)
    const calendar = cropCalendar({ crop: lettuce, site, light, percentile: 20 })
    const window = calendar.plantings[0]
    if (window === undefined) throw new Error('no sowing window')
    // December is the coldest month at Pune, and December 1 is day 335
    expect(window.recommended).toBe(335)
    expect(calendar.notes.some((note) => note.includes('sowing dates start with'))).toBe(false)
    expect(window.basis).toEqual({ kind: 'soil-temperature', minSoilTempC: 5, frostFree: true })
  })
})

/**
 * Melbourne: light frosts in six years of thirty, so the safest setting names a real pair that
 * wraps the year end and the usual setting names none. Read as a July 1 frost, the sentinel pair
 * would refuse tomato `season-too-short` there, since a maturity stretched over the whole-year heat
 * supply could never beat it
 */
describe('a southern site with frost in some years', () => {
  const MEANS = [20, 20, 18, 15, 12, 10, 9, 10, 12, 14, 17, 19]
  const OPEN_SKY = [40, 36, 28, 20, 14, 11, 12, 16, 22, 30, 36, 40]
  const melbourne = siteFixture({
    location: { latitudeDeg: -37.8 as DegreesLatitude, longitudeDeg: 145 as never },
    frost: [frostExceedanceCurve(dailyMinimaFixture(12, 8, true, 6, 5), 0 as Celsius, true)],
    normals: {
      ...siteFixture().normals,
      monthlyMeanTempC: MEANS.map((v) => v as Celsius),
      monthlyMeanDliMolM2Day: OPEN_SKY,
    },
    seasonGdd: seasonAtEveryLevel(3400, 1700),
  })
  const light = bedLightFixture('bed-a', 0, 36, OPEN_SKY)

  it('measures a real wrapped pair forward across the year end', async () => {
    const anchors = seasonAnchors(melbourne, 10)
    expect(anchors.frostFree).toBe(false)
    expect(anchors.lastSpringFreeze).toBeGreaterThan(anchors.firstFallFreeze)
    expect(anchors.frostFreeDays).toBe(
      forwardDays(anchors.lastSpringFreeze, anchors.firstFallFreeze),
    )
    expect(anchors.frostFreeDays).toBeGreaterThan(300)
    const calendar = cropCalendar({
      crop: need(await catalogPromise, 'tomato'),
      site: melbourne,
      light,
      percentile: 10,
    })
    expect(calendar.feasibility.kind).toBe('fits')
    const out = calendar.plantings.find((planting) => planting.method === 'transplant-out')
    // spring, south of the equator: September 1 is day 244 and November 30 day 334
    expect(out?.recommended).toBeGreaterThanOrEqual(244)
    expect(out?.recommended).toBeLessThanOrEqual(334)
  })

  it('gives tomato a spring soil-temperature window at the setting that names no frost', async () => {
    const anchors = seasonAnchors(melbourne, 20)
    expect(anchors.frostFree).toBe(true)
    expect(anchors.frostYears).toBe(6)
    const calendar = cropCalendar({
      crop: need(await catalogPromise, 'tomato'),
      site: melbourne,
      light,
      percentile: 20,
    })
    expect(calendar.feasibility.kind).toBe('fits')
    const out = calendar.plantings.find((planting) => planting.method === 'transplant-out')
    if (out === undefined) throw new Error('no transplant window')
    expect(out.basis.kind).toBe('soil-temperature')
    expect(out.recommended).toBeGreaterThanOrEqual(244)
    expect(out.recommended).toBeLessThanOrEqual(334)
    expect(forwardDays(out.recommended, calendar.harvest.start)).toBeLessThan(150)
  })
})

describe('successions and harvest', () => {
  it('spaces sowings at the catalog interval while the last still beats the frost', async () => {
    const crop = need(await catalogPromise, 'lettuce-leaf')
    const calendar = calendarFor(crop)
    const interval = crop.successionIntervalDays ?? 0
    expect(interval).toBeGreaterThan(0)
    expect(calendar.successions.length).toBeGreaterThan(1)
    for (let index = 1; index < calendar.successions.length; index += 1) {
      expect(
        forwardDays(calendar.successions[index - 1] ?? 0, calendar.successions[index] ?? 0),
      ).toBe(interval)
    }
    const anchors = seasonAnchors(siteFixture(), 20)
    const last = calendar.successions[calendar.successions.length - 1] ?? (0 as DayOfYear)
    const fieldDays =
      calendar.harvest.basis.kind === 'days-to-maturity' ? calendar.harvest.basis.backedOffDays : 0
    expect(forwardDays(last, anchors.firstFallFreeze)).toBeGreaterThanOrEqual(fieldDays)
  })

  it('returns no succession schedule for a crop that has no interval', async () => {
    const crop = need(await catalogPromise, 'tomato')
    expect(crop.successionIntervalDays).toBeNull()
    expect(successionDays(crop, 100 as DayOfYear, 200 as DayOfYear)).toEqual([])
  })

  it('cuts a tender harvest at the first autumn freeze', async () => {
    const crop = need(await catalogPromise, 'tomato')
    const calendar = calendarFor(crop)
    const anchors = seasonAnchors(siteFixture(), 20)
    expect(forwardDays(calendar.harvest.start, calendar.harvest.end)).toBeLessThanOrEqual(
      forwardDays(calendar.harvest.start, anchors.firstFallFreeze),
    )
  })
})

/**
 * Winged bean flowers once days are shorter than 12.75 hours and gives a first pod 70.5 days after
 * that (Decision Record 29). Its harvest is the later of that date and its days to maturity, both
 * counted from its sowing. Dated by maturity alone, a June 1 sowing at Phoenix was picked from
 * August 29, days before the days there first dropped under 12.75 hours on September 2
 */
describe('a short-day crop', () => {
  const miamiLocation = {
    latitudeDeg: 25.76 as DegreesLatitude,
    longitudeDeg: -80.19 as DegreesLongitude,
  }
  const lightOf = (site: ReturnType<typeof siteFixture>): ReturnType<typeof bedLightFixture> =>
    bedLightFixture('bed-a', 0, 36, site.normals.monthlyMeanDliMolM2Day)

  it('is picked from the first short days at a site with frost that the gate admits', async () => {
    const catalog = await catalogPromise
    const bean = need(catalog, 'winged-bean')
    const phoenix = hotDesertSiteFixture()
    expect(photoperiodGate(bean, phoenix, 50).passed).toBe(true)
    const calendar = cropCalendar({
      crop: bean,
      site: phoenix,
      light: lightOf(phoenix),
      percentile: 50,
    })
    // sown June 1 (day 152), the days first drop under 12.75 hours on September 2 (day 245), and
    // 70.5 days on is day 315.5, which rounds to November 12. The 77 days to maturity said day 229
    expect(sowDay(calendar)).toBe(152)
    expect(calendar.harvest.start).toBe(316)
    // the first fall freeze at the 50 percent level, day 334, ends the 45 days of picking early
    expect(calendar.harvest.end).toBe(334)
    expect(calendar.harvest.basis).toEqual({
      kind: 'day-length',
      criticalHours: 12.75,
      shortFrom: 245,
      toHarvestDays: 70.5,
      maturityDays: 77,
      latitudeDeg: 33.45,
      datedBy: 'short-days',
    })
    expect(citationsFor(calendar.harvest.basis, bean, 'open-meteo')).toEqual([
      'tribhuvan2026-winged-bean-photoperiod',
      'nakamura1989-winged-bean-okinawa',
    ])
    // a crop with no day-length figures has none to cite
    expect(citationsFor(calendar.harvest.basis, need(catalog, 'tomato'), 'open-meteo')).toEqual([])
  })

  it('waits for the run of short days that a summer sowing meets at a frost-free site', async () => {
    const bean = need(await catalogPromise, 'winged-bean')
    const miami = frostFreeSiteFixture({ location: miamiLocation })
    const calendar = cropCalendar({
      crop: bean,
      site: miami,
      light: lightOf(miami),
      percentile: 50,
    })
    // the rains name June 1 (day 152) and the run of days under 12.75 hours starts on August 24
    // (day 236), so the pod comes 84 + 70.5 days after the sowing, on day 306.5. No frost cuts the
    // 45 days of picking
    expect(sowDay(calendar)).toBe(152)
    expect(calendar.harvest.start).toBe(307)
    expect(calendar.harvest.end).toBe(352)
    expect(calendar.harvest.basis).toEqual({
      kind: 'day-length',
      criticalHours: 12.75,
      shortFrom: 236,
      toHarvestDays: 70.5,
      maturityDays: 85,
      latitudeDeg: 25.76,
      datedBy: 'short-days',
    })
  })

  it('counts from the sowing when it falls inside a run that lasts', async () => {
    const bean = need(await catalogPromise, 'winged-bean')
    const wet = frostFreeSiteFixture({ location: miamiLocation })
    // rain even through the year puts the sowing on the coldest month's first day, December 1
    // (day 335), with 141 days of the run left. The 112 days to maturity here outlast the 70.5
    const miami = frostFreeSiteFixture({
      location: miamiLocation,
      normals: {
        ...wet.normals,
        monthlyPrecipMm: new Array(12).fill(60).map((value) => value as Millimeters),
      },
    })
    const calendar = cropCalendar({
      crop: bean,
      site: miami,
      light: lightOf(miami),
      percentile: 50,
    })
    expect(sowDay(calendar)).toBe(335)
    expect(calendar.harvest.start).toBe(82)
    expect(calendar.harvest.end).toBe(127)
    expect(calendar.harvest.basis).toMatchObject({
      kind: 'day-length',
      shortFrom: 335,
      maturityDays: 112,
      datedBy: 'maturity',
    })
  })

  it('takes the later of the days to maturity and the days to a pod from the first run', async () => {
    const bean = need(await catalogPromise, 'winged-bean')
    // a June 1 sowing waits 84 days for the run that starts on day 236, then 70.5 more
    expect(shortDayHarvestLag(bean, 25.76, 152, 85)).toEqual({ lagDays: 154.5, shortFrom: 236 })
    // a sowing inside the run counts from itself, and 85 days to maturity outlast 70.5 but 60 don't
    expect(shortDayHarvestLag(bean, 25.76, 300, 85)).toEqual({ lagDays: 85, shortFrom: 300 })
    expect(shortDayHarvestLag(bean, 25.76, 300, 60)).toEqual({ lagDays: 70.5, shortFrom: 300 })
    // day 40 has 71 days of the run left and counts from itself, day 41 has 70 and waits for August
    expect(shortDayHarvestLag(bean, 25.76, 40, 85)).toEqual({ lagDays: 85, shortFrom: 40 })
    expect(shortDayHarvestLag(bean, 25.76, 41, 85)).toEqual({ lagDays: 265.5, shortFrom: 236 })
  })

  it('has no lag for a crop with no day-length figures or a site with no run long enough', async () => {
    const catalog = await catalogPromise
    expect(shortDayHarvestLag(need(catalog, 'tomato'), 25.76, 152, 85)).toBeNull()
    const bean = need(catalog, 'winged-bean')
    if (bean.photoperiod === null) throw new Error('winged bean carries no day-length figures')
    // the run at 25.76 N is 240 days long
    const tooLong = { ...bean, photoperiod: { ...bean.photoperiod, toHarvestDays: 241 } }
    expect(shortDayHarvestLag(tooLong, 25.76, 152, 85)).toBeNull()
  })

  it('gets no windows where the days shorten too late for a harvest before the freeze', async () => {
    const bean = need(await catalogPromise, 'winged-bean')
    const calendar = calendarFor(bean)
    expect(calendar.plantings).toEqual([])
    // the pod comes on day 322 (Nov 18, 71 days after the days shorten on Sep 8) and the first
    // fall freeze at the 20 percent level is day 280, so the harvest lands 42 days late
    expect(calendar.feasibility).toEqual({
      kind: 'season-too-short',
      shortfallDays: 42,
      reason: 'day-length',
    })
    expect(calendar.notes.at(-1)).toBe(
      photoperiodGate(bean, siteFixture(), 20).limiting?.explanation,
    )
    expect(calendar.notes.at(-1)).toContain('Sep 8')
    // the freeze is day 275 to 295 from the 10 to the 50 percent level
    const shortfalls = ([10, 20, 30, 40, 50] as const).map(
      (percentile) => calendarFor(bean, percentile).feasibility,
    )
    expect(shortfalls).toEqual(
      [47, 42, 37, 32, 27].map((shortfallDays) => ({
        kind: 'season-too-short',
        shortfallDays,
        reason: 'day-length',
      })),
    )
  })

  it('measures how late the harvest lands forward from the sowing across the new year', async () => {
    const bean = need(await catalogPromise, 'winged-bean')
    const openSky = [40, 36, 28, 20, 14, 11, 12, 16, 22, 30, 36, 40]
    const southern = siteFixture({
      location: { latitudeDeg: -37.8 as DegreesLatitude, longitudeDeg: 145 as DegreesLongitude },
      frost: [
        {
          ...FROST_EVERY_YEAR,
          thresholdC: 0 as Celsius,
          lastSpringFreeze: { 10: 288, 20: 283, 30: 278, 40: 273, 50: 268 } as never,
          firstFallFreeze: { 10: 100, 20: 105, 30: 110, 40: 115, 50: 120 } as never,
          frostFreeDays: { 10: 177, 20: 187, 30: 197, 40: 207, 50: 217 } as never,
        },
      ],
      normals: {
        ...siteFixture().normals,
        monthlyMeanTempC: [24, 23, 21, 17, 13, 10, 9, 10, 12, 15, 18, 22].map((v) => v as Celsius),
        monthlyMeanDliMolM2Day: openSky,
      },
      seasonGdd: seasonAtEveryLevel(5000, 3400),
    })
    const light = bedLightFixture('bed-a', 0, 36, openSky)
    // the days at 37.8 S shorten on March 3, so the pod comes on day 133 (May 13), after the new
    // year from a spring sowing and 33 to 13 days past a first fall freeze on day 100 to 120
    const calendars = ([10, 20, 30, 40, 50] as const).map((percentile) =>
      cropCalendar({ crop: bean, site: southern, light, percentile }),
    )
    expect(calendars.map((calendar) => calendar.feasibility)).toEqual(
      [33, 28, 23, 18, 13].map((shortfallDays) => ({
        kind: 'season-too-short',
        shortfallDays,
        reason: 'day-length',
      })),
    )
    expect(calendars[1]?.notes.at(-1)).toContain('Mar 3')
  })

  it('has windows exactly where the gate admits it at a site with frost', async () => {
    const bean = need(await catalogPromise, 'winged-bean')
    for (const site of [hotDesertSiteFixture(), siteFixture()])
      for (const percentile of [10, 20, 30, 40, 50] as const) {
        const calendar = cropCalendar({ crop: bean, site, light: lightOf(site), percentile })
        expect(calendar.plantings.length > 0, `${site.label} at ${String(percentile)}`).toBe(
          photoperiodGate(bean, site, percentile).passed,
        )
      }
  })

  it('leaves a frost-hardy short-day crop its window, since the frost does not end its picking', async () => {
    const bean = need(await catalogPromise, 'winged-bean')
    expect(frostHardy(bean, 0)).toBe(false)
    const hardy = { ...bean, frostOffsetDays: -14 as Days }
    expect(frostHardy(hardy, 0)).toBe(true)
    const calendar = calendarFor(hardy)
    expect(calendar.feasibility.kind).toBe('fits')
    expect(calendar.harvest.start).toBe(322)
    expect(calendar.harvest.basis.kind).toBe('day-length')
  })

  it('keeps the days to maturity of a crop with no day-length figures', async () => {
    const tomato = need(await catalogPromise, 'tomato')
    expect(tomato.photoperiod).toBeNull()
    const calendar = calendarFor(tomato)
    expect(calendar.harvest).toEqual({
      start: 212,
      end: 272,
      basis: { kind: 'days-to-maturity', backedOffDays: 80 },
    })
    expect(citationsFor(calendar.harvest.basis, tomato, 'open-meteo')).toEqual(['open-meteo'])
  })
})

describe('citations', () => {
  it("never attaches a citation the basis doesn't support", async () => {
    for (const crop of await catalogPromise) {
      const calendar = calendarFor(crop)
      for (const planting of calendar.plantings) {
        if (planting.basis.kind === 'light-window') {
          expect(planting.citations).toEqual(crop.light.dliMinMolM2Day.citations)
        } else if (planting.basis.kind === 'catalog-window') {
          expect(planting.citations).toEqual([])
        } else {
          expect(planting.citations).toEqual(['open-meteo'])
        }
      }
    }
  })
})

describe('determinism', () => {
  it('produces byte-identical calendars across runs', async () => {
    const crop = need(await catalogPromise, 'lettuce-leaf')
    expect(JSON.stringify(calendarFor(crop))).toBe(JSON.stringify(calendarFor(crop)))
  })
})
