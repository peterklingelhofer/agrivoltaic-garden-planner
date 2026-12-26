import type { Bed } from '../types/garden'
import type { Polygon2D, Ring2D } from '../types/geo'
import type {
  BedLight,
  DliRaster,
  GrowingWindow,
  LightHomogeneity,
  SeasonLight,
} from '../types/light'
import type { Fraction, MolPerM2Day } from '../types/units'
import { at, clamp } from './math'
import { byMonth, monthValue, relativeShadeRatio } from './units'

/** The cells a footprint reaches, and the share of each cell's square that lies inside it */
export interface CellShares {
  readonly indices: Uint32Array
  readonly shares: Float64Array
}

// a share or a difference of shares under this is float rounding
const SHARE_ROUNDING = 1e-9

type Corner = readonly [number, number]

// the part of a ring on one side of a line of constant x (axis 0) or constant y (axis 1), one step
// of Sutherland and Hodgman's clip
const clipToSide = (
  ring: readonly Corner[],
  axis: 0 | 1,
  limit: number,
  keepBelow: boolean,
): Corner[] => {
  const kept: Corner[] = []
  for (let i = 0; i < ring.length; i += 1) {
    const from = ring[i] as Corner
    const to = ring[(i + 1) % ring.length] as Corner
    const fromKept = keepBelow ? from[axis] <= limit : from[axis] >= limit
    const toKept = keepBelow ? to[axis] <= limit : to[axis] >= limit
    if (fromKept) kept.push(from)
    if (fromKept === toKept) continue
    const t = (limit - from[axis]) / (to[axis] - from[axis])
    kept.push([from[0] + t * (to[0] - from[0]), from[1] + t * (to[1] - from[1])])
  }
  return kept
}

// the area of a ring inside the square of side `sideM` with its lower corner at (minXM, minYM). A
// ring that isn't convex can leave the clip running back over the square's sides, and those runs
// cancel in the shoelace sum
const areaInSquare = (ring: Ring2D, minXM: number, minYM: number, sideM: number): number => {
  let part = ring.map((point): Corner => [point.xM - minXM, point.yM - minYM])
  part = clipToSide(part, 0, 0, false)
  part = clipToSide(part, 0, sideM, true)
  part = clipToSide(part, 1, 0, false)
  part = clipToSide(part, 1, sideM, true)
  let twice = 0
  for (let i = 0; i < part.length; i += 1) {
    const from = part[i] as Corner
    const to = part[(i + 1) % part.length] as Corner
    twice += from[0] * to[1] - to[0] * from[1]
  }
  return Math.abs(twice) / 2
}

/**
 * Every cell the footprint reaches, with the share of its square inside the footprint, a hole's
 * area taken off.
 *
 * A 30 by 20 m plot at 0.12 m has forty thousand cells. Only a cell that the footprint's own
 * bounding box touches can hold a part of it, so only those rows and columns are tried, clamped to
 * the grid for a footprint that hangs off its edge or stands wholly outside it
 */
export const cellSharesInPolygon = (
  raster: Pick<DliRaster, 'grid'>,
  footprint: Polygon2D,
): CellShares => {
  const { extent, cellSizeM, cols, rows } = raster.grid
  let minX = Infinity
  let maxX = -Infinity
  let minY = Infinity
  let maxY = -Infinity
  for (const point of footprint.exterior) {
    minX = Math.min(minX, point.xM)
    maxX = Math.max(maxX, point.xM)
    minY = Math.min(minY, point.yM)
    maxY = Math.max(maxY, point.yM)
  }
  const colStart = clamp(Math.floor((minX - extent.minXM) / cellSizeM), 0, cols - 1)
  const colEnd = clamp(Math.floor((maxX - extent.minXM) / cellSizeM), 0, cols - 1)
  const rowStart = clamp(Math.floor((minY - extent.minYM) / cellSizeM), 0, rows - 1)
  const rowEnd = clamp(Math.floor((maxY - extent.minYM) / cellSizeM), 0, rows - 1)
  const indices: number[] = []
  const shares: number[] = []
  for (let row = rowStart; row <= rowEnd; row += 1) {
    const cellMinY = extent.minYM + row * cellSizeM
    for (let col = colStart; col <= colEnd; col += 1) {
      const cellMinX = extent.minXM + col * cellSizeM
      let areaM2 = areaInSquare(footprint.exterior, cellMinX, cellMinY, cellSizeM)
      for (const hole of footprint.holes) {
        areaM2 -= areaInSquare(hole, cellMinX, cellMinY, cellSizeM)
      }
      const share = Math.min(areaM2 / cellSizeM ** 2, 1)
      if (share < SHARE_ROUNDING) continue
      indices.push(row * cols + col)
      shares.push(share)
    }
  }
  return { indices: Uint32Array.from(indices), shares: Float64Array.from(shares) }
}

export const gather = (values: Float32Array, indices: Uint32Array): Float32Array => {
  const out = new Float32Array(indices.length)
  for (let i = 0; i < indices.length; i += 1) out[i] = at(values, at(indices, i))
  return out
}

/** The mean over a footprint: each cell's value weighted by the cell's share */
export const areaMean = (values: ArrayLike<number>, shares: Float64Array): number => {
  let total = 0
  let weight = 0
  let least = Infinity
  let most = -Infinity
  for (let i = 0; i < values.length; i += 1) {
    const value = at(values, i)
    total += value * at(shares, i)
    weight += at(shares, i)
    least = Math.min(least, value)
    most = Math.max(most, value)
  }
  // rounding can put the quotient a last digit outside the values it averages
  return weight > 0 ? clamp(total / weight, least, most) : 0
}

// the least share a cell needs to count toward the darkest figure and the cell count: a half, which
// along a straight edge takes the cells whose centers the footprint holds. A footprint too narrow
// to hold half of any cell takes the cells it covers the most of
const countedShare = (shares: Float64Array): number =>
  shares.reduce((largest, share) => Math.max(largest, Math.min(share, 0.5)), 0) - SHARE_ROUNDING

/** The darkest value among the cells that count (`countedShare`) */
export const darkestCell = (values: Float32Array, shares: Float64Array): number => {
  if (values.length === 0) return 0
  const least = countedShare(shares)
  let smallest = Infinity
  for (let i = 0; i < values.length; i += 1) {
    if (at(shares, i) >= least) smallest = Math.min(smallest, at(values, i))
  }
  return smallest
}

export const homogeneity = (values: Float32Array, shares: Float64Array): LightHomogeneity => {
  const average = areaMean(values, shares)
  if (values.length === 0 || average <= 0) {
    return { coefficientOfVariation: 0 as Fraction, minOverMean: 0 as Fraction }
  }
  const variance = areaMean(
    Float64Array.from(values, (value) => (value - average) ** 2),
    shares,
  )
  return {
    coefficientOfVariation: (Math.sqrt(variance) / average) as Fraction,
    minOverMean: clamp(darkestCell(values, shares) / average, 0, 1) as Fraction,
  }
}

export const bedLight = (
  raster: DliRaster,
  bed: Pick<Bed, 'id' | 'footprint' | 'raisedHeightM'>,
): BedLight => {
  const { indices, shares } = cellSharesInPolygon(raster, bed.footprint)
  const monthlyUnder = byMonth((month) =>
    gather(monthValue(raster.monthlyUnderArrayMolM2Day, month), indices),
  )
  const monthlyOpen = byMonth((month) =>
    gather(monthValue(raster.monthlyOpenSkyMolM2Day, month), indices),
  )
  const annualUnder = gather(raster.annualUnderArrayMolM2Day, indices)
  const monthlyMean = byMonth(
    (month) => areaMean(monthValue(monthlyUnder, month), shares) as MolPerM2Day,
  )
  const monthlyOpenMean = byMonth(
    (month) => areaMean(monthValue(monthlyOpen, month), shares) as MolPerM2Day,
  )
  const least = countedShare(shares)
  return {
    bedId: bed.id,
    raisedHeightM: bed.raisedHeightM,
    cellCount: shares.filter((share) => share >= least).length,
    monthlyMeanDliMolM2Day: monthlyMean,
    // the same figures until `shadedBySurroundings` dims the first and leaves this one as baked
    monthlyBakedMeanDliMolM2Day: monthlyMean,
    monthlyMinDliMolM2Day: byMonth(
      (month) => darkestCell(monthValue(monthlyUnder, month), shares) as MolPerM2Day,
    ),
    monthlyOpenSkyDliMolM2Day: monthlyOpenMean,
    monthlyRsr: byMonth((month) =>
      relativeShadeRatio(monthValue(monthlyMean, month), monthValue(monthlyOpenMean, month)),
    ),
    annualMeanDliMolM2Day: areaMean(annualUnder, shares) as MolPerM2Day,
    skyViewFactor: clamp(areaMean(gather(raster.skyViewFactor, indices), shares), 0, 1) as Fraction,
    homogeneity: homogeneity(annualUnder, shares),
    atHeights: raster.planes.map((plane) => {
      const cells = cellSharesInPolygon(plane, bed.footprint)
      const mean = byMonth(
        (month) =>
          areaMean(
            gather(monthValue(plane.monthlyUnderArrayMolM2Day, month), cells.indices),
            cells.shares,
          ) as MolPerM2Day,
      )
      return {
        heightM: plane.heightM,
        monthlyMeanDliMolM2Day: mean,
        monthlyBakedMeanDliMolM2Day: mean,
      }
    }),
    quality: raster.quality,
  }
}

// inclusive month span. A window that wraps the new year (start > end) runs through December
export const monthsInWindow = (window: GrowingWindow): number[] => {
  const start = clamp(Math.trunc(window.startMonth), 1, 12)
  const end = clamp(Math.trunc(window.endMonth), 1, 12)
  const months: number[] = []
  for (let month = start; ; month = (month % 12) + 1) {
    months.push(month - 1)
    if (month === end) break
  }
  return months
}

export const DAYS_PER_MONTH = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] as const

export const seasonLight = (
  light: BedLight,
  window: GrowingWindow,
  disorderCeiling: MolPerM2Day | null,
): SeasonLight => {
  const months = monthsInWindow(window)
  let weightedUnder = 0
  let weightedBaked = 0
  let weightedOpen = 0
  let days = 0
  let daysAboveDisorderCeiling = 0
  let smallest = Infinity
  let largest = -Infinity
  for (const month of months) {
    const monthDays = DAYS_PER_MONTH[month] ?? 30
    const under = monthValue(light.monthlyMeanDliMolM2Day, month) as number
    weightedUnder += under * monthDays
    weightedBaked += (monthValue(light.monthlyBakedMeanDliMolM2Day, month) as number) * monthDays
    weightedOpen += (monthValue(light.monthlyOpenSkyDliMolM2Day, month) as number) * monthDays
    days += monthDays
    smallest = Math.min(smallest, under)
    largest = Math.max(largest, under)
    if (disorderCeiling !== null && under > disorderCeiling) daysAboveDisorderCeiling += monthDays
  }
  const meanUnder = days > 0 ? weightedUnder / days : 0
  const meanBaked = days > 0 ? weightedBaked / days : 0
  const meanOpen = days > 0 ? weightedOpen / days : 0
  return {
    bedId: light.bedId,
    window,
    meanDliMolM2Day: meanUnder as MolPerM2Day,
    minMonthlyDliMolM2Day: (smallest === Infinity ? 0 : smallest) as MolPerM2Day,
    maxMonthlyDliMolM2Day: (largest === -Infinity ? 0 : largest) as MolPerM2Day,
    // RSR is season-cumulative, one ratio for the whole season (Decision Record section 6)
    cumulativeRsr: relativeShadeRatio(meanUnder as MolPerM2Day, meanOpen as MolPerM2Day),
    bakedRsr: relativeShadeRatio(meanBaked as MolPerM2Day, meanOpen as MolPerM2Day),
    daysAboveDisorderCeiling,
  }
}
