import { CROWN_TRANSMITTANCE_IN_LEAF, CROWN_TRANSMITTANCE_LEAFLESS } from '../data/canopy'
import { equatorFacingAzimuth } from '../sim/geometry'
import type { Bed, GardenPlot, Obstruction } from '../types/garden'
import { irrigationOf } from '../types/garden'
import type { Extent2D, LatLon, Polygon2D, Ring2D, Vec2M } from '../types/geo'
import { DEFAULT_GROUND_COVER } from '../types/ground'
import type { GrowingWindow } from '../types/light'
import { arrayId, bedId, obstructionId, plotId, siteId } from '../types/ids'
import type { ModuleSpec, PvArray, RowGeometry, TrackerConfig } from '../types/pv'
import type { SimulationState } from '../types/simulation'
import type { Site, SoilProfile } from '../types/site'
import {
  degrees,
  degreesLatitude,
  degreesLongitude,
  fraction,
  meters,
  wattsPeak,
} from '../types/units'
import { withDerived } from './derive'
import {
  centroidOf,
  extentOf,
  extentSize,
  metersBetween,
  pointInPolygon,
  polygonAreaM2,
  polygonOf,
  polygonsOverlap,
  rectangleOf,
  rectangleRing,
  vec2,
} from './geom'
import type { EffectSettings, OverlaySettings, WildlifeChoices } from './slices'

export const DEFAULT_LOCATION: LatLon = {
  latitudeDeg: degreesLatitude(42.3736),
  longitudeDeg: degreesLongitude(-72.5199),
}

export const DEFAULT_LOCATION_LABEL = 'Amherst, Massachusetts'

/** The months every compliance regime and every seasonal aggregate in this app is read over */
export const SIM_GROWING_WINDOW: GrowingWindow = { startMonth: 4, endMonth: 9 }

export const DEFAULT_OVERLAY: OverlaySettings = {
  visible: true,
  slice: 'annual',
  channel: 'dli',
  opacity: 0.75,
}

/**
 * On by default because the occlusion is a correction: without it the renderer
 * lights shaded ground off the whole hemisphere and reads it 1.33x too bright. A grower whose
 * machine can't afford it can switch it off and see the same scene, brighter under the panels
 */
export const DEFAULT_EFFECTS: EffectSettings = {
  ambientOcclusion: true,
}

/**
 * Off, both of them, for the reason on the value below. Neither is a filter: both nudge the order
 * crops come back in and take nothing off the list, and the guided path asks about each in its own
 * step, so a grower who wants either is two presses from switching it on
 */
export const DEFAULT_WILDLIFE: WildlifeChoices = {
  // off, both of them: on by default, a request for "Tomatoes, peppers and berries"
  // came back as hops, sorrel and tomatillo, from two questions that explain themselves poorly
  favorNative: false,
  favorPollinators: false,
}

export const DEFAULT_MODULE: ModuleSpec = {
  widthM: meters(1.134),
  heightM: meters(1.762),
  nameplateWp: wattsPeak(430),
  bifacialityFactor: fraction(0.7),
  transmittanceFraction: fraction(0),
  rearReflectance: fraction(0.05),
  backsheet: 'glass-glass',
}

export const DEFAULT_ROW_GEOMETRY: RowGeometry = {
  collectorWidthM: meters(3.524),
  pitchM: meters(9),
  rowLengthM: meters(12 * DEFAULT_MODULE.widthM),
  rowCount: 3,
  modulesPerRow: 12,
  clearanceHeightM: meters(2.5),
  rowAzimuthDeg: degrees(90),
  originM: vec2(0, 0),
}

export const DEFAULT_TRACKER: TrackerConfig = {
  mode: 'fixed',
  tiltDeg: degrees(25),
  surfaceAzimuthDeg: degrees(180),
}

/** True for an array still facing one of the two starting directions, whichever hemisphere */
const facesStartingDirection = (array: PvArray): boolean =>
  array.tracker.mode === 'fixed' &&
  (array.tracker.surfaceAzimuthDeg === 0 || array.tracker.surfaceAzimuthDeg === 180)

/**
 * A fixed array still on a starting direction, turned to face the equator at this latitude, and
 * every other array as it was passed. The starting array faces south, which is away from the sun
 * south of the equator, so a place that resolves turns such an array (`resolveSite` in the store)
 * and one new to the plot is turned as it's added (`upsertArray`)
 */
export const turnedToEquator = (array: PvArray, latitudeDeg: number): PvArray => {
  if (array.tracker.mode !== 'fixed' || !facesStartingDirection(array)) return array
  const surfaceAzimuthDeg = equatorFacingAzimuth(latitudeDeg)
  return array.tracker.surfaceAzimuthDeg === surfaceAzimuthDeg
    ? array
    : { ...array, tracker: { ...array.tracker, surfaceAzimuthDeg } }
}

export const DEFAULT_SOIL: SoilProfile = {
  phUnits: 6.5,
  textureClass: 'loam',
  drainage: 'well',
  effectiveDepthM: meters(0.6),
  organicMatterFraction: fraction(0.04),
  sourceId: 'default',
}

/**
 * The soil a bed starts from: the place's own reading once the lookup has landed, the assumed
 * loam before it. Only the pH and its source are the place's, because what a raised bed is
 * filled with is nobody's to know
 */
export const soilForSite = (site: Site | null): SoilProfile =>
  site === null
    ? DEFAULT_SOIL
    : {
        ...DEFAULT_SOIL,
        phUnits: Math.round(site.soil.phUnits * 10) / 10,
        sourceId: site.soil.sourceId,
      }

export const makeArray = (index: number, patch: Partial<PvArray> = {}): PvArray =>
  withDerived({
    id: arrayId(`array-${index}`),
    label: `Array ${index}`,
    geometry: DEFAULT_ROW_GEOMETRY,
    tracker: DEFAULT_TRACKER,
    module: DEFAULT_MODULE,
    derived: {
      groundCoverRatio: fraction(0),
      projectedGroundCoverRatio: fraction(0),
      maxHeightM: meters(0),
      nameplateDcKw: 0 as PvArray['derived']['nameplateDcKw'],
      nameplateAcKw: 0 as PvArray['derived']['nameplateAcKw'],
    },
    ...patch,
  })

/** The lowest number, from 1, that no id in the list has taken as `prefix-N`, for any prefix */
const lowestFreeIndex = (
  items: readonly { readonly id: string }[],
  ...prefixes: readonly string[]
): number => {
  const taken = new Set<string>(items.map((item) => item.id))
  let index = 1
  while (prefixes.some((prefix) => taken.has(`${prefix}-${String(index)}`))) index += 1
  return index
}

/**
 * The number for the next bed: the lowest one nothing has already taken.
 *
 * `beds.length + 1` collides the moment a bed in the middle is removed. Three beds less Bed 2 is a
 * list of length two, so the next bed would be "Bed 3" again, and the two callers would fail
 * differently on it. `commitDraft` appends, so a drawn bed would leave the plot holding two beds
 * with the same id. `upsertBed` matches on id, so the agent's `add-bed` would REPLACE the existing
 * Bed 3, plantings and all, and say it had added one.
 *
 * The lowest free number wins over highest plus one, so deleting a bed and drawing another gives back the
 * name that was just freed, without climbing forever
 */
export const nextBedIndex = (beds: readonly Bed[]): number => lowestFreeIndex(beds, 'bed')

/**
 * The number for the next array: the lowest one nothing has already taken.
 *
 * `arrays.length + 1` collides once any array but the last is removed. Three arrays less Array 2
 * is a list of length two, so the next one would be "Array 3" again. `upsertArray` matches on id,
 * so that replaces the Array 3 already there and adds nothing
 */
export const nextArrayIndex = (arrays: readonly PvArray[]): number =>
  lowestFreeIndex(arrays, 'array')

/**
 * The number for the next house or tree: the lowest one nothing has already taken.
 *
 * Houses and trees share one run of numbers, so a house then a tree are `house-1` and `tree-2`.
 * `obstructions.length + 1` collides once any obstruction but the last is removed. Two trees less
 * the first is a list of length one, so the next tree would be "Tree 2" again. `addHouse` and
 * `addTree` both append, so the plot would hold two obstructions with one id
 */
export const nextObstructionIndex = (obstructions: readonly Obstruction[]): number =>
  lowestFreeIndex(obstructions, 'house', 'tree')

/** How high a bed's soil stands above the ground as the app builds one */
export const RAISED_BED_HEIGHT_M = meters(0.35)

/** The sides of the bed `makeBed` lays, the short one in reach from both long ones */
const BED_LENGTH_M = 8
const BED_ACROSS_M = 1.4

/** Where the row the defaults lay out puts bed `index`, each one 3 m north of the one before */
const rowSpot = (index: number): Vec2M => vec2(0, -6 + index * 3)

/**
 * A bed as the app builds one. With no footprint in `patch` it lies on the row the defaults lay
 * out, or, given the plot it's for, where `newBedFootprint` finds room on that plot
 */
export const makeBed = (index: number, patch: Partial<Bed> = {}, within?: GardenPlot): Bed => {
  const footprint =
    patch.footprint ??
    (within === undefined
      ? polygonOf(rectangleRing(rowSpot(index), BED_LENGTH_M, BED_ACROSS_M))
      : newBedFootprint(within, index))
  return {
    id: bedId(`bed-${index}`),
    label: `Bed ${index}`,
    footprint,
    areaM2: polygonAreaM2(footprint),
    soil: DEFAULT_SOIL,
    irrigation: irrigationOf('drip'),
    raisedHeightM: RAISED_BED_HEIGHT_M,
    modifiers: [],
    waterHarvesting: [],
    plantings: [],
    ...patch,
    ...(patch.footprint ? { areaM2: polygonAreaM2(patch.footprint) } : {}),
  }
}

/** The paths a new bed tries to leave around itself, widest first, down to touching */
const NEW_BED_PATHS_M = [0.5, 0.1, 0]
/**
 * The sizes a new bed is tried at, in tenths of the usual one: down to half to stay clear of what
 * is there, then on to three tenths for an outline that holds nothing bigger. On a plot at least
 * 1.4 m across, three tenths is 0.42 m, over the 0.3 m that `BedSizeFields` calls a path
 */
const NEW_BED_TENTHS = [
  [10, 9, 8, 7, 6, 5],
  [4, 3],
]
/** How far apart the spots tried are, and the most steps across a long plot, so a press is quick */
const SPOT_STEP_M = 0.25
const SPOT_STEPS_MAX = 80
/** So a bed flush with the fence or with another bed still counts as inside and clear */
const SLACK_M = 0.001

interface BedSize {
  readonly widthM: number
  readonly depthM: number
}

/** Something a new bed can't reach into. `shape` is null where its box is the whole of it */
interface Barrier {
  readonly box: Extent2D
  readonly shape: Polygon2D | null
}

const barrierOf = (ring: Ring2D, fillsItsBox: boolean): Barrier => ({
  box: extentOf([ring]),
  shape: fillsItsBox ? null : polygonOf(ring),
})

const ringAt = (center: Vec2M, { widthM, depthM }: BedSize): Polygon2D =>
  polygonOf(rectangleRing(center, widthM, depthM))

/** In whole square millimeters, so two sizes compare without a rounding slip */
const areaOf = ({ widthM, depthM }: BedSize): number => Math.round(widthM * depthM * 1e6)

/**
 * The sizes largest first, in groups of about one area: each group is the largest size left and
 * every one at least nine tenths of it. Sizes of equal area stay in the order given
 */
const groupsByArea = (sizes: readonly BedSize[]): readonly (readonly BedSize[])[] => {
  const groups: BedSize[][] = []
  for (const size of [...sizes].sort((a, b) => areaOf(b) - areaOf(a))) {
    const group = groups.at(-1)
    const largest = group?.[0]
    if (largest !== undefined && 10 * areaOf(size) >= 9 * areaOf(largest)) group?.push(size)
    else groups.push([size])
  }
  return groups
}

/**
 * True where the rectangle about `center` shares ground with any of the barriers. The boxes are
 * compared first, which settles the far ones and every upright rectangle without the exact test
 */
const reaches = (
  center: Vec2M,
  halfWidthM: number,
  halfDepthM: number,
  barriers: readonly Barrier[],
): boolean =>
  barriers.some(
    ({ box, shape }) =>
      center.xM - halfWidthM < box.maxXM &&
      center.xM + halfWidthM > box.minXM &&
      center.yM - halfDepthM < box.maxYM &&
      center.yM + halfDepthM > box.minYM &&
      (shape === null ||
        polygonsOverlap(ringAt(center, { widthM: 2 * halfWidthM, depthM: 2 * halfDepthM }), shape)),
  )

/**
 * Where "Add bed" lays bed `index`.
 *
 * The row's own spot comes first, at the usual size, when it's inside the outline and clear of
 * every bed, house and tree. Otherwise the sizes are the usual bed east to west and north to
 * south, each cut to the plot's box and taken down a tenth at a time to half, and they're tried
 * largest first. Sizes within a tenth of each other in area are tried together: with a 0.5 m path
 * around the bed, then 0.1 m, then none, and at each path east to west before north to south. Each
 * takes the clear spot nearest the row's, and the first one found is the bed.
 *
 * Where nothing is clear the bed lies over what's there, at the first of those sizes the outline
 * holds, as far from the other middles as it can. An outline that holds none of those sizes is
 * tried at four and three tenths the same way, and one that holds none of those either gets the
 * row's spot.
 *
 * It has two limits. The spots tried are a grid, the row's own, the ones flush with a corner of
 * the outline and the ones a path from a bed, house or tree. Nothing rests a bed against a slanted
 * side, so on an outline with slanted sides a bed that only just fits can be missed. And the sizes
 * are tenths of the usual bed cut to the plot's own box, so on a plot under 1 m across a bed can
 * come out narrower than the 0.3 m `BedSizeFields` takes
 */
export const newBedFootprint = (plot: GardenPlot, index = nextBedIndex(plot.beds)): Polygon2D => {
  const { boundary } = plot
  const row = rowSpot(index)
  const taken = [...plot.beds, ...plot.obstructions].map((item) => item.footprint)
  const things = taken.map(({ exterior }) => barrierOf(exterior, rectangleOf(exterior) !== null))
  const rings = [boundary.exterior, ...boundary.holes]
  const sides = rings.flatMap((ring) =>
    ring.map((from, i) => {
      const to = ring[(i + 1) % ring.length] ?? from
      return barrierOf([from, to], from.xM === to.xM || from.yM === to.yM)
    }),
  )
  // inside when its middle is and no side of the outline reaches into it, which holds for a
  // notch as well as for a corner
  const isInside = (center: Vec2M, { widthM, depthM }: BedSize): boolean =>
    pointInPolygon(boundary, center.xM, center.yM) &&
    !reaches(center, widthM / 2 - SLACK_M, depthM / 2 - SLACK_M, sides)
  const isClear = (center: Vec2M, { widthM, depthM }: BedSize, pathM: number): boolean =>
    !reaches(center, widthM / 2 + pathM - SLACK_M, depthM / 2 + pathM - SLACK_M, things)
  const usual = { widthM: BED_LENGTH_M, depthM: BED_ACROSS_M }
  if (isInside(row, usual) && isClear(row, usual, 0)) return ringAt(row, usual)

  const box = extentOf([boundary.exterior])
  const [boxWidthM, boxDepthM] = extentSize(box)
  const stepM = Math.max(SPOT_STEP_M, Math.max(boxWidthM, boxDepthM) / SPOT_STEPS_MAX)
  const corners = rings.flat()
  // the middles worth trying along one axis, running outward from the row's own: a grid, the
  // row's own, each one flush with a corner of the outline, and each one a path away from a thing
  // there, so a gap that only just fits isn't stepped over
  const along = (lowM: number, highM: number, rowM: number, others: readonly number[]) => {
    if (highM < lowM - SLACK_M) return []
    const count = Math.max(1, Math.ceil((highM - lowM) / stepM))
    const grid = Array.from({ length: count + 1 }, (_, i) => lowM + ((highM - lowM) * i) / count)
    const fitted = [rowM, ...others].filter((at) => at >= lowM && at <= highM)
    return [...new Set([...grid, ...fitted])].sort(
      (a, b) => Math.abs(a - rowM) - Math.abs(b - rowM),
    )
  }
  const middles = ({ widthM, depthM }: BedSize, pathM: number) => ({
    xs: along(box.minXM + widthM / 2, box.maxXM - widthM / 2, row.xM, [
      ...corners.flatMap(({ xM }) => [xM - widthM / 2, xM + widthM / 2]),
      ...things.flatMap(({ box: thing }) => [
        thing.minXM - pathM - widthM / 2,
        thing.maxXM + pathM + widthM / 2,
      ]),
    ]),
    ys: along(box.minYM + depthM / 2, box.maxYM - depthM / 2, row.yM, [
      ...corners.flatMap(({ yM }) => [yM - depthM / 2, yM + depthM / 2]),
      ...things.flatMap(({ box: thing }) => [
        thing.minYM - pathM - depthM / 2,
        thing.maxYM + pathM + depthM / 2,
      ]),
    ]),
  })
  // the spot nearest the row's that passes. Both lists run outward, so each loop stops once
  // nothing left in it can be nearer
  const nearest = (size: BedSize, pathM: number, passes: (center: Vec2M) => boolean) => {
    const { xs, ys } = middles(size, pathM)
    let best: Vec2M | undefined
    let bestM = Infinity
    for (const x of xs) {
      if (Math.abs(x - row.xM) >= bestM) break
      for (const y of ys) {
        const awayM = Math.hypot(x - row.xM, y - row.yM)
        if (awayM >= bestM) break
        const center = vec2(x, y)
        if (!passes(center)) continue
        best = center
        bestM = awayM
        break
      }
    }
    return best
  }
  const fitsInside = (size: BedSize): boolean =>
    nearest(size, 0, (center) => isInside(center, size)) !== undefined
  // nothing is clear, so its middle goes as far from the others as it can, where it shows
  const farthest = (size: BedSize): Polygon2D => {
    const { xs, ys } = middles(size, 0)
    const others = taken.map(({ exterior }) => centroidOf(exterior))
    let best = row
    let bestM = -1
    for (const center of xs.flatMap((x) => ys.map((y) => vec2(x, y)))) {
      const apartM = Math.min(...others.map((other) => metersBetween(other, center)))
      if (apartM <= bestM || !isInside(center, size)) continue
      best = center
      bestM = apartM
    }
    return ringAt(best, size)
  }

  // the usual bed each way, cut to the plot's box
  const eastWest = {
    widthM: Math.min(BED_LENGTH_M, boxWidthM),
    depthM: Math.min(BED_ACROSS_M, boxDepthM),
  }
  const northSouth = {
    widthM: Math.min(BED_ACROSS_M, boxWidthM),
    depthM: Math.min(BED_LENGTH_M, boxDepthM),
  }

  for (const tier of NEW_BED_TENTHS) {
    // east to west ahead of north to south, which decides between two of one area
    const listed = [eastWest, northSouth].flatMap(({ widthM, depthM }) =>
      tier.map((tenths) => ({
        widthM: (widthM * tenths) / 10,
        depthM: (depthM * tenths) / 10,
      })),
    )
    const held: BedSize[] = []
    for (const group of groupsByArea(listed)) {
      // only the sizes the outline can hold, so no path is searched for one it can't
      const inTurn = listed.filter((size) => group.includes(size) && fitsInside(size))
      held.push(...inTurn)
      for (const pathM of NEW_BED_PATHS_M) {
        for (const size of inTurn) {
          const spot = nearest(
            size,
            pathM,
            (center) => isClear(center, size, pathM) && isInside(center, size),
          )
          if (spot !== undefined) return ringAt(spot, size)
        }
      }
    }
    // the first one tried that the outline holds
    const [over] = held
    if (over !== undefined) return farthest(over)
  }
  return ringAt(row, usual)
}

/** Ground to eaves, and the two sides in plot meters, for the house `addHouse` draws */
const HOUSE_WIDTH_M = 10
const HOUSE_DEPTH_M = 8
const HOUSE_HEIGHT_M = 6
/** Clear of the boundary, so the house's own shadow reaches the plot when the sun is low */
const HOUSE_SETBACK_M = 2

/**
 * The house `addHouse` draws: 10 by 8 m, 6 m to the eaves, centered on the boundary's east-west
 * center and standing just outside it on the side the sun crosses at midday, so its shadow falls
 * across the plot (Decision Record 26)
 */
export const makeHouse = (
  index: number,
  boundary: Polygon2D,
  side: 'south' | 'north',
): Obstruction => {
  const extent = extentOf([boundary.exterior])
  const centerXM = (extent.minXM + extent.maxXM) / 2
  const setbackM = HOUSE_SETBACK_M + HOUSE_DEPTH_M / 2
  const centerYM = side === 'south' ? extent.minYM - setbackM : extent.maxYM + setbackM
  return {
    id: obstructionId(`house-${index}`),
    kind: 'house',
    label: `House ${index}`,
    footprint: polygonOf(rectangleRing(vec2(centerXM, centerYM), HOUSE_WIDTH_M, HOUSE_DEPTH_M)),
    heightM: meters(HOUSE_HEIGHT_M),
  }
}

/** A crown 5 by 5 m, 2 m up to 7 m, for the tree `addTree` draws */
const TREE_WIDTH_M = 5
const TREE_DEPTH_M = 5
const TREE_CROWN_BASE_M = 2
const TREE_HEIGHT_M = 7
/** Clear of the boundary on the equator side, the same setback the default house stands at */
const TREE_SETBACK_M = 2
/** East of the boundary's center, so a house and a tree added together don't share ground */
const TREE_EAST_OFFSET_M = 8

/**
 * The tree `addTree` draws: a 5 by 5 m crown from 2 up to 7 m, deciduous, its transmittance the
 * two cited Konarska et al. 2014 figures, standing 8 m east of the boundary's center and just
 * outside it on the equator side like the default house, so the two don't share ground
 * (Decision Record 26)
 */
export const makeTree = (
  index: number,
  boundary: Polygon2D,
  side: 'south' | 'north',
): Obstruction => {
  const extent = extentOf([boundary.exterior])
  const centerXM = (extent.minXM + extent.maxXM) / 2 + TREE_EAST_OFFSET_M
  const setbackM = TREE_SETBACK_M + TREE_DEPTH_M / 2
  const centerYM = side === 'south' ? extent.minYM - setbackM : extent.maxYM + setbackM
  return {
    id: obstructionId(`tree-${index}`),
    kind: 'tree',
    label: `Tree ${index}`,
    footprint: polygonOf(rectangleRing(vec2(centerXM, centerYM), TREE_WIDTH_M, TREE_DEPTH_M)),
    crownBaseM: meters(TREE_CROWN_BASE_M),
    heightM: meters(TREE_HEIGHT_M),
    evergreen: false,
    transmittance: CROWN_TRANSMITTANCE_IN_LEAF.value,
    leaflessTransmittance: CROWN_TRANSMITTANCE_LEAFLESS.value,
  }
}

export const makePlot = (): GardenPlot => ({
  id: plotId('plot-1'),
  siteId: siteId('site-1'),
  label: 'Untitled plot',
  boundary: polygonOf(rectangleRing(vec2(0, 0), 32, 24)),
  northOffsetDeg: degrees(0),
  originOffsetM: vec2(0, 0),
  beds: [makeBed(1), makeBed(2), makeBed(3)],
  arrays: [makeArray(1)],
  obstructions: [],
  groundCover: DEFAULT_GROUND_COVER,
})

/**
 * No seasons run, and the seed every garden starts with.
 *
 * The seed is what a folklore claim's hidden truth is drawn from (Decision Record 14.3). It's
 * fixed here so a default design is the same design twice, and it's replaced by a seed taken
 * from the place the first time a site resolves with no seasons run, so two gardens in two towns
 * disagree about whether carrots love tomatoes the way two growers would, and one garden never
 * changes its mind. It's persisted with the design and survives a reset of the seasons
 */
export const DEFAULT_SIMULATION_SEED = 1

export const defaultSimulation = (): SimulationState => ({
  seed: DEFAULT_SIMULATION_SEED,
  season: 0,
  yearChoice: 'typical',
  history: [],
  reports: [],
  trials: [],
  revealed: [],
})
