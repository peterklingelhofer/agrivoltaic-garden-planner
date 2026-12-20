import { banded, interval, widenBand } from '../../types/band'
import type { Banded, UncertaintyContribution } from '../../types/band'
import type { ArrayEnergy, PvChainOptions, ReferenceSystem } from '../../types/energy'
import type { PvArray } from '../../types/pv'
import type { DegreesLatitude, Degrees, Fraction, Meters, Ratio } from '../../types/units'
import type { SolarPositionSeries, TmySeries } from '../../types/weather'
import { clamp } from '../math'
import { runAnnualChain } from './chain'

/** Sole-use fixed-tilt plants are conventionally built here. The ratio scales inversely with it */
export const REFERENCE_GROUND_COVER_RATIO = 0.4 as Fraction
export const REFERENCE_GCR_BOUNDS: readonly [number, number] = [0.35, 0.45]
export const REFERENCE_DC_AC_RATIO = 1.2 as Ratio
export const REFERENCE_MAX_TILT_DEG = 35
export const REFERENCE_MIN_TILT_DEG = 10

export const REFERENCE_DEFINITION =
  'Sole-use reference: a fixed-tilt solar farm with nothing grown under it, on the same land, using the same modules, inverter model and loss stack, at ground cover ratio 0.40, equator-facing, tilted at the site latitude clamped to 10-35 degrees, DC:AC ratio 1.20. Both systems are expressed as annual AC kWh per square meter of land, land area being module aperture divided by ground cover ratio. The land equivalent ratio (LER) follows Dupraz et al. 2011'

export const referenceTiltDeg = (latitudeDeg: DegreesLatitude): Degrees =>
  clamp(Math.abs(latitudeDeg), REFERENCE_MIN_TILT_DEG, REFERENCE_MAX_TILT_DEG) as Degrees

export const referenceAzimuthDeg = (latitudeDeg: DegreesLatitude): Degrees =>
  (latitudeDeg >= 0 ? 180 : 0) as Degrees

/**
 * Same hardware, sole-use layout. Keeping the module identical is deliberate:
 * it makes the ratio isolate the agrivoltaic design decision alone, the comparison
 * Dupraz et al. 2011 make
 */
export const referenceArray = (array: PvArray, latitudeDeg: DegreesLatitude): PvArray => ({
  ...array,
  tracker: {
    mode: 'fixed',
    tiltDeg: referenceTiltDeg(latitudeDeg),
    surfaceAzimuthDeg: referenceAzimuthDeg(latitudeDeg),
  },
  geometry: {
    ...array.geometry,
    pitchM: (array.geometry.collectorWidthM / REFERENCE_GROUND_COVER_RATIO) as Meters,
  },
})

const gcrHalfWidth = (): number => {
  const [low, high] = REFERENCE_GCR_BOUNDS
  return (REFERENCE_GROUND_COVER_RATIO / low - REFERENCE_GROUND_COVER_RATIO / high) / 2
}

export const REFERENCE_DEFINITION_CONTRIBUTION: UncertaintyContribution = {
  source: 'optical-geometry',
  halfWidthFraction: gcrHalfWidth() as Fraction,
  note: `The reference is defined at ground cover ratio ${String(REFERENCE_GROUND_COVER_RATIO)}. Sole-use solar plants are built between ${String(REFERENCE_GCR_BOUNDS[0])} and ${String(REFERENCE_GCR_BOUNDS[1])}, and the electricity part of the ratio scales inversely with that choice`,
}

export const ROW_SHADING_CONTRIBUTION: UncertaintyContribution = {
  source: 'optical-geometry',
  halfWidthFraction: 0.03 as Fraction,
  note: "Row-to-row shading is averaged across the row spacing, with the outer row open on its outward side, and a dual-axis array's panels are counted one by one. The row ahead cuts each face's direct sunlight and hides part of its sky and ground, and a shaded front loses each block of cells behind a bypass diode the shade touches. It leaves out how the modules are wired into strings. The reference and the array shade themselves by different amounts, so this error doesn't cancel out of the ratio",
}

/**
 * `ROW_SHADING_CONTRIBUTION` itself, or for a plot with a dual-axis array the same band with a
 * sentence added: the bypass-diode rule moves that array's year by far more than the band, which
 * carries the rows' error only. The Rust twin is `row_shading_contribution`, and the two notes
 * match byte for byte
 */
export const rowShadingContribution = (arrays: readonly PvArray[]): UncertaintyContribution =>
  arrays.some((array) => array.tracker.mode === 'dual-axis')
    ? {
        ...ROW_SHADING_CONTRIBUTION,
        note: `${ROW_SHADING_CONTRIBUTION.note}. For a dual-axis array the bypass-diode rule moves the year by far more than this band, which carries the rows' error only`,
      }
    : ROW_SHADING_CONTRIBUTION

const energyPerLandArea = (energies: readonly ArrayEnergy[]): number => {
  const land = energies.reduce((total, entry) => total + entry.landAreaM2, 0)
  const ac = energies.reduce((total, entry) => total + entry.annualAcKwh, 0)
  return land > 0 ? ac / land : 0
}

/**
 * The electricity partial of a plot with no panels on it: a zero band, which is what `energyRatio`
 * returns for the no-array control (no land, so a midpoint of 0, and every contribution is a
 * fraction of it). Built once here so a garden with no arrays can still be planted and its
 * combinations scored, with the electricity term saying that there's none
 */
export const NO_ARRAY_ENERGY_RATIO: Banded<Fraction> = banded(
  interval(0 as Fraction, 0 as Fraction),
  0.8,
  'range',
  'optical-geometry',
  [],
)

export const energyRatioMidpoint = (
  agrivoltaic: readonly ArrayEnergy[],
  reference: readonly ArrayEnergy[],
): number => {
  const denominator = energyPerLandArea(reference)
  return denominator > 0 ? energyPerLandArea(agrivoltaic) / denominator : 0
}

const referenceOptions = (options: PvChainOptions): PvChainOptions => ({
  ...options,
  dcAcRatio: REFERENCE_DC_AC_RATIO,
})

export interface EnergyRatioResult {
  readonly ratio: Banded<Fraction>
  readonly reference: ReferenceSystem
  readonly referenceEnergies: readonly ArrayEnergy[]
}

/**
 * The electricity term of the agrivoltaic land equivalent ratio. The band is
 * built from named contributions: the reference-system
 * definition dominates, the cell-temperature model form is measured by running
 * the chain both ways, and the shading treatment is the one term that doesn't
 * cancel between numerator and denominator
 */
export const energyRatio = (
  arrays: readonly PvArray[],
  agrivoltaic: readonly ArrayEnergy[],
  latitudeDeg: DegreesLatitude,
  weather: TmySeries,
  position: SolarPositionSeries,
  options: PvChainOptions,
): EnergyRatioResult => {
  const refOptions = referenceOptions(options)
  const references = arrays.map((array) =>
    runAnnualChain(referenceArray(array, latitudeDeg), weather, position, refOptions, latitudeDeg),
  )
  const midpoint = energyRatioMidpoint(agrivoltaic, references)

  const alternate: PvChainOptions = {
    ...options,
    cellTemperatureModel: options.cellTemperatureModel === 'faiman' ? 'sapm' : 'faiman',
  }
  const alternateRatio = energyRatioMidpoint(
    arrays.map((array) => runAnnualChain(array, weather, position, alternate, latitudeDeg)),
    arrays.map((array) =>
      runAnnualChain(
        referenceArray(array, latitudeDeg),
        weather,
        position,
        { ...alternate, dcAcRatio: REFERENCE_DC_AC_RATIO },
        latitudeDeg,
      ),
    ),
  )
  const modelSpread = midpoint > 0 ? Math.abs(alternateRatio - midpoint) / (2 * midpoint) : 0

  const cellTemperatureContribution: UncertaintyContribution = {
    source: 'optical-geometry',
    halfWidthFraction: modelSpread as Fraction,
    note: `Measured spread between the Faiman and Sandia cell-temperature models, ${(modelSpread * 200).toFixed(2)} percent of the ratio. It's small because both systems are run through the same model`,
  }

  const contributions = [
    REFERENCE_DEFINITION_CONTRIBUTION,
    rowShadingContribution(arrays),
    cellTemperatureContribution,
  ]
  const ratio = contributions.reduce(
    widenBand<Fraction>,
    banded(
      interval(midpoint as Fraction, midpoint as Fraction),
      0.8,
      'range',
      'optical-geometry',
      [],
    ),
  )

  return {
    ratio,
    referenceEnergies: references,
    reference: {
      groundCoverRatio: REFERENCE_GROUND_COVER_RATIO,
      tiltDeg: referenceTiltDeg(latitudeDeg),
      surfaceAzimuthDeg: referenceAzimuthDeg(latitudeDeg),
      dcAcRatio: REFERENCE_DC_AC_RATIO,
      definition: REFERENCE_DEFINITION,
      annualAcKwhPerM2Land: energyPerLandArea(references),
    },
  }
}
