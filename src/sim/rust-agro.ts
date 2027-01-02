/**
 * The crop science's calls into its Rust core, typed with the app's own shapes.
 *
 * The crop-science core, `public/agv-agro.wasm`, answers every crop-science question through one
 * export, `callJson`, with a JSON envelope. It's a file of its own, loaded after the page's first
 * paint, because that paint waits on the physics and nothing else, so every call here goes through
 * `requireAgroCore` and refuses until `ensureAgroCore` has installed it. This module is the one
 * place that writes the app's values as JSON and reads the answers back, so no caller sees a string
 * or an envelope, and a refusal arrives as a thrown `Error` carrying the Rust's own message. The
 * other side is `crates/agv-agro/src/json.rs`, which names each call after the Rust function that
 * answers it.
 *
 * A curve crosses as its group and note, and the Rust rebuilds it from the same Table S2, so a
 * request carries two strings where the whole curve would carry 72 numbers and three records.
 * `src/recommend/yield.ts` makes these calls under the names the app always used,
 * `src/recommend/yield-parity.test.ts` holds `rustLaubCurve` to the TypeScript curve it will
 * replace, and `src/sim/core-wiring.test.ts` proves `estimateYield` reaches the installed core.
 *
 * The water calls take the arguments of the functions in `src/data/water.ts` that make them, so
 * each body there is one call, and `src/sim/core-wiring.test.ts` proves `runWaterBalance` reaches
 * the installed core. `src/data/water-parity.test.ts` holds the one function water.ts still
 * computes, `windSpeedAt2m`, to `rustWindSpeedAt2m`.
 *
 * The two coarse calls, `rustPlanBed` and `rustSimulateSeason`, read the catalog, the rules and the
 * native ranges that `rustInstallStatic` handed the core once, and carry only what changes between
 * calls. So do the fine calls the TypeScript still makes one stage at a time: the design search's
 * gates, the pair engine's terms, the planting's canopy tier and the calendar's day counts. A crop
 * or a rule crosses as `{ id }` where it's the installed table's own record, and `{ whole }` where it
 * isn't, as a test's variant of a shipped crop isn't, so a fine call answers for the record the
 * caller holds. The calls that read no table, the surroundings' share and sentences, the standing,
 * a season's line and the year a choice names, cross their arguments whole.
 * `src/sim/core-wiring.test.ts` proves the plan, the season and the standing reach the installed
 * core
 */

import type { Banded, Interval, LandEquivalentRatio } from '../types/band'
import type { BedCalendar, CropCalendar } from '../types/calendar'
import type { UnsourcedCited } from '../types/cited'
import type { CompanionRule, RotationConstraint, ScorableCompanionRule } from '../types/companion'
import type { Crop, LaubCropGroup, LaubCurve, PhotoperiodTrigger } from '../types/crop'
import type { EconomyInputs, RetailPrice } from '../types/economy'
import type { Bed, CanopyTier, GardenPlot, Obstruction } from '../types/garden'
import type { BedId, CropId, RuleId } from '../types/ids'
import type { BedLight, SeasonLight } from '../types/light'
import type { OnboardingAnswers } from '../types/onboarding'
import type { PvArray } from '../types/pv'
import type {
  CropRecommendation,
  LimitingFactor,
  RecommendationSet,
  YieldCaveat,
  YieldEstimate,
} from '../types/recommend'
import type {
  OutcomeKind,
  SeasonRecord,
  SeasonReport,
  YearChoice,
  YearSummary,
} from '../types/simulation'
import type { ExceedancePercentile, Site, SoilTexture } from '../types/site'
import type { Fraction, Millimeters, Ratio } from '../types/units'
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
import type { ClosureComponent, TmySeries } from '../types/weather'
import { requireAgroCore } from './core'
import type { AgroCore } from './rust-core'
import { seriesOffsetMinutesAt } from './timezone'

/** The two fields of a curve the Rust needs to rebuild the rest. A whole `LaubCurve` is one */
export type LaubCurveKey = Pick<LaubCurve, 'group' | 'groupNote'>

/** One `estimate_yield` request as it crosses, for a caller that batches through `rustEstimateYields` */
export interface EstimateYieldRequest {
  readonly cropId: CropId
  readonly bedId: BedId
  readonly group: LaubCropGroup
  readonly groupNote: string | null
  readonly rsr: Fraction
  readonly crowdingPenalty: Fraction
  readonly waterLimited: boolean
  readonly caveats: readonly YieldCaveat[]
}

/** `LandEquivalentRatio` as JSON carries it: an object where the app holds a `Map` */
interface LandEquivalentRatioJson {
  readonly totalLer: Banded<Ratio>
  readonly partialLerByCropId: Readonly<Record<string, Banded<Ratio>>>
  readonly electricity: Banded<Ratio>
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

/**
 * The decoded JSON as one of the app's types, and the only cast in this module.
 *
 * `Banded`, `Interval` and the cited records are sealed, so that only their constructors in
 * `src/types` make them. A value decoded here never passed through those constructors: the Rust
 * in `crates/agv-agro` is the source of these shapes, built to the same rules, and the tests that
 * read a band or an estimate read the Rust's
 */
const fromRust = <O>(decoded: unknown): O => decoded as O

/**
 * One call by name: the input written as JSON, the core's answer read back, and an `err` envelope
 * thrown as an `Error` that names the call and carries the Rust's message
 */
export const agroCall = <I, O>(name: string, input: I): O => {
  const envelope: unknown = JSON.parse(requireAgroCore().callJson(name, JSON.stringify(input)))
  if (isRecord(envelope) && 'ok' in envelope) return fromRust<O>(envelope.ok)
  const message =
    isRecord(envelope) && typeof envelope.err === 'string'
      ? envelope.err
      : 'an answer with neither ok nor err'
  throw new Error(`the crop science core refused ${name}: ${message}`)
}

export const rustLaubCurve = (group: LaubCropGroup, groupNote: string | null): LaubCurve =>
  agroCall('laub_curve', { group, groupNote })

export const rustLaubRelativeYield = (
  curve: LaubCurveKey,
  rsr: Fraction,
  waterLimited: boolean,
): Banded<Fraction> =>
  agroCall('laub_relative_yield', {
    group: curve.group,
    groupNote: curve.groupNote,
    rsr,
    waterLimited,
  })

export const rustLaubCentralRelativeYield = (
  curve: LaubCurveKey,
  rsr: Fraction,
  waterLimited: boolean,
): number =>
  agroCall('laub_central_relative_yield', {
    group: curve.group,
    groupNote: curve.groupNote,
    rsr,
    waterLimited,
  })

/** `estimateYield`'s own arguments, so the TypeScript body can become this call unchanged */
export const rustEstimateYield = (
  cropId: CropId,
  bedId: BedId,
  curve: LaubCurveKey,
  rsr: Fraction,
  crowdingPenalty: Fraction,
  waterLimited: boolean,
  caveats: readonly YieldCaveat[],
): YieldEstimate =>
  agroCall<EstimateYieldRequest, YieldEstimate>('estimate_yield', {
    cropId,
    bedId,
    group: curve.group,
    groupNote: curve.groupNote,
    rsr,
    crowdingPenalty,
    waterLimited,
    caveats,
  })

/** Many estimates in one crossing, answered in the order asked */
export const rustEstimateYields = (
  requests: readonly EstimateYieldRequest[],
): readonly YieldEstimate[] => agroCall('estimate_yields', requests)

/**
 * The partial ratios come back as an object, because `JSON.stringify` writes a `Map` as `{}`, and
 * leave here as the `Map` the app's type holds. The Rust writes them sorted by crop id where the
 * TypeScript keeps the order each crop first appears
 */
export const rustLandEquivalentRatio = (
  estimates: readonly YieldEstimate[],
  energyRatio: Banded<Fraction>,
): LandEquivalentRatio => {
  const ratio = agroCall<unknown, LandEquivalentRatioJson>('land_equivalent_ratio', {
    estimates,
    energyRatio,
  })
  return { ...ratio, partialLerByCropId: new Map(Object.entries(ratio.partialLerByCropId)) }
}

/** A `LandEquivalentRatio`'s total and electricity term as bare intervals */
export interface LerIntervals {
  readonly totalLer: Interval<Ratio>
  readonly electricity: Interval<Ratio>
}

/**
 * The full ratio's two intervals and nothing else, from the same Rust sums as
 * `rustLandEquivalentRatio`. Each partial is one bed's crop band, in the order the full ratio
 * would take the estimates, so a request carries each bed's two bounds where the full one carries
 * every term and caveat, and the answer is four numbers
 */
export const rustLandEquivalentRatioIntervals = (
  partials: readonly Interval<Fraction>[],
  energy: Interval<Fraction>,
): LerIntervals => agroCall('land_equivalent_ratio_intervals', { partials, energy })

/** The shade response's fixed values, as `yield_constants` answers them */
export interface YieldConstants {
  readonly seasonalParHalfWidth: Fraction
  readonly seasonalParClaim: UnsourcedCited<Fraction>
  readonly weakEvidenceStudyCount: number
}

let constants: { readonly core: AgroCore; readonly answer: YieldConstants } | null = null

/**
 * Asked once and kept, since a built core can answer only one way. Asked again when another core
 * is installed, so a test that swaps one in reads that core's answer
 */
export const rustYieldConstants = (): YieldConstants => {
  const core = requireAgroCore()
  if (constants?.core !== core) {
    constants = {
      core,
      answer: agroCall<Record<string, never>, YieldConstants>('yield_constants', {}),
    }
  }
  return constants.answer
}

/** `HourlySeries` in `crates/agv-agro/src/water/et0.rs`: the part of a `TmySeries` the Rust reads */
export interface HourlySeries {
  readonly utcMillis: readonly number[]
  readonly ghiWM2: readonly number[]
  readonly dryBulbC: readonly number[]
  readonly dewPointC: readonly number[]
  readonly windSpeedMS: readonly number[]
  readonly pressureMb: readonly number[]
  readonly source: string
  /** Minutes east of UTC on the series' clock at each hour, daylight saving included */
  readonly offsetMinutes: readonly number[]
}

/**
 * A `TmySeries` as the Rust reads it. `JSON.stringify` writes a typed array as an object keyed by
 * index, so each column crosses as a plain array, where a `Float32Array` element widens to the same
 * double the TypeScript reads. Each hour carries the offset `seriesOffsetMinutesAt` answers for
 * it, because the time-zone database is the platform's and the Rust has none
 */
export const hourlySeriesOf = (weather: TmySeries): HourlySeries => ({
  utcMillis: Array.from(weather.utcMillis),
  ghiWM2: Array.from(weather.ghiWM2),
  dryBulbC: Array.from(weather.dryBulbC),
  dewPointC: Array.from(weather.dewPointC),
  windSpeedMS: Array.from(weather.windSpeedMS),
  pressureMb: Array.from(weather.pressureMb),
  source: weather.source,
  offsetMinutes: Array.from(weather.utcMillis, (utcMillis) =>
    seriesOffsetMinutesAt(weather, utcMillis),
  ),
})

/** The method a series supports and, for the fallback, the reason (`et0_method_for` in the crate) */
export interface Et0MethodChoice {
  readonly method: Et0Method
  readonly reason: string | null
}

/** The year's days (`daily_weather_from_tmy` in the crate) beside the method choice for the same year */
export interface DailyWeatherAndMethod extends Et0MethodChoice {
  readonly days: readonly DailyWeather[]
}

/** `describeWaterLimitation`'s answer: the readout's verdict and the note under it */
export interface WaterLimitationDescription {
  readonly verdict: string
  readonly note: string
}

/** The year's days and the method it supports, with the year sent once */
export const rustDailyWeatherAndMethod = (
  weather: TmySeries,
  latitudeDeg: number,
  elevationM: number | null,
): DailyWeatherAndMethod =>
  agroCall('daily_weather_and_method', {
    weather: hourlySeriesOf(weather),
    latitudeDeg,
    elevationM,
  })

export const rustReferenceEt = (
  days: readonly DailyWeather[],
  method: Et0Method,
  fallbackReason: string | null,
  shortwaveFactorByMonth: readonly number[] | null,
): ReferenceEt => agroCall('reference_et', { days, method, fallbackReason, shortwaveFactorByMonth })

export const rustSoilWaterCapacity = (
  texture: SoilTexture,
  rootDepthM: number,
): SoilWaterCapacity => agroCall('soil_water_capacity', { texture, rootDepthM })

export const rustEffectiveRootDepthM = (potentialM: number, soilDepthM: number): number =>
  agroCall('effective_root_depth_m', { potentialM, soilDepthM })

export const rustStageCalendarFor = (plantingDay: number, seasonDays: number): StageCalendar =>
  agroCall('stage_calendar_for', { plantingDay, seasonDays })

export const rustCanopyCoverFromLai = (leafAreaIndex: number, extinctionK: number): number =>
  agroCall('canopy_cover_from_lai', { leafAreaIndex, extinctionK })

export const rustDualKcAt = (
  dayIndex: number,
  calendar: StageCalendar,
  maxCanopyCover: number,
  heightM: number,
): DualKc => agroCall('dual_kc_at', { dayIndex, calendar, maxCanopyCover, heightM })

export const rustRunWaterBalance = (
  days: readonly BalanceDay[],
  options: BalanceOptions,
): WaterBalanceRun => agroCall('run_water_balance', { days, options })

export const rustDailyRainfallFromNormals = (
  monthlyPrecipMm: readonly number[],
): readonly number[] => agroCall('daily_rainfall_from_normals', { monthlyPrecipMm })

export const rustMillimeterBand = (low: number, high: number, note: string): Banded<Millimeters> =>
  agroCall('millimeter_band', { low, high, note })

export const rustWaterLimitationOf = (input: WaterLimitationInput): WaterLimitation =>
  agroCall('water_limitation_of', { input })

/** The Rust asks for the index alone */
export const rustShadeBenefitScale = (limitation: Pick<WaterLimitation, 'index'>): number =>
  agroCall('shade_benefit_scale', { index: limitation.index })

export const rustShadeBenefitStatusOf = (limitation: WaterLimitation): ShadeBenefitStatus =>
  agroCall('shade_benefit_status_of', { limitation })

export const rustDescribeWaterLimitation = (
  limitation: WaterLimitation,
  bandLabel: string,
): WaterLimitationDescription => agroCall('describe_water_limitation', { limitation, bandLabel })

export const rustShadeShortwaveFactors = (monthlyRsr: readonly number[]): readonly number[] =>
  agroCall('shade_shortwave_factors', { monthlyRsr })

export const rustPanelRainSplit = (rain: BedRain, hasBasin: boolean): PanelRainSplit =>
  agroCall('panel_rain_split', { rain, hasBasin })

export const rustWindSpeedAt2m = (speedMS: number, heightM: number): number =>
  agroCall('wind_speed_at_2m', { speedMS, heightM })

export const rustExtraterrestrialRadiationMjM2Day = (
  latitudeDeg: number,
  dayIndex: number,
): number => agroCall('extraterrestrial_radiation_mj_m2_day', { latitudeDeg, dayIndex })

/** One texture's row of the curated FAO-56 Table 19 ranges */
export interface TextureWaterProfile {
  readonly availableWaterMmPerMeter: readonly [number, number]
  readonly readilyEvaporableMm: number
}

/**
 * The water module's constants, claims and notes the TypeScript reads, as `water_constants` answers
 * them, under the names of the functions `src/data/water.ts` reads them through
 */
export interface WaterConstants {
  readonly tmyWindHeightM: number
  readonly textureWaterClaim: UnsourcedCited<Readonly<Record<SoilTexture, TextureWaterProfile>>>
  readonly stageSplitClaim: UnsourcedCited<{
    readonly initial: number
    readonly development: number
    readonly midSeason: number
    readonly lateSeason: number
  }>
  readonly siteReferenceRootDepthM: number
  readonly siteReferenceDepletionFraction: number
  readonly waterLimitedIndex: number
  readonly et0MethodLabel: Readonly<Record<Et0Method, string>>
  readonly unquantifiedMicroclimateCaveat: string
  readonly shadeEtNote: string
  readonly shadeEtMeasuredAnchor: string
  readonly shadeEtRelativeHalfWidth: number
  readonly runoffCaptureClaim: UnsourcedCited<{ readonly plainBed: number; readonly basin: number }>
  readonly rainShadowCaveat: string
  readonly trackerRainNote: string
}

let waterConstants: { readonly core: AgroCore; readonly answer: WaterConstants } | null = null

/** Asked once per installed core, as `rustYieldConstants` is */
export const rustWaterConstants = (): WaterConstants => {
  const core = requireAgroCore()
  if (waterConstants?.core !== core) {
    waterConstants = {
      core,
      answer: agroCall<Record<string, never>, WaterConstants>('water_constants', {}),
    }
  }
  return waterConstants.answer
}

/**
 * The tables the coarse calls read, which never change within a session: what `install_static`
 * holds. The functional groups are `FUNCTIONAL_GROUPS` in `src/data/companions.ts` and the native
 * ranges `NATIVE_RANGES` in `src/data/catalog/native-ranges.generated.ts`, whose `null` (no accepted
 * name in the checklist) and `[]` (native nowhere) stay two answers on the way across
 */
export interface StaticTables {
  readonly crops: readonly Crop[]
  readonly rules: readonly CompanionRule[]
  readonly rotation: readonly RotationConstraint[]
  readonly functionalGroups: Readonly<Record<string, readonly string[]>>
  readonly nativeRanges: Readonly<Record<string, readonly string[] | null>>
}

/** What `install_static` counted on the way in */
export interface InstalledStatics {
  readonly crops: number
  readonly rules: number
  readonly rotation: number
}

/**
 * Hands the core the tables once, so a coarse call carries only what changes between calls and
 * names crops by id. A second install replaces the first. The tables live in the core's own memory,
 * so a module graph installs them into each core it installs, and a coarse call on a core without
 * them is refused with "install_static first"
 */
export const rustInstallStatic = (tables: StaticTables): InstalledStatics => {
  const counted = agroCall<unknown, InstalledStatics>('install_static', {
    crops: tables.crops,
    rules: tables.rules,
    rotation: tables.rotation,
    functionalGroups: tables.functionalGroups,
    nativeRanges: tables.nativeRanges,
  })
  installed = {
    core: requireAgroCore(),
    crops: new Map(tables.crops.map((crop) => [crop.id as string, crop])),
    rules: new Map(tables.rules.map((rule) => [rule.id as string, rule])),
  }
  return counted
}

/** The records the installed core holds, by id, so a fine call can name one instead of sending it */
let installed: {
  readonly core: AgroCore
  readonly crops: ReadonlyMap<string, Crop>
  readonly rules: ReadonlyMap<string, CompanionRule>
} | null = null

/** A crop as a fine call sends it: by id where it's the installed catalog's record, whole otherwise */
export type CropRef = { readonly id: CropId } | { readonly whole: Crop }

export const cropRef = (crop: Crop): CropRef =>
  installed?.core === requireAgroCore() && installed.crops.get(crop.id as string) === crop
    ? { id: crop.id }
    : { whole: crop }

/** A rule on the terms `cropRef` keeps */
export type RuleRef = { readonly id: RuleId } | { readonly whole: CompanionRule }

export const ruleRef = (rule: CompanionRule): RuleRef =>
  installed?.core === requireAgroCore() && installed.rules.get(rule.id as string) === rule
    ? { id: rule.id }
    : { whole: rule }

/** The ranking's six weights, `ScoreWeights` in `crates/agv-agro/src/recommend/rank.rs` */
export interface ScoreWeights {
  readonly light: number
  readonly climate: number
  readonly soil: number
  readonly interaction: number
  readonly competition: number
  readonly userPreference: number
}

/**
 * What a grower asked for on the wildlife questions, and where their garden is. `botanicalArea` is
 * a TDWG level 3 code sampled from the region grid at the site, or null where nobody can say, which
 * `wildlife_match` reads as no answer rather than as "no natives here"
 */
export interface WildlifePreference {
  readonly favorNative: boolean
  readonly favorPollinators: boolean
  readonly botanicalArea: string | null
}

/**
 * What `plan_bed` reads beyond the installed tables. An option left out reads as the 20 percent
 * frost level, the default weights, no preferred crop and no wildlife preference
 */
export interface PlanBedInput {
  readonly site: Site
  readonly plot: GardenPlot
  readonly frostPercentile?: ExceedancePercentile
  readonly weights?: ScoreWeights
  readonly preferredCropIds?: readonly CropId[]
  readonly wildlife?: WildlifePreference
}

/** One crop's ranking beside its calendar in one bed, `CropPlan` in `recommend/auto.rs` */
export interface CropPlan {
  readonly recommendation: CropRecommendation
  readonly calendar: CropCalendar
  readonly limiting: LimitingFactor | null
  readonly score: number
}

/** One bed's plan, best first */
export interface BedPlan {
  readonly bedId: BedId
  readonly ranked: readonly CropPlan[]
  readonly calendar: BedCalendar
}

/**
 * One bed's plan from the installed tables. The light is ranked as given, so a caller dims it by the
 * surroundings first (`rustShadedBySurroundings`)
 */
export const rustPlanBed = (input: PlanBedInput, light: BedLight): BedPlan =>
  agroCall('plan_bed', {
    site: input.site,
    plot: input.plot,
    light,
    frostPercentile: input.frostPercentile ?? null,
    weights: input.weights ?? null,
    preferredCropIds: input.preferredCropIds ?? [],
    wildlife: input.wildlife ?? null,
  })

/** `WeatherYear` in `crates/agv-agro/src/types/weather.rs`: every column of a year a season reads */
export interface WeatherYear extends HourlySeries {
  readonly utcOffsetHours: number
  /** `TmySeries.irradianceOffsetMs`: where each hour's irradiance stands, from the hour's start */
  readonly irradianceOffsetMs: number
  /** `TmySeries.closureComponent`, left out wherever the closure rewrites the diffuse */
  readonly closureComponent?: ClosureComponent
  readonly dniWM2: readonly number[]
  readonly dhiWM2: readonly number[]
  /** Left out where the series carries no rain, as the `TmySeries` leaves it out */
  readonly precipMm?: readonly number[]
}

/** A `TmySeries` as `WeatherYear` reads it, each column a plain array as `hourlySeriesOf` sends it */
export const weatherYearOf = (weather: TmySeries): WeatherYear => ({
  ...hourlySeriesOf(weather),
  utcOffsetHours: weather.utcOffsetHours,
  irradianceOffsetMs: weather.irradianceOffsetMs,
  ...(weather.closureComponent === undefined ? {} : { closureComponent: weather.closureComponent }),
  dniWM2: Array.from(weather.dniWM2),
  dhiWM2: Array.from(weather.dhiWM2),
  ...(weather.precipMm === undefined ? {} : { precipMm: Array.from(weather.precipMm) }),
})

/**
 * A year a season can be run on: the site as it was that year, the weather that made it so, and the
 * summary a panel shows. The typical year is one of these too, so a season never has to know which
 * kind it was handed
 */
export interface SeasonYear {
  readonly site: Site
  readonly weather: TmySeries
  readonly summary: YearSummary
}

/**
 * What `simulate_season` reads beyond the installed tables. `site` is the site's typical year, which
 * the year's pest heat is scaled against, `bedLight` the bake on that typical year, `season` one-based,
 * and `retailPrice` null wherever no price was found, which leaves the year's electricity unvalued
 */
export interface SimulateSeasonInput {
  readonly site: Site
  readonly year: SeasonYear
  readonly plot: GardenPlot
  readonly bedLight: readonly BedLight[]
  readonly history: readonly SeasonRecord[]
  readonly season: number
  readonly seed: number
  readonly frostPercentile: ExceedancePercentile
  readonly retailPrice: RetailPrice | null
  readonly economyInputs: EconomyInputs
}

/** An unmeasured rule a season tried in a bed, and what that bed brought in */
export interface TriedRule {
  readonly ruleId: RuleId
  readonly bedId: BedId
  readonly realized: Fraction
}

/** One season's report, what stood in each bed for the ground to remember, and the rules it tried */
export interface SeasonResult {
  readonly report: SeasonReport
  readonly records: readonly SeasonRecord[]
  readonly tried: readonly TriedRule[]
}

/** One season from the installed tables, the year's weather sent whole */
export const rustSimulateSeason = (input: SimulateSeasonInput): SeasonResult =>
  agroCall('simulate_season', {
    site: input.site,
    year: {
      site: input.year.site,
      weather: weatherYearOf(input.year.weather),
      summary: input.year.summary,
    },
    plot: input.plot,
    bedLight: input.bedLight,
    history: input.history,
    season: input.season,
    seed: input.seed,
    frostPercentile: input.frostPercentile,
    retailPrice: input.retailPrice,
    economyInputs: input.economyInputs,
  })

/** A gate's verdict, `GateOutcome` in `crates/agv-agro/src/stages/climate.rs` */
export interface GateOutcome {
  readonly passed: boolean
  readonly limiting: LimitingFactor | null
}

/** The light gate's verdict with the season light it read, `LightGateOutcome` in `stages/light.rs` */
export interface LightGateOutcome {
  readonly passed: boolean
  readonly light: SeasonLight
  readonly fit: Fraction
  readonly shadeBenefitBonus: Fraction
  readonly limiting: LimitingFactor | null
  readonly note: YieldCaveat | null
}

/** The soil and water stage's verdict, `SoilWaterOutcome` in `stages/soil_water.rs` */
export interface SoilWaterOutcome {
  readonly passed: boolean
  readonly fit: Fraction
  readonly droughtPenalty: Fraction
  readonly limiting: LimitingFactor | null
}

/** A scorable rule's numbers, `RuleEffect` in `stages/interactions.rs` */
export interface RuleEffect {
  readonly bonus: number
  readonly penalty: number
}

/**
 * What `run_recommendation_pipeline` reads beyond the installed tables: the beds' light, already
 * dimmed by the surroundings, the frost level, the weights (the default ones where left out), the
 * crops the grower named and the wildlife answer
 */
export interface RecommendationPipelineInput {
  readonly site: Site
  readonly plot: GardenPlot
  readonly bedLight: readonly BedLight[]
  readonly frostPercentile: ExceedancePercentile
  readonly weights?: ScoreWeights
  readonly preferredCropIds: readonly CropId[]
  readonly wildlife?: WildlifePreference
}

/** Every bed's plan at one frost level, `GardenPlan` in `crates/agv-agro/src/recommend/auto.rs` */
export interface GardenPlan {
  readonly frostPercentile: ExceedancePercentile
  readonly beds: readonly BedPlan[]
}

/** What `auto_recommend` reads: `PlanBedInput` and every bed's light */
export interface AutoRecommendInput extends PlanBedInput {
  readonly bedLight: readonly BedLight[]
}

/** The two answers to what already surrounds the space: a card, and a figure that overrides it */
export type SurroundingsAnswers = Pick<OnboardingAnswers, 'exposure' | 'surroundingsShadePercent'>

/** Where the garden stands after the seasons it has run, `Standing` in `simulation/score.rs` */
export interface Standing {
  readonly seasons: number
  /** Mean harvest index over the seasons that had something in the ground, or null with none */
  readonly food: Fraction | null
  /** Mean electricity share over the seasons that had panels, or null with none */
  readonly energy: Fraction | null
  /**
   * The land equivalent ratio after Dupraz et al. 2011, the crop partial plus the electricity
   * partial, a band because the crop partial is one. Null until both terms exist
   */
  readonly ler: Banded<number> | null
  readonly foodFloorHeld: boolean
  readonly complete: boolean
  readonly verdict: string
}

/** The ranking's fixed values, as `recommend_constants` answers them */
export interface RecommendConstants {
  readonly defaultWeights: ScoreWeights
  readonly weightsClaim: UnsourcedCited<ScoreWeights>
  readonly defaultTargetYear: number
  readonly surroundingsClaim: UnsourcedCited<Readonly<Record<string, Fraction>>>
  readonly shadeBenefitBonusClaim: UnsourcedCited<{
    readonly maxBonus: number
    readonly heatDayThreshold: number
    readonly heatDaySaturation: number
  }>
  readonly maxCrowdingYieldPenalty: UnsourcedCited<Fraction>
  readonly rootDepthFloorM: number
  readonly limedBedPhMin: number
  readonly limedBedPhMax: number
  readonly chillCeilingC: number
}

/** The seasons' fixed values, as `season_constants` answers them */
export interface SeasonConstants {
  readonly yearChoices: readonly YearChoice[]
  readonly yearChoiceLabel: Readonly<Record<YearChoice, string>>
  readonly seasonsToStand: number
  readonly outcomeLabel: Readonly<Record<OutcomeKind, string>>
  readonly pestYieldLossAtFullPressure: UnsourcedCited<Fraction>
}

/** The coach's words for one value, under the names of the TypeScript functions held to them */
export interface CoachFormats {
  readonly percent: string
  readonly approxPercent: string
  readonly nearestFivePercent: number
  readonly approxKwh: string
}

type MemoKey = object | string | number | boolean | null | undefined

interface MemoNode<O> {
  objects?: WeakMap<object, MemoNode<O>>
  values?: Map<MemoKey, MemoNode<O>>
  answer?: { readonly value: O }
}

/**
 * A function's answers kept per installed core and per argument list, where an object argument is
 * the same argument only as the same object. For a fine call the app makes many times a pass with
 * the same few arguments, as the pair engine and the suggester do: the app's records are immutable,
 * so an object answers the same way for as long as it lives, and an answer is dropped with the
 * objects that asked it. Another core installed starts the answers over, as `rustYieldConstants`
 * asks again. Every argument is part of the key, so a facade wraps it in a function of its own
 * arity, and a callback a caller passes on, as `filter` passes an index and the array, keys nothing
 */
export const keptPerCore = <A extends readonly MemoKey[], O>(
  compute: (...args: A) => O,
): ((...args: A) => O) => {
  let root: { readonly core: AgroCore; readonly node: MemoNode<O> } | null = null
  return (...args: A): O => {
    const core = requireAgroCore()
    if (root?.core !== core) root = { core, node: {} }
    let node = root.node
    for (const key of args) {
      if (typeof key === 'object' && key !== null) {
        let next = node.objects?.get(key)
        if (next === undefined) {
          next = {}
          node.objects ??= new WeakMap()
          node.objects.set(key, next)
        }
        node = next
      } else {
        let next = node.values?.get(key)
        if (next === undefined) {
          next = {}
          node.values ??= new Map()
          node.values.set(key, next)
        }
        node = next
      }
    }
    node.answer ??= { value: compute(...args) }
    return node.answer.value
  }
}

/** Every bed's ranking from the installed tables, the light ranked as given */
export const rustRunRecommendationPipeline = (
  input: RecommendationPipelineInput,
): readonly RecommendationSet[] =>
  agroCall('run_recommendation_pipeline', {
    site: input.site,
    plot: input.plot,
    bedLight: input.bedLight,
    frostPercentile: input.frostPercentile,
    weights: input.weights ?? null,
    preferredCropIds: input.preferredCropIds,
    wildlife: input.wildlife ?? null,
  })

/** Every bed's plan in one crossing, as `rustPlanBed` plans each */
export const rustAutoRecommend = (input: AutoRecommendInput): GardenPlan =>
  agroCall('auto_recommend', {
    site: input.site,
    plot: input.plot,
    bedLight: input.bedLight,
    frostPercentile: input.frostPercentile ?? null,
    weights: input.weights ?? null,
    preferredCropIds: input.preferredCropIds ?? [],
    wildlife: input.wildlife ?? null,
  })

export const rustClimateGate = (
  crop: Crop,
  site: Site,
  frostPercentile: ExceedancePercentile,
): GateOutcome => agroCall('climate_gate', { crop: cropRef(crop), site, frostPercentile })

export const rustPhotoperiodGate = (
  crop: Crop,
  site: Site,
  frostPercentile: ExceedancePercentile,
): GateOutcome => agroCall('photoperiod_gate', { crop: cropRef(crop), site, frostPercentile })

export const rustSeasonGddAvailable = (
  crop: Crop,
  site: Site,
  frostPercentile: ExceedancePercentile,
): number => agroCall('season_gdd_available', { crop: cropRef(crop), site, frostPercentile })

export const rustShortDaysFrom = (
  trigger: PhotoperiodTrigger,
  latitudeDeg: number,
  from: number,
): number | null => agroCall('short_days_from', { trigger, latitudeDeg, from })

export const rustLightGate = (
  crop: Crop,
  light: BedLight,
  site: Site,
  frostPercentile: ExceedancePercentile,
): LightGateOutcome => agroCall('light_gate', { crop: cropRef(crop), light, site, frostPercentile })

export const rustSeasonLightFor = (
  crop: Crop,
  light: BedLight,
  site: Site,
  frostPercentile: ExceedancePercentile,
): SeasonLight =>
  agroCall('season_light_for', { crop: cropRef(crop), light, site, frostPercentile })

export const rustLightForCrop = (light: BedLight, crop: Crop): BedLight =>
  agroCall('light_for_crop', { crop: cropRef(crop), light })

export const rustSoilWaterStage = (crop: Crop, bed: Bed, site: Site): SoilWaterOutcome =>
  agroCall('soil_water_stage', { crop: cropRef(crop), bed, site })

export const rustDroughtPenaltyFor = (crop: Crop, bed: Bed, site: Site): Fraction =>
  agroCall('drought_penalty_for', { crop: cropRef(crop), bed, site })

export const rustHardPhEnvelope = (crop: Crop): boolean =>
  agroCall('hard_ph_envelope', { crop: cropRef(crop) })

export const rustAssignCanopyTier = (crop: Crop, arrays: readonly PvArray[]): CanopyTier =>
  agroCall('assign_canopy_tier', { crop: cropRef(crop), arrays })

export const rustMatureWidthAt = (crop: Crop, targetYear: number): number =>
  agroCall('mature_width_at', { crop: cropRef(crop), targetYear })

/** Null where neither question was asked or the data can't answer the ones that were */
export const rustWildlifeMatch = (
  crop: Crop,
  preference: WildlifePreference | undefined,
): Fraction | null =>
  agroCall('wildlife_match', { crop: cropRef(crop), preference: preference ?? null })

export const rustRuleEffect = (rule: ScorableCompanionRule): RuleEffect =>
  agroCall('rule_effect', { rule: ruleRef(rule) })

/** One crop and the crops beside it, the part of an interaction context a rule's scope reads */
export interface ScopeContext {
  readonly candidate: Crop
  readonly selected: readonly Crop[]
}

/**
 * For each context, whether each rule's scope admits it at this climate and scale, every rule
 * against every context in one crossing: answer[context][rule]
 */
export const rustRulesApply = (
  rules: readonly CompanionRule[],
  contexts: readonly ScopeContext[],
  koppenCode: string,
  scale: 'bed' | 'plot' | 'field',
): readonly (readonly boolean[])[] =>
  agroCall('rules_apply', {
    rules: rules.map(ruleRef),
    contexts: contexts.map((context) => ({
      candidate: cropRef(context.candidate),
      selected: context.selected.map(cropRef),
    })),
    koppenCode,
    scale,
  })

export const rustShadedBySurroundings = (light: BedLight, share: Fraction): BedLight =>
  agroCall('shaded_by_surroundings', { light, share })

/** The two answers alone, since the Rust reads nothing else of the onboarding answers */
const surroundingsOf = (answers: SurroundingsAnswers): SurroundingsAnswers => ({
  exposure: answers.exposure,
  surroundingsShadePercent: answers.surroundingsShadePercent,
})

export const rustSurroundingsShare = (answers: SurroundingsAnswers): Fraction =>
  agroCall('surroundings_share', { answers: surroundingsOf(answers) })

export const rustSurroundingsInForce = (
  obstructions: readonly Obstruction[],
  answers: SurroundingsAnswers,
): Fraction => agroCall('surroundings_in_force', { obstructions, answers: surroundingsOf(answers) })

export const rustAnswersInForce = (
  obstructions: readonly Obstruction[],
  answers: SurroundingsAnswers,
): SurroundingsAnswers =>
  agroCall('answers_in_force', { obstructions, answers: surroundingsOf(answers) })

export const rustDrawnPhrase = (obstructions: readonly Obstruction[]): string =>
  agroCall('drawn_phrase', { obstructions })

export const rustSurroundingsNote = (
  answers: SurroundingsAnswers,
  obstructions: readonly Obstruction[],
): string | null =>
  agroCall('surroundings_note', { obstructions, answers: surroundingsOf(answers) })

export const rustStandingOf = (reports: readonly SeasonReport[]): Standing =>
  agroCall('standing_of', { reports })

export const rustLerWords = (ler: Banded<number>): string => agroCall('ler_words', { ler })

export const rustSeasonLine = (report: SeasonReport): string => agroCall('season_line', { report })

/**
 * Which of `years` a choice names, or null for the typical year. The choice reads only the
 * summaries, so they cross with the site and never a year's weather. `draw` is a seeded number in
 * [0, 1) so a random year replays
 */
export const rustChooseYear = (
  choice: YearChoice,
  typical: SeasonYear,
  years: readonly SeasonYear[],
  draw: number,
): number | null =>
  agroCall('choose_year', {
    choice,
    site: typical.site,
    typical: typical.summary,
    years: years.map((year) => year.summary),
    draw,
  })

/** The coach's words for each value, for the test that holds the browser's own copies to them */
export const rustCoachFormats = (values: readonly number[]): readonly CoachFormats[] =>
  agroCall('coach_formats', { values })

let recommendConstants: {
  readonly core: AgroCore
  readonly answer: RecommendConstants
} | null = null

/** Asked once per installed core, as `rustYieldConstants` is */
export const rustRecommendConstants = (): RecommendConstants => {
  const core = requireAgroCore()
  if (recommendConstants?.core !== core) {
    recommendConstants = {
      core,
      answer: agroCall<Record<string, never>, RecommendConstants>('recommend_constants', {}),
    }
  }
  return recommendConstants.answer
}

let seasonConstants: { readonly core: AgroCore; readonly answer: SeasonConstants } | null = null

/** Asked once per installed core, as `rustYieldConstants` is */
export const rustSeasonConstants = (): SeasonConstants => {
  const core = requireAgroCore()
  if (seasonConstants?.core !== core) {
    seasonConstants = {
      core,
      answer: agroCall<Record<string, never>, SeasonConstants>('season_constants', {}),
    }
  }
  return seasonConstants.answer
}
