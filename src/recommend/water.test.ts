import { describe, expect, it } from 'bun:test'
import { loadCropCatalog } from '../data/crops'
import { shadeBenefitScale, shadeBenefitStatusOf, waterLimitedIndex } from '../data/water'
import { cosDeg } from '../sim/math'
import { DEFAULT_ROW_GEOMETRY, makeArray } from '../state/defaults'
import { polygonOf, rectangleRing, vec2 } from '../state/geom'
import type { Crop } from '../types/crop'
import type { Planting } from '../types/garden'
import type { BedId, CropId, PlantingId } from '../types/ids'
import type { Site } from '../types/site'
import type { DayOfYear, Fraction } from '../types/units'
import type { BedRain } from '../types/water'
import { bedFixture, bedLightFixture, plotFixture, siteFixture, tmyFixture } from './testkit'
import {
  bedShortfallMm,
  bedWaterBalance,
  waterBalanceShared,
  waterBalances,
  type WaterBalanceShared,
} from './water'

// A south-facing fixed row, one row deep, at the tracker's default 25 degree tilt: the low edge
// (the drip line) sits this far south of the row's own centerline
const ROW_HALF_SPAN_M = (DEFAULT_ROW_GEOMETRY.collectorWidthM * cosDeg(25)) / 2

const catalogPromise = loadCropCatalog()

const at = (index: number, overrides: Partial<Site> = {}): Site =>
  siteFixture({
    ...overrides,
    waterLimitation: {
      ...siteFixture().waterLimitation,
      index: index as Fraction,
      limited: index >= waterLimitedIndex(),
    },
  })

const TEMPERATE = 0.2
const SEMI_ARID = 0.5
const ARID = 0.8

const planting = (cropId: string): Planting => ({
  id: 'planting-1' as PlantingId,
  bedId: 'bed-a' as BedId,
  cropId: cropId as CropId,
  cultivarId: null,
  role: 'target-crop',
  tier: 'herb-ground',
  sowDay: 120 as DayOfYear,
  harvestStartDay: 200 as DayOfYear,
  harvestEndDay: 240 as DayOfYear,
  plantCount: 12,
})

describe('graded shade-benefit scale', () => {
  it('keeps the old boolean threshold as the foot of a continuous ramp', () => {
    expect(shadeBenefitScale(at(TEMPERATE).waterLimitation)).toBe(0)
    expect(shadeBenefitScale(at(waterLimitedIndex()).waterLimitation)).toBe(0)
    expect(shadeBenefitScale(at(SEMI_ARID).waterLimitation)).toBeGreaterThan(0)
    expect(shadeBenefitScale(at(ARID).waterLimitation)).toBeGreaterThan(
      shadeBenefitScale(at(SEMI_ARID).waterLimitation),
    )
    expect(shadeBenefitScale(at(1).waterLimitation)).toBe(1)
  })

  it('says why a well-watered garden earns nothing', () => {
    const temperate = shadeBenefitStatusOf(at(TEMPERATE).waterLimitation)
    expect(temperate.active).toBe(false)
    expect(temperate.scale).toBe(0)
    expect(temperate.reason).toMatch(/Barron-Gafford/)
    expect(shadeBenefitStatusOf(at(ARID).waterLimitation).active).toBe(true)
  })

  // the water pane prints "at N% of its maximum" itself, right before the reason
  it('leaves the share of the maximum out of an active reason', () => {
    const arid = shadeBenefitStatusOf(at(ARID).waterLimitation)
    expect(arid.active).toBe(true)
    expect(arid.reason).not.toContain('of its maximum')
  })
})

describe('per-bed water balance', () => {
  const run = (bed = bedFixture('bed-a'), catalog: readonly Crop[] = [], humid = true) =>
    waterBalances({
      site: siteFixture(),
      weather: tmyFixture(humid),
      plot: plotFixture([bed]),
      bedLight: [bedLightFixture('bed-a', 0.3)],
      catalog,
    })

  it('runs one balance per bed and shades reference ET', () => {
    const balances = run()
    expect(balances.length).toBe(1)
    const balance = balances[0]
    if (balance === undefined) throw new Error('no balance')
    expect(balance.bedId as string).toBe('bed-a')
    expect(balance.method).toBe('fao56-penman-monteith')
    expect(balance.openSkyEt0Mm).toBeGreaterThan(0)
    expect(balance.underPanelsEt0Mm).toBeLessThan(balance.openSkyEt0Mm)
    expect(balance.notes.some((note) => note.includes('reference grass'))).toBe(true)
  })

  it('reads a high sheltered fraction for a bed a row stands over', () => {
    const center = vec2(2, 2)
    const bed = bedFixture('bed-a', { footprint: polygonOf(rectangleRing(center, 2, 1)) })
    const array = makeArray(1, {
      geometry: { ...DEFAULT_ROW_GEOMETRY, rowCount: 1, originM: center },
    })
    const balances = waterBalances({
      site: siteFixture(),
      weather: tmyFixture(),
      plot: { ...plotFixture([bed]), arrays: [array] },
      bedLight: [bedLightFixture('bed-a', 0.3)],
      catalog: [],
    })
    const balance = balances[0]
    if (balance === undefined) throw new Error('no balance')
    expect(balance.rain.interceptedFraction).toBeGreaterThan(0.9)
  })

  it('reports the saving as a band whose width is the measured spread', () => {
    const balance = run()[0]
    if (balance === undefined) throw new Error('no balance')
    const saving = balance.evapotranspirationSaving
    expect(saving.interval.lower).toBeGreaterThan(0)
    expect(saving.interval.upper).toBeGreaterThan(saving.interval.lower)
    expect(saving.contributions.length).toBeGreaterThan(0)
    expect(balance.irrigationOpenSkyMm.interval.upper).toBeGreaterThanOrEqual(
      balance.irrigationOpenSkyMm.interval.lower,
    )
  })

  it('irrigates least with a basin on the drip strip, less again without one, most with no strip at all', () => {
    const array = makeArray(1, {
      geometry: { ...DEFAULT_ROW_GEOMETRY, rowCount: 1, originM: vec2(10, 10) },
    })
    const lowEdgeY = 10 - ROW_HALF_SPAN_M
    // north edge half a meter past the low edge, comfortably past the strip's wind-widened width
    const stripFootprint = polygonOf(rectangleRing(vec2(5, lowEdgeY - 1), 3, 3))
    const basinBed = bedFixture('strip-basin', {
      footprint: stripFootprint,
      waterHarvesting: [{ scale: 'micro-basin', footprint: stripFootprint }],
    })
    const plainStripBed = bedFixture('strip-no-basin', {
      footprint: polygonOf(rectangleRing(vec2(10, lowEdgeY - 1), 3, 3)),
    })
    const noStripBed = bedFixture('no-strip', {
      footprint: polygonOf(rectangleRing(vec2(10, 18), 3, 2)),
    })
    const balances = waterBalances({
      site: siteFixture(),
      weather: tmyFixture(),
      plot: { ...plotFixture([basinBed, plainStripBed, noStripBed]), arrays: [array] },
      bedLight: [
        bedLightFixture('strip-basin', 0),
        bedLightFixture('strip-no-basin', 0),
        bedLightFixture('no-strip', 0),
      ],
      catalog: [],
    })
    const basin = balances.find((balance) => (balance.bedId as string) === 'strip-basin')
    const plain = balances.find((balance) => (balance.bedId as string) === 'strip-no-basin')
    const none = balances.find((balance) => (balance.bedId as string) === 'no-strip')
    if (basin === undefined || plain === undefined || none === undefined) {
      throw new Error('no balance')
    }
    expect(basin.rain.crossings.length).toBeGreaterThan(0)
    expect(plain.rain.crossings.length).toBeGreaterThan(0)
    expect(none.rain.crossings.length).toBe(0)
    expect(basin.irrigationUnderPanelsMm.interval.lower).toBeLessThan(
      plain.irrigationUnderPanelsMm.interval.lower,
    )
    expect(plain.irrigationUnderPanelsMm.interval.lower).toBeLessThan(
      none.irrigationUnderPanelsMm.interval.lower,
    )
  })

  it('falls back to Hargreaves-Samani when the source ships no humidity or wind', () => {
    const balance = run(bedFixture('bed-a'), [], false)[0]
    if (balance === undefined) throw new Error('no balance')
    expect(balance.method).toBe('hargreaves-samani')
  })

  it('drives crop coefficients from the planting when the catalog is loaded', async () => {
    const catalog = await catalogPromise
    const bed = bedFixture('bed-a', { plantings: [planting('lettuce-leaf')] })
    const balance = run(bed, catalog)[0]
    if (balance === undefined) throw new Error('no balance')
    expect(balance.notes.some((note) => note.includes('first planting'))).toBe(true)
    expect(balance.openSky.cropEtMm).toBeGreaterThan(0)
    expect(balance.openSky.cropEtMm).toBeLessThan(balance.openSkyEt0Mm * 2)
  })
})

describe('bedShortfallMm: the deficit alone, for the search to slide beds against', () => {
  it('matches bedWaterBalance under panels, whether the rain is passed or looked up', () => {
    const bed = bedFixture('bed-a')
    const light = bedLightFixture('bed-a', 0.3)
    const base = waterBalanceShared({
      site: siteFixture(),
      weather: tmyFixture(),
      plot: plotFixture([bed]),
      bedLight: [light],
      catalog: [],
    })
    // a nonzero shelter and a nonzero drip multiple, so the shortfall exercises panelRainSplit's
    // whole shading and drip path
    const rain: BedRain = {
      bedId: bed.id,
      shelteredFraction: 0.4 as Fraction,
      dripMultiple: 1.5,
      crossings: [],
    }
    const shared: WaterBalanceShared = { ...base, rain: { ...base.rain, beds: [rain] } }

    const looked = bedWaterBalance(shared, bed, light)
    const passed = bedWaterBalance(shared, bed, light, rain)
    expect(passed).toEqual(looked)

    const shortfall = bedShortfallMm(shared, bed, light, rain)
    expect(shortfall).toBeCloseTo(passed.underPanels.deficitMm, 9)
  })
})
