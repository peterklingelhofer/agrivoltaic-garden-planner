/**
 * The FAO-56 water balance, under the names the app's callers have always used.
 *
 * Each body is one call into the Rust core: `crates/agv-agro/src/water/`, reached through
 * `src/sim/rust-agro.ts`, is the one implementation. The fixed values are functions over the one
 * `water_constants` answer, because a module-scope constant is read when the module loads, before
 * the core is installed. `windSpeedAt2m` and `TMY_WIND_HEIGHT_M` are the exception, kept in
 * TypeScript for the rain stage's inner loop
 */

import {
  rustCanopyCoverFromLai,
  rustDailyRainfallFromNormals,
  rustDescribeWaterLimitation,
  rustDualKcAt,
  rustEffectiveRootDepthM,
  rustExtraterrestrialRadiationMjM2Day,
  rustMillimeterBand,
  rustPanelRainSplit,
  rustReferenceEt,
  rustRunWaterBalance,
  rustShadeBenefitScale,
  rustShadeBenefitStatusOf,
  rustShadeShortwaveFactors,
  rustSoilWaterCapacity,
  rustStageCalendarFor,
  rustWaterConstants,
  rustWaterLimitationOf,
} from '../sim/rust-agro'
import type { WaterConstants } from '../sim/rust-agro'
import type { Banded } from '../types/band'
import type { SoilTexture } from '../types/site'
import type { Millimeters } from '../types/units'
import type {
  BalanceDay,
  BalanceOptions,
  BedRain,
  DailyWeather,
  DualKc,
  Et0Method,
  PanelRainSplit,
  ReferenceEt,
  ShadeBenefitStatus,
  SoilWaterCapacity,
  StageCalendar,
  WaterBalanceRun,
  WaterLimitation,
  WaterLimitationInput,
} from '../types/water'

export type { BalanceDay, BalanceOptions, WaterLimitationInput }

/**
 * Open-Meteo, PVGIS and NASA POWER report wind at 10 m, so FAO-56's log
 * profile in `windSpeedAt2m` brings it down to 2 m from here. The NSRDB's
 * wind is MERRA-2 reanalysis at 2 m and is scaled up to this height at
 * ingest, in tmy.ts's `normalizeWeather`, so every source lands on the same
 * convention before it reaches this constant
 */
export const TMY_WIND_HEIGHT_M = 10

/**
 * FAO-56 equation 47, the log wind profile brought down to 2 m, and the one function here that
 * still computes in TypeScript. `windAtHeightMS` in `src/recommend/rain.ts` calls it at every step
 * of a drip's fall, where a call through the core costs about 0.6 us against 0.01 us, so the rain
 * stage's port takes it into the Rust with that loop. Until then `src/data/water-parity.test.ts`
 * holds it and `TMY_WIND_HEIGHT_M`, a constant beside it for the same loop and for the module-load
 * read in `src/data/tmy.ts`, to the Rust's
 */
export const windSpeedAt2m = (speedMS: number, heightM: number): number =>
  heightM === 2 ? speedMS : (speedMS * 4.87) / Math.log(67.8 * heightM - 5.42)

export const extraterrestrialRadiationMjM2Day = (latitudeDeg: number, dayIndex: number): number =>
  rustExtraterrestrialRadiationMjM2Day(latitudeDeg, dayIndex)

/**
 * Annual reference ET. `shortwaveFactorByMonth` carries the share of open-sky
 * shortwave still reaching the ground in each month, which is how panel shade
 * enters the water balance
 */
export const referenceEt = (
  days: readonly DailyWeather[],
  method: Et0Method,
  fallbackReason: string | null,
  shortwaveFactorByMonth: readonly number[] | null,
): ReferenceEt => rustReferenceEt(days, method, fallbackReason, shortwaveFactorByMonth)

/**
 * FAO-56 tabulates these by texture class but the endpoints were NOT checked against the primary
 * text, so they ship uncited, since a real source beside them would read as verification
 */
export const textureWaterClaim = (): WaterConstants['textureWaterClaim'] =>
  rustWaterConstants().textureWaterClaim

export const soilWaterCapacity = (texture: SoilTexture, rootDepthM: number): SoilWaterCapacity =>
  rustSoilWaterCapacity(texture, rootDepthM)

/** FAO-56 rooting depths are for deep, well-managed soils. A shallow bed truncates them */
export const effectiveRootDepthM = (potentialM: number, soilDepthM: number): number =>
  rustEffectiveRootDepthM(potentialM, soilDepthM)

/**
 * FAO-56 Table 11 tabulates stage lengths per crop and per climate. The crop
 * catalog carries none of them, so a planting's sow-to-harvest span is split
 * on a generic four-stage shape instead
 */
export const stageSplitClaim = (): WaterConstants['stageSplitClaim'] =>
  rustWaterConstants().stageSplitClaim

export const stageCalendarFor = (plantingDay: number, seasonDays: number): StageCalendar =>
  rustStageCalendarFor(plantingDay, seasonDays)

/**
 * FAO-56 chapter 9 (allen1998-fao56) derives the basal coefficient from ground cover and
 * height. Its equation 97 turns leaf area index into effective
 * cover as 1 - exp(-0.7 LAI), with one extinction coefficient for every crop, and equation 98
 * raises the cover to 1 / (1 + h) before scaling the coefficient. This function is the cover
 * term of equation 97 with the catalog's per-habit `lightExtinctionK` in place of FAO-56's
 * 0.7, and `dualKcAt` applies equation 98's exponent to it. The habit values are this app's
 * own and are declared unsourced in `HABIT_CANOPY_CLAIM` (`catalog/schema.ts`), so no crop
 * coefficient is invented here and the one departure from FAO-56 is on the ledger
 */
export const canopyCoverFromLai = (leafAreaIndex: number, extinctionK: number): number =>
  rustCanopyCoverFromLai(leafAreaIndex, extinctionK)

export const dualKcAt = (
  dayIndex: number,
  calendar: StageCalendar,
  maxCanopyCover: number,
  heightM: number,
): DualKc => rustDualKcAt(dayIndex, calendar, maxCanopyCover, heightM)

/**
 * FAO-56 dual-coefficient root-zone balance. Depletion is tracked against total
 * available water, evaporation against a separate surface layer, and the water
 * stress coefficient Ks throttles transpiration once depletion passes the
 * readily available fraction p
 */
export const runWaterBalance = (
  days: readonly BalanceDay[],
  options: BalanceOptions,
): WaterBalanceRun => rustRunWaterBalance(days, options)

export const dailyRainfallFromNormals = (monthlyPrecipMm: readonly number[]): readonly number[] =>
  rustDailyRainfallFromNormals(monthlyPrecipMm)

/** A reference rooting depth for the site-level index, in the FAO-56 vegetable band */
export const siteReferenceRootDepthM = (): number => rustWaterConstants().siteReferenceRootDepthM
export const siteReferenceDepletionFraction = (): number =>
  rustWaterConstants().siteReferenceDepletionFraction

/**
 * A boolean gate at an aridity index of 0.65 fires where rainfall covers under 65 percent of
 * reference demand. The graded index is the season deficit fraction, so the same site sits near
 * 0.35 and the two agree at the boundary
 */
export const waterLimitedIndex = (): number => rustWaterConstants().waterLimitedIndex

export const waterLimitationOf = (input: WaterLimitationInput): WaterLimitation =>
  rustWaterLimitationOf(input)

export const et0MethodLabel = (): WaterConstants['et0MethodLabel'] =>
  rustWaterConstants().et0MethodLabel

/**
 * The graded form of the water-limitation gate in Decision Record 6. `waterLimitedIndex` is the
 * foot of the ramp, so no site at or below it can earn a bonus, and the scale then rises
 * continuously to one where rainfall covers none of season demand. An arid site sits high on the
 * ramp, a temperate garden at its foot.
 *
 * It asks for the index alone, so a surface holding a year's index without the
 * whole limitation behind it (a season's `YearSummary`) can ask this same
 * question
 */
export const shadeBenefitScale = (limitation: Pick<WaterLimitation, 'index'>): number =>
  rustShadeBenefitScale(limitation)

export const shadeBenefitStatusOf = (limitation: WaterLimitation): ShadeBenefitStatus =>
  rustShadeBenefitStatusOf(limitation)

/**
 * The verdict is the readout's value, and the note under it is the index, its band and the two
 * totals it comes from. The band's label comes from the caller, which names the interval kind
 * (src/ui/format.ts). The ET0 method isn't repeated here: the readout beside this one names it
 */
export const describeWaterLimitation = (
  limitation: WaterLimitation,
  bandLabel: string,
): { readonly verdict: string; readonly note: string } =>
  rustDescribeWaterLimitation(limitation, bandLabel)

/**
 * The soil-moisture and air-temperature responses
 * flip sign between arid and temperate sites, and frost, dew and wind shelter
 * have no quantified figure anywhere in the corpus
 */
export const unquantifiedMicroclimateCaveat = (): string =>
  rustWaterConstants().unquantifiedMicroclimateCaveat

export const shadeEtNote = (): string => rustWaterConstants().shadeEtNote

export const shadeEtMeasuredAnchor = (): string => rustWaterConstants().shadeEtMeasuredAnchor

/**
 * Marrou et al. 2013 measured 10 to 30 percent less actual evapotranspiration
 * about a 20 percent center, so the modeled saving carries a relative half
 * width of half its own size
 */
export const shadeEtRelativeHalfWidth = (): number => rustWaterConstants().shadeEtRelativeHalfWidth

export const shadeShortwaveFactors = (monthlyRsr: readonly number[]): readonly number[] =>
  rustShadeShortwaveFactors(monthlyRsr)

export const runoffCaptureClaim = (): WaterConstants['runoffCaptureClaim'] =>
  rustWaterConstants().runoffCaptureClaim

export const rainShadowCaveat = (): string => rustWaterConstants().rainShadowCaveat

export const trackerRainNote = (): string => rustWaterConstants().trackerRainNote

export const panelRainSplit = (rain: BedRain, hasBasin: boolean): PanelRainSplit =>
  rustPanelRainSplit(rain, hasBasin)

export const millimeterBand = (low: number, high: number, note: string): Banded<Millimeters> =>
  rustMillimeterBand(low, high, note)
