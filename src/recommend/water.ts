import { cropLabel } from '../data/crops'
import { at, DAYS_PER_YEAR } from '../data/util'
import {
  canopyCoverFromLai,
  dailyRainfallFromNormals,
  dualKcAt,
  effectiveRootDepthM,
  millimeterBand,
  panelRainSplit,
  referenceEt,
  runWaterBalance,
  shadeBenefitStatusOf,
  shadeShortwaveFactors,
  runoffCaptureClaim,
  shadeEtMeasuredAnchor,
  shadeEtNote,
  shadeEtRelativeHalfWidth,
  siteReferenceDepletionFraction,
  siteReferenceRootDepthM,
  soilWaterCapacity,
  stageCalendarFor,
  trackerRainNote,
  type BalanceDay,
  type BalanceOptions,
} from '../data/water'
import { slopedAxisOf } from '../sim/geometry'
import { rustDailyWeatherAndMethod } from '../sim/rust-agro'
import { rainField, rainWind } from './rain'
import { banded, interval, widenBand } from '../types/band'
import type { Crop } from '../types/crop'
import type { Bed, GardenPlot } from '../types/garden'
import type { BedLight } from '../types/light'
import type { Site } from '../types/site'
import type { Fraction } from '../types/units'
import type {
  BedRain,
  BedWaterBalance,
  DailyWeather,
  Et0Method,
  PanelRainSplit,
  ReferenceEt,
  RainField,
  SoilWaterCapacity,
  StageCalendar,
} from '../types/water'
import type { TmySeries } from '../types/weather'

export interface WaterBalanceInput {
  readonly site: Site
  readonly weather: TmySeries
  readonly plot: GardenPlot
  readonly bedLight: readonly BedLight[]
  readonly catalog: readonly Crop[]
  /** The plot's rain field where the caller already holds it, the store's memo in the app */
  readonly rain?: RainField
}

interface BedCrop {
  readonly maxCanopyCover: number
  readonly heightM: number
  readonly rootDepthM: number
  readonly depletionFraction: number
  readonly calendar: StageCalendar | null
  readonly label: string
}

// a function, because the core that answers its root depth and depletion fraction isn't
// installed yet when this module loads
const referenceCrop = (): BedCrop => ({
  maxCanopyCover: 1,
  heightM: 0.12,
  rootDepthM: siteReferenceRootDepthM(),
  depletionFraction: siteReferenceDepletionFraction(),
  calendar: null,
  label: 'the FAO-56 reference grass, because this bed has no planting found in the catalog',
})

const seasonLengthDays = (sowDay: number, harvestEndDay: number): number =>
  (harvestEndDay - sowDay + DAYS_PER_YEAR) % DAYS_PER_YEAR || DAYS_PER_YEAR

const bedCropOf = (bed: Bed, catalog: readonly Crop[]): BedCrop => {
  for (const planting of bed.plantings) {
    const crop = catalog.find((entry) => entry.id === planting.cropId)
    if (crop === undefined) continue
    return {
      maxCanopyCover: canopyCoverFromLai(
        crop.footprint.leafAreaIndex,
        crop.footprint.lightExtinctionK,
      ),
      heightM: crop.footprint.heightM.typicalM,
      rootDepthM: crop.roots.maxEffectiveDepthM,
      depletionFraction: crop.roots.depletionFraction,
      calendar: stageCalendarFor(
        planting.sowDay,
        seasonLengthDays(planting.sowDay, planting.harvestEndDay),
      ),
      // named the way the rest of the app names a crop, with the botanical name kept beside it:
      // a caveat reading "crop coefficients follow Vaccinium vitis-idaea" tells a gardener nothing
      label: `${cropLabel(crop)} (${crop.taxonomy.acceptedName}), the first planting in this bed with a catalog entry`,
    }
  }
  return referenceCrop()
}

const balanceDays = (
  et0: ReferenceEt,
  rainfall: readonly number[],
  crop: BedCrop,
): readonly BalanceDay[] =>
  et0.dailyMm.map((et0Mm, day) => {
    const kc =
      crop.calendar === null
        ? null
        : dualKcAt(day, crop.calendar, crop.maxCanopyCover, crop.heightM)
    return {
      et0Mm,
      rainfallMm: at(rainfall, day),
      irrigationMm: 0,
      kcb: kc === null ? 1 : kc.basal,
      canopyCoverFraction: kc === null ? 1 : kc.canopyCoverFraction,
    }
  })

export interface WaterBalanceShared {
  readonly site: Site
  readonly days: readonly DailyWeather[]
  readonly method: Et0Method
  readonly reason: string | null
  readonly openSkyEt: ReferenceEt
  readonly rainfall: readonly number[]
  readonly catalog: readonly Crop[]
  readonly rain: RainField
  /**
   * Whether any array in the plot tracks the sun and `slopedAxisOf` finds no sloped axis for it (a
   * level single axis, a crop-favoring tracker, a dual-axis one), so `trackerRainNote` applies to
   * every bed alike
   */
  readonly anyFlatTracker: boolean
  /**
   * Whether any array in the plot tracks the sun on a sloped axis (`slopedAxisOf`), so
   * `SLOPED_TRACKER_RAIN_NOTE` applies to every bed alike
   */
  readonly anySlopedTracker: boolean
}

/** Printed for a tracker on a sloped axis, which `trackerRainNote` doesn't describe */
export const SLOPED_TRACKER_RAIN_NOTE =
  "A tracker on a sloped axis is taken to rest in rain as it's parked at night, level across its row and still sloping along its axis, so each module sheds all its rain off its low end"

const share = (value: number): string => `${Math.round(value * 100)}%`

interface PanelBalanceInputs {
  readonly crop: BedCrop
  readonly capacity: SoilWaterCapacity
  readonly split: PanelRainSplit
  readonly panelDays: readonly BalanceDay[]
  readonly options: (totalAvailableWaterMm: number, autoIrrigate: boolean) => BalanceOptions
  readonly low: number
  readonly high: number
  readonly underPanelsEt: ReferenceEt
  readonly hasBasin: boolean
}

/**
 * The steps `bedWaterBalance` and `bedShortfallMm` both need before either can run a balance under
 * the panels: the bed's own crop, its soil capacity, the rain split the panels leave it and the
 * daily series its own shade drives reference ET from. Kept in one place so the two callers read
 * the same crop, the same capacity and the same split and never drift apart
 */
const panelBalanceInputs = (
  shared: WaterBalanceShared,
  bed: Bed,
  light: BedLight | null,
  rain: BedRain,
): PanelBalanceInputs => {
  const monthlyRsr = light === null ? new Array<number>(12).fill(0) : [...light.monthlyRsr]
  const crop = bedCropOf(bed, shared.catalog)
  const capacity = soilWaterCapacity(
    bed.soil.textureClass,
    effectiveRootDepthM(crop.rootDepthM, bed.soil.effectiveDepthM),
  )
  const hasBasin = bed.waterHarvesting.length > 0
  const split = panelRainSplit(rain, hasBasin)
  const underPanelsEt = referenceEt(
    shared.days,
    shared.method,
    shared.reason,
    shadeShortwaveFactors(monthlyRsr),
  )
  const reaching = split.reachingBedFraction + split.dripMultiple
  const panelDays = balanceDays(
    underPanelsEt,
    shared.rainfall.map((millimeters) => millimeters * reaching),
    crop,
  )
  const options = (totalAvailableWaterMm: number, autoIrrigate: boolean): BalanceOptions => ({
    totalAvailableWaterMm,
    depletionFraction: crop.depletionFraction,
    totalEvaporableMm: capacity.totalEvaporableMm,
    readilyEvaporableMm: capacity.readilyEvaporableMm,
    autoIrrigate,
  })
  return {
    crop,
    capacity,
    split,
    panelDays,
    options,
    low: capacity.totalAvailableWaterMm.lower,
    high: capacity.totalAvailableWaterMm.upper,
    underPanelsEt,
    hasBasin,
  }
}

/**
 * One bed, one year, FAO-56 dual coefficient, run twice: open sky and under the
 * array. Panels enter through the shortwave term of reference ET and through
 * the rain split, and every band is the soil's own available-water range
 */
export const bedWaterBalance = (
  shared: WaterBalanceShared,
  bed: Bed,
  light: BedLight | null,
  rain?: BedRain,
): BedWaterBalance => {
  const resolvedRain: BedRain = rain ??
    shared.rain.beds.find((entry) => entry.bedId === bed.id) ?? {
      bedId: bed.id,
      shelteredFraction: 0 as Fraction,
      dripMultiple: 0,
      crossings: [],
    }
  const { crop, capacity, split, panelDays, options, low, high, underPanelsEt, hasBasin } =
    panelBalanceInputs(shared, bed, light, resolvedRain)
  const capture = hasBasin ? runoffCaptureClaim().value.basin : runoffCaptureClaim().value.plainBed
  const openDays = balanceDays(shared.openSkyEt, shared.rainfall, crop)
  const irrigation = (days: readonly BalanceDay[], totalAvailableWaterMm: number): number =>
    runWaterBalance(days, options(totalAvailableWaterMm, true)).irrigationMm
  const bandNote = `Available water for a ${capacity.texture} spans ${low.toFixed(0)} to ${high.toFixed(0)} mm in this root zone, and that range is the whole width of this band`

  const openSky = runWaterBalance(openDays, options((low + high) / 2, false))
  const underPanels = runWaterBalance(panelDays, options((low + high) / 2, false))
  const saving =
    openSky.cropEtMm <= 0 ? 0 : Math.max(1 - underPanels.cropEtMm / openSky.cropEtMm, 0)

  // rows of two arrays can share a number and a count and then read the same, and the list prints
  // each sentence once
  const crossingNotes =
    split.crossings.length > 0
      ? [
          ...new Set(
            split.crossings.map((crossing) =>
              crossing.acrossRow
                ? `Row ${crossing.rowIndex + 1} of ${crossing.rowCount} sheds its rain off the low end of each module, in strips that cross this bed. Those strips get water equal to ${resolvedRain.dripMultiple.toFixed(1)} times what falls on the bed itself, and the bed keeps ${share(capture)} of it. Mulch them and keep seedlings a hand's width back from them`
                : `Row ${crossing.rowIndex + 1} of ${crossing.rowCount} sheds its rain along this bed's ${crossing.side} edge. It lands in a strip ${crossing.stripWidthM.toFixed(1)} m wide, given this site's wind when it rains. That strip gets water equal to ${resolvedRain.dripMultiple.toFixed(1)} times what falls on the bed itself, and the bed keeps ${share(capture)} of it. Mulch the strip and keep seedlings a hand's width back from it`,
            ),
          ),
        ]
      : ['No panel sheds its rain onto this bed']

  return {
    bedId: bed.id,
    capacity,
    rain: split,
    openSky,
    underPanels,
    openSkyEt0Mm: shared.openSkyEt.annualMm,
    underPanelsEt0Mm: underPanelsEt.annualMm,
    irrigationOpenSkyMm: millimeterBand(
      irrigation(openDays, low),
      irrigation(openDays, high),
      bandNote,
    ),
    irrigationUnderPanelsMm: millimeterBand(
      irrigation(panelDays, low),
      irrigation(panelDays, high),
      bandNote,
    ),
    evapotranspirationSaving: widenBand(
      banded(interval(saving as Fraction, saving as Fraction), 0.8, 'range', 'soil-water', []),
      {
        source: 'soil-water',
        halfWidthFraction: shadeEtRelativeHalfWidth() as Fraction,
        note: shadeEtMeasuredAnchor(),
      },
    ),
    shadeBenefit: shadeBenefitStatusOf(shared.site.waterLimitation),
    method: shared.method,
    notes: [
      `Crop coefficients follow ${crop.label}`,
      ...crossingNotes,
      ...(shared.anyFlatTracker ? [trackerRainNote()] : []),
      ...(shared.anySlopedTracker ? [SLOPED_TRACKER_RAIN_NOTE] : []),
      shadeEtNote(),
    ],
  }
}

/**
 * One bed's own under-panels deficit, in millimeters, at the mid capacity with no auto irrigation:
 * the same figure `bedWaterBalance` reports as `underPanels.deficitMm`, without the five other
 * balance runs it also does for the open-sky side and the low and high bands. The layout search's
 * slide reads this many times over per candidate footprint, and the open-sky run and the bands are
 * what it leaves out
 */
export const bedShortfallMm = (
  shared: WaterBalanceShared,
  bed: Bed,
  light: BedLight | null,
  rain: BedRain,
): number => {
  const { panelDays, options, low, high } = panelBalanceInputs(shared, bed, light, rain)
  return runWaterBalance(panelDays, options((low + high) / 2, false)).deficitMm
}

/**
 * The pieces every bed's own balance in the plot shares: one weather-to-days pass, one open-sky
 * reference ET and one rain field, built once per plot for `bedWaterBalance` to read for each bed
 * in turn
 */
export const waterBalanceShared = (input: WaterBalanceInput): WaterBalanceShared => {
  // the year crosses into the core once for both its days and the method it supports
  const { days, method, reason } = rustDailyWeatherAndMethod(
    input.weather,
    input.site.location.latitudeDeg,
    input.site.elevationM,
  )
  return {
    site: input.site,
    days,
    method,
    reason,
    openSkyEt: referenceEt(days, method, reason, null),
    rainfall: dailyRainfallFromNormals(input.site.normals.monthlyPrecipMm),
    catalog: input.catalog,
    rain: input.rain ?? rainField(input.plot, rainWind(input.weather)),
    anyFlatTracker: input.plot.arrays.some(
      (array) => array.tracker.mode !== 'fixed' && slopedAxisOf(array.tracker) === null,
    ),
    anySlopedTracker: input.plot.arrays.some((array) => slopedAxisOf(array.tracker) !== null),
  }
}

export const waterBalances = (input: WaterBalanceInput): readonly BedWaterBalance[] => {
  const shared = waterBalanceShared(input)
  return input.plot.beds.map((bed) =>
    bedWaterBalance(shared, bed, input.bedLight.find((entry) => entry.bedId === bed.id) ?? null),
  )
}
