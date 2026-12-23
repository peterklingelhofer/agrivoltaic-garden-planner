import type { Celsius, Degrees, EpochMillis, Millimeters } from './units'

export const HOURS_PER_TMY = 8760

export type WeatherSourceId =
  | 'open-meteo'
  | 'pvgis-sarah3'
  | 'nsrdb-psm3'
  | 'nasa-power'
  | 'user-upload'

export type DecompositionModel = 'passthrough' | 'dirint' | 'engerer2' | 'erbs'

/**
 * The component the closure of GHI = DNI cos z + DHI rewrites. The diffuse, the loosest of the
 * three, takes a miss of 5 W/m2 or more. The beam, for a source whose own beam stands at another
 * moment than its global and diffuse (PVGIS, Decision Record 2.5a), is derived again in every hour
 * that has one, whether the row misses or not
 */
export type ClosureComponent = 'diffuse' | 'beam'

export interface TmySeries {
  readonly source: WeatherSourceId
  readonly decomposition: DecompositionModel
  readonly utcOffsetHours: number
  /**
   * The IANA zone the site keeps its clock in, stamped by the site lookup. Absent on a series
   * that knows only its fixed offset, which then stands for every hour of the year
   */
  readonly timezone?: string
  readonly startUtcMillis: EpochMillis
  readonly utcMillis: Float64Array
  /**
   * Milliseconds from the start of row i's hour (`utcMillis[i]`) to the moment its irradiance
   * stands for: the middle of the hour a source averages over, or the instant it samples.
   * Negative where a source stamps a row at the end of the hour it averages.
   *
   * Set where the series is built (`src/data/tmy.ts` names each source's figure and cites where it
   * comes from) and read through `irradianceInstants` in `src/sim/solar.ts`, the one place that
   * turns a row into the instant its sun is read at (Decision Record 2.5a)
   */
  readonly irradianceOffsetMs: number
  /** Set where the series is built, as the offset is. Absent means the diffuse */
  readonly closureComponent?: ClosureComponent
  readonly ghiWM2: Float32Array
  readonly dniWM2: Float32Array
  readonly dhiWM2: Float32Array
  readonly dryBulbC: Float32Array
  readonly dewPointC: Float32Array
  readonly windSpeedMS: Float32Array
  readonly pressureMb: Float32Array
  /**
   * Rain in each hour, in millimeters, where the source carries it. Open-Meteo and NASA POWER
   * do. The PVGIS and NSRDB typical years don't. Absent means unknown: a balance
   * that finds no series falls back to the thirty-year normals
   */
  readonly precipMm?: Float32Array
  /**
   * The direction the wind blows from in each hour, degrees clockwise from north, where the
   * source carries it. All four do. A series read before the column was asked for has none, and
   * absent means unknown
   */
  readonly windDirectionDeg?: Float32Array
  readonly provenance: WeatherProvenance
}

/**
 * One calendar year as the site actually had it, kept beside the typical year assembled from
 * the same ten. The typical year is the planner's input by Decision Record 4. A measured year
 * is what a season simulation runs on, and it says which year it is (Decision Record 14)
 */
export interface MeasuredYear {
  readonly year: number
  readonly weather: TmySeries
}

export interface WeatherRecord {
  readonly typical: TmySeries
  /** Empty where the source ships a typical year and nothing else */
  readonly years: readonly MeasuredYear[]
  /**
   * The site's height above sea level in meters, as the weather body gave it, and null where it
   * gave none. Every source here answers with the elevation of the cell its year was read from,
   * so the one fetch carries both and a site lookup asks no separate elevation service
   */
  readonly elevationM: number | null
}

export interface WeatherProvenance {
  readonly datasetLabel: string
  readonly yearsCovered: readonly number[]
  readonly license: string
  readonly attribution: string
  readonly retrievedUtcMillis: EpochMillis
  readonly isTypicalMeteorologicalYear: boolean
}

export interface SolarPositionSample {
  readonly geometricElevationDeg: Degrees
  readonly apparentElevationDeg: Degrees
  readonly zenithDeg: Degrees
  readonly azimuthDeg: Degrees
  readonly declinationDeg: Degrees
  readonly hourAngleDeg: Degrees
  readonly earthRadiusVectorAu: number
  readonly relativeAirMass: number
  readonly absoluteAirMass: number
}

export interface SolarPositionSeries {
  readonly count: number
  readonly geometricElevationDeg: Float32Array
  readonly apparentElevationDeg: Float32Array
  readonly azimuthDeg: Float32Array
  readonly absoluteAirMass: Float32Array
  readonly extraterrestrialNormalWM2: Float32Array
}

export interface SunDirectionBin {
  readonly x: number
  readonly y: number
  readonly z: number
  readonly beamWeightWhPerM2: number
}

export interface SkyPatch {
  readonly index: number
  readonly altitudeDeg: Degrees
  readonly azimuthDeg: Degrees
  readonly solidAngleSr: number
  readonly cumulativeRadianceWhPerM2: number
}

export type SkySubdivision = 'tregenza-mf1' | 'reinhart-mf2' | 'reinhart-mf4'

export interface CumulativeSky {
  readonly subdivision: SkySubdivision
  readonly patches: readonly SkyPatch[]
  readonly sunDirections: readonly SunDirectionBin[]
  readonly substepsPerHour: number
  readonly binningDeg: Degrees
}

export interface ClimateNormals {
  readonly monthlyMeanTempC: readonly Celsius[]
  readonly monthlyMinTempC: readonly Celsius[]
  readonly monthlyMaxTempC: readonly Celsius[]
  readonly monthlyPrecipMm: readonly Millimeters[]
  readonly monthlyMeanDliMolM2Day: readonly number[]
  readonly heatDaysAbove30C: number
  readonly normalsPeriod: string
  /** The upstream whose daily record these were aggregated from */
  readonly source: WeatherSourceId
}
