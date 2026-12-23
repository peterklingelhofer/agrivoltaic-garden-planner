import type {
  CumulativeSky,
  SkyPatch,
  SkySubdivision,
  SolarPositionSeries,
  SunDirectionBin,
  TmySeries,
} from '../types/weather'
import type { TimeBasis, TimeWindowSampling, TimeWindowSpec } from '../types/light'
import type { Degrees, EpochMillis, Fraction } from '../types/units'
import { at, clamp, DEG_TO_RAD, normalizeDegrees, sinDeg } from './math'
import { PEREZ_1993_LUMINANCE, perezClearnessBin, PEREZ_KAPPA_RADIANS } from './perez-tables'
import { irradianceInstants, sunUnitVector } from './solar'
import { equationOfTime, fractionalYearAngle } from './time'
import { seriesOffsetMinutesAt } from './timezone'

export const TREGENZA_PATCH_COUNT = 145
export const REINHART_MF2_PATCH_COUNT = 577
export const REINHART_MF4_PATCH_COUNT = 2305
export const DEFAULT_SUBSTEPS_PER_HOUR = 4
export const DEFAULT_SUN_BINNING_DEG = 2

// Reinhart subdivision: 7*MF altitude bands plus a zenith cap, band height 90/(7*MF + 0.5)
const REINHART_ROW_PATCHES: Readonly<Record<SkySubdivision, readonly number[]>> = {
  'tregenza-mf1': [30, 30, 24, 24, 18, 12, 6],
  'reinhart-mf2': [60, 60, 60, 60, 48, 48, 48, 48, 36, 36, 24, 24, 12, 12],
  'reinhart-mf4': [
    120, 120, 120, 120, 120, 120, 120, 120, 96, 96, 96, 96, 96, 96, 96, 96, 72, 72, 72, 72, 48, 48,
    48, 48, 24, 24, 24, 24,
  ],
}

// representative altitude with sin(alt) = (sin a1 + sin a2)/2, so both the solid angle and
// the cosine-projected area of a band are exact and an unobstructed hemisphere gives SVF = 1
const bandAltitudeDeg = (lowerDeg: number, upperDeg: number): number =>
  (Math.asin((sinDeg(lowerDeg) + sinDeg(upperDeg)) / 2) * 180) / Math.PI

export const skyPatchGrid = (subdivision: SkySubdivision): readonly SkyPatch[] => {
  const rows = REINHART_ROW_PATCHES[subdivision]
  const bandHeightDeg = 90 / (rows.length + 0.5)
  const patches: SkyPatch[] = []
  for (let band = 0; band < rows.length; band += 1) {
    const count = rows[band] ?? 0
    const lower = band * bandHeightDeg
    const upper = lower + bandHeightDeg
    const solidAngleSr = ((2 * Math.PI) / count) * (sinDeg(upper) - sinDeg(lower))
    for (let j = 0; j < count; j += 1) {
      patches.push({
        index: patches.length,
        altitudeDeg: bandAltitudeDeg(lower, upper) as Degrees,
        azimuthDeg: (((j + 0.5) * 360) / count) as Degrees,
        solidAngleSr,
        cumulativeRadianceWhPerM2: 0,
      })
    }
  }
  const capLower = rows.length * bandHeightDeg
  patches.push({
    index: patches.length,
    altitudeDeg: bandAltitudeDeg(capLower, 90) as Degrees,
    azimuthDeg: 0 as Degrees,
    solidAngleSr: 2 * Math.PI * (1 - sinDeg(capLower)),
    cumulativeRadianceWhPerM2: 0,
  })
  return patches
}

/** What each patch of a grid keeps through every hour, index-aligned with the grid */
interface PatchGeometry {
  // the unit vector toward the patch
  readonly x: Float64Array
  readonly y: Float64Array
  readonly z: Float64Array
  readonly cosZenith: Float64Array
  // the patch's share of a horizontal integral, cos(zenith) times its solid angle
  readonly projectedSr: Float64Array
  // each patch's angle from one hour's sun and that angle's cosine, written afresh for every hour
  readonly cosGamma: Float64Array
  readonly gamma: Float64Array
}

// built once for each grid, which every hour of a year then reads
const patchGeometries = new WeakMap<readonly SkyPatch[], PatchGeometry>()

const patchGeometry = (patches: readonly SkyPatch[]): PatchGeometry => {
  const kept = patchGeometries.get(patches)
  if (kept !== undefined) return kept
  const toward = patches.map((patch) => sunUnitVector(patch.altitudeDeg, patch.azimuthDeg))
  const cosZenith = Float64Array.from(patches, (patch) =>
    Math.cos((90 - patch.altitudeDeg) * DEG_TO_RAD),
  )
  const built: PatchGeometry = {
    x: Float64Array.from(toward, (direction) => direction.x),
    y: Float64Array.from(toward, (direction) => direction.y),
    z: Float64Array.from(toward, (direction) => direction.z),
    cosZenith,
    projectedSr: Float64Array.from(patches, (patch, i) => at(cosZenith, i) * patch.solidAngleSr),
    cosGamma: new Float64Array(patches.length),
    gamma: new Float64Array(patches.length),
  }
  patchGeometries.set(patches, built)
  return built
}

interface PerezSkyParams {
  a: number
  b: number
  c: number
  d: number
  e: number
}

// Perez, Seals & Michalsky 1993, Eqns 6-8, as implemented in Radiance gendaymtx
const perezSkyParams = (bin: number, zenithRad: number, delta: number): PerezSkyParams => {
  const row = PEREZ_1993_LUMINANCE[bin] ?? []
  const x = (i: number, j: number): number => at(row, 4 * i + j)
  const sz = zenithRad
  const brightness = bin > 0 && bin < 5 ? Math.max(delta, 0.2) : delta
  const linear = (i: number): number =>
    x(i, 0) + x(i, 1) * sz + brightness * (x(i, 2) + x(i, 3) * sz)
  if (bin !== 0) {
    return { a: linear(0), b: linear(1), c: linear(2), d: linear(3), e: linear(4) }
  }
  return {
    a: linear(0),
    b: linear(1),
    c: Math.exp((brightness * (x(2, 0) + x(2, 1) * sz)) ** x(2, 2)) - x(2, 3),
    d: -Math.exp(brightness * (x(3, 0) + x(3, 1) * sz)) + x(3, 2) + brightness * x(3, 3),
    e: linear(4),
  }
}

export const perezSkyRadianceDistribution1993 = (
  patches: readonly SkyPatch[],
  dhiWM2: number,
  dniWM2: number,
  solarZenithDeg: Degrees,
  solarAzimuthDeg: Degrees,
): Float32Array => {
  const radiance = new Float32Array(patches.length)
  if (dhiWM2 <= 0) return radiance
  const zenithRad = clamp(solarZenithDeg, 0, 90) * DEG_TO_RAD
  const epsilon = clamp(
    ((dhiWM2 + dniWM2) / dhiWM2 + PEREZ_KAPPA_RADIANS * zenithRad ** 3) /
      (1 + PEREZ_KAPPA_RADIANS * zenithRad ** 3),
    1,
    12,
  )
  // sky brightness uses the extraterrestrial normal, and gendaymtx clamps it to [0.01, 0.6]
  const delta = clamp((dhiWM2 * Math.max(1 / Math.cos(zenithRad), 1)) / 1361.1, 0.01, 0.6)
  const params = perezSkyParams(perezClearnessBin(epsilon), zenithRad, delta)
  const sun = sunUnitVector((90 - solarZenithDeg) as Degrees, solarAzimuthDeg)
  const { x, y, z, cosZenith, projectedSr, cosGamma, gamma } = patchGeometry(patches)
  const { length } = patches
  // the loops over the patches run once for every hour of sky, so they index their arrays
  // themselves: `at` serves arrays of every kind across the app, and the engine can't specialize it.
  // The angles are taken in a loop of their own, which runs faster than one that does both
  for (let i = 0; i < length; i += 1) {
    const dot = clamp(
      (x[i] as number) * sun.x + (y[i] as number) * sun.y + (z[i] as number) * sun.z,
      -1,
      1,
    )
    cosGamma[i] = dot
    gamma[i] = Math.acos(dot)
  }

  // integrate the relative distribution over the dome, then scale so it reproduces DHI exactly.
  // The relative luminance is Perez 1993 Eqn 1, a factor in the patch's zenith angle zeta times a
  // factor in its angle gamma from the sun
  let horizontalSum = 0
  // the patches of a band stand at one zenith angle and share its factor
  let bandCos = Number.NaN
  let bandFactor = 0
  for (let i = 0; i < length; i += 1) {
    const cosZeta = cosZenith[i] as number
    if (cosZeta !== bandCos) {
      bandCos = cosZeta
      bandFactor = 1 + params.a * Math.exp(params.b / Math.max(cosZeta, 0.01))
    }
    const value = Math.max(
      0,
      bandFactor *
        (1 +
          params.c * Math.exp(params.d * (gamma[i] as number)) +
          params.e * (cosGamma[i] as number) ** 2),
    )
    radiance[i] = value
    horizontalSum += value * (projectedSr[i] as number)
  }
  if (horizontalSum <= 0) return radiance
  const scale = dhiWM2 / horizontalSum
  for (let i = 0; i < length; i += 1) radiance[i] = (radiance[i] as number) * scale
  return radiance
}

export interface SunBinningOptions {
  readonly substepsPerHour: number
  readonly binningDeg: Degrees
}

interface SunBinAccumulator {
  x: number
  y: number
  z: number
  weight: number
  monthly: Float64Array
  windows: Float64Array
}

const monthIndexOf = (utcMillis: number): number => new Date(utcMillis).getUTCMonth()

// the sun position series may be sub-stepped: index i maps to weather hour floor(i / substeps)
const substepsOf = (weather: TmySeries, position: SolarPositionSeries): number => {
  const hours = weather.utcMillis.length
  if (hours === 0) return 1
  const ratio = Math.round(position.count / hours)
  return Math.max(1, ratio)
}

const MS_PER_HOUR = 3_600_000
const MS_PER_MINUTE = 60_000
const MS_PER_DAY = 86_400_000

// 'local-clock' is the site's own clock at that instant, daylight saving included where the
// series names its zone, its fixed offset where it doesn't: a clock hour in a regulation is a
// legal wall-clock hour. 'solar' is apparent solar time, 4 min per degree of longitude plus the
// equation of time
const shiftedMillis = (
  utcMillis: number,
  basis: TimeBasis,
  weather: TmySeries,
  longitudeDeg: number,
): number =>
  basis === 'solar'
    ? utcMillis +
      (4 * longitudeDeg + equationOfTime(fractionalYearAngle(utcMillis as EpochMillis))) * 60_000
    : utcMillis + seriesOffsetMinutesAt(weather, utcMillis) * MS_PER_MINUTE

const inWindow = (spec: TimeWindowSpec, month: number, hourOfDay: number): boolean =>
  spec.clauses.some(
    (clause) =>
      hourOfDay >= clause.startHour && hourOfDay < clause.endHour && clause.months.includes(month),
  )

// per-window membership resolved at the sub-step timestep, so a 15-min sub-step is the window
// edge resolution. The hourly diffuse loop reads the fraction of an hour's sub-steps inside.
// Both grids are flat, window-major, so the accumulators index them without a nested lookup
export interface WindowSampling {
  readonly sampling: readonly TimeWindowSampling[]
  readonly substepMember: Uint8Array
  readonly substepCount: number
  readonly hourCoverage: Float32Array
  readonly hourCount: number
}

export const EMPTY_WINDOW_SAMPLING: WindowSampling = {
  sampling: [],
  substepMember: new Uint8Array(0),
  substepCount: 0,
  hourCoverage: new Float32Array(0),
  hourCount: 0,
}

export const sampleTimeWindows = (
  weather: TmySeries,
  position: SolarPositionSeries,
  specs: readonly TimeWindowSpec[],
  longitudeDeg: Degrees,
): WindowSampling => {
  if (specs.length === 0) return EMPTY_WINDOW_SAMPLING
  const substeps = substepsOf(weather, position)
  const hourCount = weather.utcMillis.length
  const substepCount = position.count
  const instants = irradianceInstants(weather, substeps)
  const substepMember = new Uint8Array(specs.length * substepCount)
  const hourCoverage = new Float32Array(specs.length * hourCount)
  const sampling = specs.map((spec, w) => {
    const days = new Set<number>()
    for (let i = 0; i < substepCount; i += 1) {
      const hour = Math.min(Math.floor(i / substeps), hourCount - 1)
      const local = shiftedMillis(at(instants, i), spec.basis, weather, longitudeDeg)
      const dayIndex = Math.floor(local / MS_PER_DAY)
      const hourOfDay = (local - dayIndex * MS_PER_DAY) / MS_PER_HOUR
      if (!inWindow(spec, new Date(local).getUTCMonth(), hourOfDay)) continue
      substepMember[w * substepCount + i] = 1
      const slot = w * hourCount + hour
      hourCoverage[slot] = at(hourCoverage, slot) + 1 / substeps
      days.add(dayIndex)
    }
    return { spec, dayCount: days.size }
  })
  return { sampling, substepMember, substepCount, hourCoverage, hourCount }
}

const accumulateSunBins = (
  weather: TmySeries,
  position: SolarPositionSeries,
  options: SunBinningOptions,
  windows: WindowSampling,
): SunBinAccumulator[] => {
  const substeps = substepsOf(weather, position)
  const windowCount = windows.sampling.length
  const binning = options.binningDeg > 0 ? options.binningDeg : DEFAULT_SUN_BINNING_DEG
  const bins = new Map<number, SunBinAccumulator>()
  const hourFraction = 1 / substeps
  for (let i = 0; i < position.count; i += 1) {
    const elevation = at(position.geometricElevationDeg, i)
    if (elevation <= 0) continue
    const hour = Math.min(Math.floor(i / substeps), weather.utcMillis.length - 1)
    const dni = at(weather.dniWM2, hour)
    if (dni <= 0) continue
    const azimuth = normalizeDegrees(at(position.azimuthDeg, i))
    const key = Math.round(elevation / binning) * 100000 + Math.round(azimuth / binning)
    const direction = sunUnitVector(elevation as Degrees, azimuth as Degrees)
    // beam weight is DNI x dt. The beam is never binned into a sky patch (Decision Record 5)
    const weight = dni * hourFraction
    const month = monthIndexOf(at(weather.utcMillis, hour))
    let bin = bins.get(key)
    if (bin === undefined) {
      bin = {
        x: 0,
        y: 0,
        z: 0,
        weight: 0,
        monthly: new Float64Array(12),
        windows: new Float64Array(windowCount),
      }
      bins.set(key, bin)
    }
    bin.x += direction.x * weight
    bin.y += direction.y * weight
    bin.z += direction.z * weight
    bin.weight += weight
    bin.monthly[month] = at(bin.monthly, month) + weight
    for (let w = 0; w < windowCount; w += 1) {
      if (at(windows.substepMember, w * windows.substepCount + i) === 1) {
        bin.windows[w] = at(bin.windows, w) + weight
      }
    }
  }
  return [...bins.values()]
}

const normalizeBin = (bin: SunBinAccumulator, weight: number): SunDirectionBin => {
  const length = Math.hypot(bin.x, bin.y, bin.z) || 1
  return {
    x: bin.x / length,
    y: bin.y / length,
    z: bin.z / length,
    beamWeightWhPerM2: weight,
  }
}

export const binSunDirections = (
  weather: TmySeries,
  position: SolarPositionSeries,
  options: SunBinningOptions,
): readonly SunDirectionBin[] =>
  accumulateSunBins(weather, position, options, EMPTY_WINDOW_SAMPLING).map((bin) =>
    normalizeBin(bin, bin.weight),
  )

/**
 * The weight each sky patch carries, in Wh/m2 per unit visibility, for the year, for each calendar
 * month and for each time window. Every array is index-aligned with the patch grid
 */
export interface PatchWeights {
  readonly annual: Float64Array
  readonly monthly: readonly Float64Array[]
  readonly windows: readonly Float64Array[]
}

interface PatchAccumulation extends PatchWeights {
  readonly patches: readonly SkyPatch[]
}

/**
 * The hours that carry sky light: some diffuse, with the sun above the horizon. `accumulatePatches`
 * sums these and no others, and a tracking plot's pose groups partition them
 */
export const skyHoursOf = (
  weather: Pick<TmySeries, 'utcMillis' | 'dhiWM2'>,
  hourlyPosition: Pick<SolarPositionSeries, 'apparentElevationDeg'>,
): Int32Array => {
  const hours: number[] = []
  for (let hour = 0; hour < weather.utcMillis.length; hour += 1) {
    if (at(weather.dhiWM2, hour) <= 0) continue
    if (at(hourlyPosition.apparentElevationDeg, hour) <= 0) continue
    hours.push(hour)
  }
  return Int32Array.from(hours)
}

// each hour's sky is one Perez evaluation, built on the sun at the moment that row's irradiance
// stands for (Decision Record 2.5a): `hourlyPosition[hour]`, one sun an hour where the sub-stepped
// `position` carries the beam's several
const hourContribution = (
  patches: readonly SkyPatch[],
  weather: Pick<TmySeries, 'dhiWM2' | 'dniWM2'>,
  hourlyPosition: Pick<SolarPositionSeries, 'apparentElevationDeg' | 'azimuthDeg'>,
  hour: number,
  into: Float64Array,
): void => {
  const radiance = perezSkyRadianceDistribution1993(
    patches,
    at(weather.dhiWM2, hour),
    at(weather.dniWM2, hour),
    (90 - at(hourlyPosition.apparentElevationDeg, hour)) as Degrees,
    at(hourlyPosition.azimuthDeg, hour) as Degrees,
  )
  const { projectedSr } = patchGeometry(patches)
  const { length } = patches
  for (let i = 0; i < length; i += 1) {
    // S_i = sum_h L_i cos(zenith_i) omega_i dt, dt = 1 h so the unit is Wh/m2 per unit visibility
    into[i] = (radiance[i] as number) * (projectedSr[i] as number)
  }
}

const emptyWeights = (patchCount: number, windowSampling: WindowSampling): PatchWeights => ({
  annual: new Float64Array(patchCount),
  monthly: Array.from({ length: 12 }, () => new Float64Array(patchCount)),
  windows: windowSampling.sampling.map(() => new Float64Array(patchCount)),
})

// one hour's contributions go to the year, to the hour's month and to every window, each window
// clipped by the fraction of the hour's sub-steps inside it
const addHour = (
  weights: PatchWeights,
  contribution: ArrayLike<number>,
  hour: number,
  weather: Pick<TmySeries, 'utcMillis'>,
  windowSampling: WindowSampling,
): void => {
  const { annual, monthly, windows } = weights
  const monthTarget = monthly[monthIndexOf(at(weather.utcMillis, hour))] ?? annual
  const { length } = annual
  for (let i = 0; i < length; i += 1) {
    const value = contribution[i] as number
    annual[i] = (annual[i] as number) + value
    monthTarget[i] = (monthTarget[i] as number) + value
  }
  windows.forEach((target, w) => {
    const coverage = at(windowSampling.hourCoverage, w * windowSampling.hourCount + hour)
    if (coverage <= 0) return
    for (let i = 0; i < length; i += 1) {
      target[i] = (target[i] as number) + (contribution[i] as number) * coverage
    }
  })
}

const accumulatePatches = (
  weather: TmySeries,
  hourlyPosition: SolarPositionSeries,
  subdivision: SkySubdivision,
  windowSampling: WindowSampling,
): PatchAccumulation => {
  const patches = skyPatchGrid(subdivision)
  const weights = emptyWeights(patches.length, windowSampling)
  const contribution = new Float64Array(patches.length)
  for (const hour of skyHoursOf(weather, hourlyPosition)) {
    hourContribution(patches, weather, hourlyPosition, hour, contribution)
    addHour(weights, contribution, hour, weather, windowSampling)
  }
  return { patches, ...weights }
}

/**
 * Each sky hour's contribution to every patch, Float32, so a tracking plot can sum any set of
 * hours into patch weights without another Perez evaluation. A float32's rounding is under 1e-7
 * of the value, so the sum over every hour agrees with `accumulatePatches` to 1e-6
 */
export interface HourlyPatchContributions {
  readonly patchCount: number
  /** The row of `rows` that holds each hour, and -1 for an hour that carries no sky light */
  readonly rowOfHour: Int32Array
  /** One row of `patchCount` an hour, in the order of `skyHoursOf` */
  readonly rows: Float32Array
}

export const hourlyPatchContributions = (
  weather: Pick<TmySeries, 'utcMillis' | 'dhiWM2' | 'dniWM2'>,
  hourlyPosition: Pick<SolarPositionSeries, 'apparentElevationDeg' | 'azimuthDeg'>,
  subdivision: SkySubdivision,
): HourlyPatchContributions => {
  const patches = skyPatchGrid(subdivision)
  const hours = skyHoursOf(weather, hourlyPosition)
  const rowOfHour = new Int32Array(weather.utcMillis.length).fill(-1)
  const rows = new Float32Array(hours.length * patches.length)
  const contribution = new Float64Array(patches.length)
  hours.forEach((hour, row) => {
    hourContribution(patches, weather, hourlyPosition, hour, contribution)
    rows.set(contribution, row * patches.length)
    rowOfHour[hour] = row
  })
  return { patchCount: patches.length, rowOfHour, rows }
}

/** The weights of one set of hours, summed the way `accumulatePatches` sums the whole year */
export const patchWeightsOfHours = (
  contributions: HourlyPatchContributions,
  hours: readonly number[],
  weather: Pick<TmySeries, 'utcMillis'>,
  windowSampling: WindowSampling,
): PatchWeights => {
  const { patchCount, rowOfHour, rows } = contributions
  const weights = emptyWeights(patchCount, windowSampling)
  for (const hour of hours) {
    const row = at(rowOfHour, hour)
    // an hour with no sky light has no row, and adds nothing
    if (row < 0) continue
    const contribution = rows.subarray(row * patchCount, (row + 1) * patchCount)
    addHour(weights, contribution, hour, weather, windowSampling)
  }
  return weights
}

/** The weights a cumulative sky and its months and windows already carry, as arrays */
export const patchWeightsOfSkies = (
  sky: CumulativeSky,
  monthly: readonly CumulativeSky[],
  windows: readonly CumulativeSky[],
): PatchWeights => {
  const weightsOf = (from: CumulativeSky): Float64Array =>
    Float64Array.from(from.patches, (patch) => patch.cumulativeRadianceWhPerM2)
  return {
    annual: weightsOf(sky),
    monthly: monthly.map(weightsOf),
    windows: windows.map(weightsOf),
  }
}

const withWeights = (patches: readonly SkyPatch[], weights: Float64Array): readonly SkyPatch[] =>
  patches.map((patch, i) => ({ ...patch, cumulativeRadianceWhPerM2: at(weights, i) }))

/**
 * The sun a cumulative sky is built on, both read at the instants `irradianceInstants` gives
 * (Decision Record 2.5a): `hourly` is one sun an hour, which each hour's Perez sky is built on,
 * and `substeps` the beam's sub-stepped sun, `substepsPerHour` of them to the hour
 */
export interface SkySun {
  readonly hourly: SolarPositionSeries
  readonly substeps: SolarPositionSeries
}

export const cumulativeSky = (
  weather: TmySeries,
  sun: SkySun,
  subdivision: SkySubdivision,
  options: SunBinningOptions,
): CumulativeSky => {
  const { patches, annual } = accumulatePatches(
    weather,
    sun.hourly,
    subdivision,
    EMPTY_WINDOW_SAMPLING,
  )
  return {
    subdivision,
    patches: withWeights(patches, annual),
    sunDirections: binSunDirections(weather, sun.substeps, options),
    substepsPerHour: options.substepsPerHour,
    binningDeg: options.binningDeg,
  }
}

// every sky in a set is index-aligned with every other: same patch order, same sun-direction
// bins, only the weights differ. Months partition the year and windows overlay it, so a window
// costs one extra weight vector per direction and no extra visibility pass
export interface CumulativeSkySet {
  readonly monthly: readonly CumulativeSky[]
  readonly windows: readonly CumulativeSky[]
  readonly sampling: readonly TimeWindowSampling[]
}

export const cumulativeSkySet = (
  weather: TmySeries,
  sun: SkySun,
  subdivision: SkySubdivision,
  options: SunBinningOptions,
  windowSampling: WindowSampling = EMPTY_WINDOW_SAMPLING,
): CumulativeSkySet => {
  const { patches, monthly, windows } = accumulatePatches(
    weather,
    sun.hourly,
    subdivision,
    windowSampling,
  )
  const bins = accumulateSunBins(weather, sun.substeps, options, windowSampling)
  const build = (
    weights: Float64Array,
    beamWeight: (bin: SunBinAccumulator) => number,
  ): CumulativeSky => ({
    subdivision,
    patches: withWeights(patches, weights),
    sunDirections: bins.map((bin) => normalizeBin(bin, beamWeight(bin))),
    substepsPerHour: options.substepsPerHour,
    binningDeg: options.binningDeg,
  })
  return {
    monthly: monthly.map((weights, month) => build(weights, (bin) => at(bin.monthly, month))),
    windows: windows.map((weights, w) => build(weights, (bin) => at(bin.windows, w))),
    sampling: windowSampling.sampling,
  }
}

export const monthlyCumulativeSky = (
  weather: TmySeries,
  sun: SkySun,
  subdivision: SkySubdivision,
  options: SunBinningOptions,
): readonly CumulativeSky[] => cumulativeSkySet(weather, sun, subdivision, options).monthly

// the monthly skies partition the year, so the annual sky is their elementwise sum.
// Building it this way halves the Perez evaluation cost of a bake
export const annualFromMonthly = (monthly: readonly CumulativeSky[]): CumulativeSky => {
  const first = monthly[0]
  if (first === undefined) throw new Error('annualFromMonthly needs at least one monthly sky')
  const total = <T>(items: readonly (readonly T[])[], index: number, value: (item: T) => number) =>
    items.reduce((sum, list) => sum + (list[index] === undefined ? 0 : value(list[index])), 0)
  return {
    ...first,
    patches: first.patches.map((patch, i) => ({
      ...patch,
      cumulativeRadianceWhPerM2: total(
        monthly.map((month) => month.patches),
        i,
        (item) => item.cumulativeRadianceWhPerM2,
      ),
    })),
    sunDirections: first.sunDirections.map((bin, j) => ({
      ...bin,
      beamWeightWhPerM2: total(
        monthly.map((month) => month.sunDirections),
        j,
        (item) => item.beamWeightWhPerM2,
      ),
    })),
  }
}

// scales the sky to the PAR energy band. The photon conversion is applied in raster.ts
export const parWeightedSky = (sky: CumulativeSky, parFraction: Fraction): CumulativeSky => ({
  ...sky,
  patches: sky.patches.map((patch) => ({
    ...patch,
    cumulativeRadianceWhPerM2: patch.cumulativeRadianceWhPerM2 * parFraction,
  })),
  sunDirections: sky.sunDirections.map((bin) => ({
    ...bin,
    beamWeightWhPerM2: bin.beamWeightWhPerM2 * parFraction,
  })),
})
