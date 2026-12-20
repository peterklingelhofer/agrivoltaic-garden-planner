import { describe, expect, it } from 'bun:test'
import { loadCropCatalog } from '../data/crops'
import {
  shadeBenefitScale,
  shadeBenefitStatusOf,
  shadeEtNote,
  trackerRainNote,
  waterLimitedIndex,
} from '../data/water'
import { cosDeg } from '../sim/math'
import { DEFAULT_ROW_GEOMETRY, makeArray } from '../state/defaults'
import { polygonOf, rectangleRing, vec2 } from '../state/geom'
import type { Crop } from '../types/crop'
import type { Planting } from '../types/garden'
import type { ArrayId, BedId, CropId, PlantingId } from '../types/ids'
import type { PvArray } from '../types/pv'
import type { Site } from '../types/site'
import { degrees, type DayOfYear, type Fraction, type Meters } from '../types/units'
import type { BedRain } from '../types/water'
import { bedFixture, bedLightFixture, plotFixture, siteFixture, tmyFixture } from './testkit'
import {
  bedShortfallMm,
  bedWaterBalance,
  SLOPED_TRACKER_RAIN_NOTE,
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

  it('writes the strips that cross the bed where the modules shed across the row, and the bed edge where they shed along it', () => {
    const bed = bedFixture('bed-a')
    const light = bedLightFixture('bed-a', 0.3)
    const shared = waterBalanceShared({
      site: siteFixture(),
      weather: tmyFixture(),
      plot: plotFixture([bed]),
      bedLight: [light],
      catalog: [],
    })
    const rainWith = (acrossRow: boolean): BedRain => ({
      bedId: bed.id,
      shelteredFraction: 0.4 as Fraction,
      dripMultiple: 0.9,
      crossings: [
        {
          arrayId: 'array-1' as ArrayId,
          rowIndex: 0,
          rowCount: 3,
          side: 'east',
          stripWidthM: 6.6 as Meters,
          acrossRow,
        },
      ],
    })
    // a plain bed keeps half of the strip's water
    const across =
      "Row 1 of 3 sheds its rain off the low end of each module, in strips that cross this bed. Those strips get water equal to 0.9 times what falls on the bed itself, and the bed keeps 50% of it. Mulch them and keep seedlings a hand's width back from them"
    const along =
      "Row 1 of 3 sheds its rain along this bed's east edge. It lands in a strip 6.6 m wide, given this site's wind when it rains. That strip gets water equal to 0.9 times what falls on the bed itself, and the bed keeps 50% of it. Mulch the strip and keep seedlings a hand's width back from it"

    const acrossNotes = bedWaterBalance(shared, bed, light, rainWith(true)).notes
    expect(acrossNotes).toContain(across)
    expect(acrossNotes).not.toContain(along)

    const alongNotes = bedWaterBalance(shared, bed, light, rainWith(false)).notes
    expect(alongNotes).toContain(along)
    expect(alongNotes).not.toContain(across)

    // rows of two arrays with one number and one count read the same, so the notes hold that
    // sentence once
    const [row] = rainWith(true).crossings
    if (row === undefined) throw new Error('no crossing')
    const twoAcross: BedRain = {
      ...rainWith(true),
      crossings: [row, { ...row, arrayId: 'array-2' as ArrayId }],
    }
    const twoAcrossNotes = bedWaterBalance(shared, bed, light, twoAcross).notes
    expect(twoAcrossNotes.filter((note) => note === across).length).toBe(1)

    // two rows that shed along it name different edges, so both sentences stay
    const eastAndWest: BedRain = {
      ...rainWith(false),
      crossings: [
        { ...row, acrossRow: false },
        { ...row, acrossRow: false, side: 'west' },
      ],
    }
    const alongSentences = bedWaterBalance(shared, bed, light, eastAndWest).notes.filter((note) =>
      note.startsWith('Row 1 of 3 sheds its rain along'),
    )
    expect(alongSentences.length).toBe(2)
    expect(new Set(alongSentences).size).toBe(2)
  })

  it('writes the flat-tracker note for a tracker on a level axis and its own note for one on a sloped axis', () => {
    const axis = { axisAzimuthDeg: degrees(90), maxRotationDeg: degrees(60), backtracking: false }
    const level = makeArray(1, {
      tracker: { mode: 'single-axis-horizontal-ns', axisTiltDeg: degrees(0), ...axis },
    })
    const sloped = makeArray(2, {
      tracker: { mode: 'single-axis-tilted', axisTiltDeg: degrees(20), ...axis },
    })
    const levelModeSloped = makeArray(4, {
      tracker: { mode: 'single-axis-horizontal-ns', axisTiltDeg: degrees(15), ...axis },
    })
    const dual = makeArray(5, {
      tracker: { mode: 'dual-axis', maxRotationDeg: degrees(60), minElevationDeg: degrees(5) },
    })
    const favoring = makeArray(3, {
      tracker: {
        mode: 'single-axis-crop-favoring',
        axisTiltDeg: degrees(20),
        trackFromSolarHour: 11,
        trackUntilSolarHour: 15,
        ...axis,
      },
    })
    const notesOf = (arrays: readonly PvArray[]): readonly string[] => {
      const balance = waterBalances({
        site: siteFixture(),
        weather: tmyFixture(),
        plot: { ...plotFixture([bedFixture('bed-a')]), arrays },
        bedLight: [bedLightFixture('bed-a', 0.3)],
        catalog: [],
      })[0]
      if (balance === undefined) throw new Error('no balance')
      return balance.notes
    }
    const carried = (arrays: readonly PvArray[]) => {
      const notes = notesOf(arrays)
      return {
        flat: notes.includes(trackerRainNote()),
        sloped: notes.includes(SLOPED_TRACKER_RAIN_NOTE),
      }
    }

    expect(carried([makeArray(1)])).toEqual({ flat: false, sloped: false })
    expect(carried([level])).toEqual({ flat: true, sloped: false })
    expect(carried([sloped])).toEqual({ flat: false, sloped: true })
    expect(carried([level, sloped])).toEqual({ flat: true, sloped: true })
    // a crop-favoring tracker is posed level whatever tilt it stores, so it rests flat
    expect(carried([favoring])).toEqual({ flat: true, sloped: false })
    expect(carried([dual])).toEqual({ flat: true, sloped: false })
    // the pose slopes any single axis that stores a tilt, whichever of the two modes names it
    expect(carried([levelModeSloped])).toEqual({ flat: false, sloped: true })

    // on one plot the flat note comes first, the sloped note right after it, both ahead of the ET note
    const both = notesOf([level, sloped])
    const flatAt = both.indexOf(trackerRainNote())
    expect(both[flatAt + 1]).toBe(SLOPED_TRACKER_RAIN_NOTE)
    expect(both[flatAt + 2]).toBe(shadeEtNote())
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
