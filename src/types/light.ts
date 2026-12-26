import type { GridSpec } from './geo'
import type { BedId } from './ids'
import type { ByMonth, Fraction, Meters, MolPerM2Day } from './units'
import type { SkySubdivision } from './weather'

export interface RasterQuality {
  readonly subdivision: SkySubdivision
  readonly sunDirectionCount: number
  // how many poses of the panels the sky was cast in: 1 for fixed rows, and for a tracking array
  // one for each group of hours that share a pose, plus the night pose where the sky view factor
  // needs one, and at most the bake's `maxSkyPoseCount` in all. A raster baked without it, such as
  // the bundled examples, leaves it out
  readonly skyPoseCount?: number
  readonly substepsPerHour: number
  readonly parFraction: Fraction
  readonly photonConversionUmolPerJ: number
  readonly interreflectionApplied: boolean
  readonly seasonalParHalfWidthFraction: Fraction
}

// 'local-clock' reads a wall-clock hour on the site's timezone, daylight saving included, or off
// its fixed UTC offset where the series names no zone. 'solar' reads apparent solar time
// (longitude plus the equation of time)
export type TimeBasis = 'local-clock' | 'solar'

// one month-set crossed with one hour range, half-open [startHour, endHour). A window is the
// union of its clauses, which is what a rule like Growing Season Hours actually specifies
export interface TimeWindowClause {
  readonly months: readonly number[]
  readonly startHour: number
  readonly endHour: number
}

export interface TimeWindowSpec {
  readonly key: string
  readonly label: string
  readonly basis: TimeBasis
  readonly clauses: readonly TimeWindowClause[]
}

export interface TimeWindowSampling {
  readonly spec: TimeWindowSpec
  readonly dayCount: number
}

export interface WindowedDli extends TimeWindowSampling {
  readonly underArrayMolM2Day: Float32Array
  readonly openSkyMolM2Day: Float32Array
}

/**
 * The light on a flat plane above the ground, over the part of the raster's grid that holds the
 * beds, in that grid's cells or, on a large plot, in cells two or more of them a side. A crop's
 * leaves stand above the soil: a panel overhead covers more of their sky than of the ground's, and a
 * panel to the side covers less of it
 */
export interface LightPlane {
  readonly heightM: Meters
  readonly grid: GridSpec
  readonly monthlyUnderArrayMolM2Day: ByMonth<Float32Array>
}

export interface DliRaster {
  readonly grid: GridSpec
  readonly skyViewFactor: Float32Array
  readonly annualUnderArrayMolM2Day: Float32Array
  readonly annualOpenSkyMolM2Day: Float32Array
  readonly monthlyUnderArrayMolM2Day: ByMonth<Float32Array>
  readonly monthlyOpenSkyMolM2Day: ByMonth<Float32Array>
  readonly windows: readonly WindowedDli[]
  /**
   * The light above the ground, the lowest plane first. Everything else here is read at the ground.
   * Empty where nothing stands over the plot, since the open sky is the same at every height
   */
  readonly planes: readonly LightPlane[]
  readonly quality: RasterQuality
}

export interface LightHomogeneity {
  readonly coefficientOfVariation: Fraction
  readonly minOverMean: Fraction
}

/** A bed's mean light on one plane above the ground, with and without the surroundings' share */
export interface BedLightAtHeight {
  readonly heightM: Meters
  readonly monthlyMeanDliMolM2Day: ByMonth<MolPerM2Day>
  readonly monthlyBakedMeanDliMolM2Day: ByMonth<MolPerM2Day>
}

export interface BedLight {
  readonly bedId: BedId
  /** How high the bed's soil stands above the ground, which a crop's own height adds to */
  readonly raisedHeightM: Meters
  readonly cellCount: number
  readonly monthlyMeanDliMolM2Day: ByMonth<MolPerM2Day>
  /**
   * The bake's own under-array mean, the panels and anything drawn. `shadedBySurroundings` leaves
   * it alone, so the design ceiling can read the array's share on its own
   */
  readonly monthlyBakedMeanDliMolM2Day: ByMonth<MolPerM2Day>
  readonly monthlyMinDliMolM2Day: ByMonth<MolPerM2Day>
  readonly monthlyOpenSkyDliMolM2Day: ByMonth<MolPerM2Day>
  readonly monthlyRsr: ByMonth<Fraction>
  readonly annualMeanDliMolM2Day: MolPerM2Day
  /**
   * How much of the sky this bed can see, averaged over its own cells: 1 is open ground, 0 is
   * roofed over.
   *
   * The raster carries this per cell, for the diffuse light and for the ground-to-module
   * inter-reflection. It's aggregated onto a bed because it answers a second question the diffuse
   * light doesn't: the same geometry that lets a bed see less sky by day lets it lose less heat to
   * the sky at night, which is the mechanism behind every claim that panels hold frost off. See
   * `src/recommend/frost.ts`
   */
  readonly skyViewFactor: Fraction
  readonly homogeneity: LightHomogeneity
  /**
   * The mean light on planes above the ground, the lowest first. Every other figure here is read at
   * the ground. A crop is judged on the light at its own height, which `light_for_crop` of the
   * crop-science core reads between these
   */
  readonly atHeights: readonly BedLightAtHeight[]
  readonly quality: RasterQuality
}

export interface GrowingWindow {
  readonly startMonth: number
  readonly endMonth: number
}

export interface SeasonLight {
  readonly bedId: BedId
  readonly window: GrowingWindow
  readonly meanDliMolM2Day: MolPerM2Day
  readonly minMonthlyDliMolM2Day: MolPerM2Day
  readonly maxMonthlyDliMolM2Day: MolPerM2Day
  readonly cumulativeRsr: Fraction
  /**
   * The season's shade from the bake alone, the panels and anything drawn, before the
   * surroundings answer
   */
  readonly bakedRsr: Fraction
  readonly daysAboveDisorderCeiling: number
}
