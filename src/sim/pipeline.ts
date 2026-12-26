import type { Bed, GardenPlot } from '../types/garden'
import type { GridSpec, Polygon2D } from '../types/geo'
import { groundAlbedoOf } from '../types/ground'
import type { BedLight, DliRaster, LightPlane, RasterQuality, TimeWindowSpec } from '../types/light'
import type { Occluder, PvArray } from '../types/pv'
import type { Site } from '../types/site'
import type {
  ByMonth,
  Degrees,
  DegreesLatitude,
  EpochMillis,
  Fraction,
  Meters,
} from '../types/units'
import type {
  CumulativeSky,
  SkySubdivision,
  SolarPositionSeries,
  TmySeries,
} from '../types/weather'
import { bedLight, cellSharesInPolygon, gather } from './aggregate'
import type {
  AccumulationProgress,
  AccumulationRequest,
  BackendKind,
  SkyPoseGroups,
} from './backend'
import { createBackendAsync, openSkyAccumulation } from './backend'
import { MA_GROWING_SEASON_HOURS } from './compliance'
import type { PhysicsImplementation } from './core'
import { physicsImplementation } from './core'
import { resolveWeather } from './decomposition'
import { ensurePhysicsCore } from './rust-core-load'
import { edgeReachM, GRID_CELL_CAP, gridForExtent, panelSnapshot, sceneExtent } from './geometry'
import { at, RAD_TO_DEG } from './math'
import { leafOnMonthsFor, obstructionQuads } from './obstruction'
import {
  applyInterreflection,
  dliRasterFromAccumulation,
  lightPlaneFromAccumulation,
} from './raster'
import {
  annualFromMonthly,
  type CumulativeSkySet,
  cumulativeSkySet,
  DEFAULT_SUBSTEPS_PER_HOUR,
  DEFAULT_SUN_BINNING_DEG,
  type HourlyPatchContributions,
  hourlyPatchContributions,
  patchWeightsOfHours,
  patchWeightsOfSkies,
  sampleTimeWindows,
  skyHoursOf,
  type WindowSampling,
} from './skydome'
import { groupSkyHours, NIGHT_ELEVATION_DEG } from './sky-poses'
import { irradianceInstants, observerFor, solarPositionSeries } from './solar'
import { byMonth, monthValue, PHOTON_CONVERSION_UMOL_PER_J } from './units'

const hasDualAxis = (arrays: readonly PvArray[]): boolean =>
  arrays.some((array) => array.tracker.mode === 'dual-axis')

export interface SimulationOptions {
  readonly subdivision: SkySubdivision
  // the sky a plot with a dual axis is cast in, in place of `subdivision`. A dual axis casts a quad
  // a module where a row casts one, so the finest sky is slow there
  readonly dualAxisSubdivision: SkySubdivision
  readonly substepsPerHour: number
  // the width of the bins the year's suns are gathered in, each of which casts the beam once
  readonly sunBinningDeg: Degrees
  readonly targetCellSizeM: Meters
  readonly parFraction: Fraction
  readonly backend: BackendKind
  readonly frameBudgetMs: number
  readonly passesPerFrame: number
  // extra accumulation targets on the shared direction set. Each one costs accumulator writes
  // and zero extra visibility passes, but it's still opt-in so a bake that needs none pays nothing
  readonly windows: readonly TimeWindowSpec[]
  // how many poses a tracking array's sky is cast in: a positive integer. The year's hours are
  // grouped by the pose the trackers take in them, each tracking array's range of rotation split
  // into this many intervals, or fewer where `maxSkyPoseCount` cuts them, and each group's sky is
  // cast against the panels as they stand for that group. Fixed rows have one pose, so this
  // changes nothing for them
  readonly trackerSkyPoses: number
  // the most poses one bake casts the sky in, the night pose included: a number of at least 2. Past
  // it every tracking array's range of rotation is split into fewer intervals, until the groups fit
  readonly maxSkyPoseCount: number
  // heights above the ground, the lowest first, at which the light over the beds is read as well,
  // for the crops whose leaves stand there, and with them the low edge of any row that comes under
  // the highest of them. Each one adds the cells over the beds to what the bake casts
  readonly cropPlanesM: readonly Meters[]
}

export const FINAL_OPTIONS: Omit<SimulationOptions, 'backend'> = {
  subdivision: 'reinhart-mf4',
  dualAxisSubdivision: 'reinhart-mf2',
  substepsPerHour: DEFAULT_SUBSTEPS_PER_HOUR,
  sunBinningDeg: DEFAULT_SUN_BINNING_DEG as Degrees,
  targetCellSizeM: 0.12 as Meters,
  parFraction: 0.45 as Fraction,
  frameBudgetMs: 8,
  passesPerFrame: 40,
  windows: [MA_GROWING_SEASON_HOURS],
  trackerSkyPoses: 18,
  maxSkyPoseCount: 64,
  cropPlanesM: [0.5, 1, 1.5, 2] as Meters[],
}

/**
 * The options of the precise light check, which a grower starts by hand: the light check's own with
 * its limits for speed lifted. The sun stands every 5 minutes and is gathered in 1 degree bins, a
 * dual axis gets the finest sky, and the trackers' sky is cast in as many poses as they take.
 *
 * Where one array turns, or none does, the squares of ground are half as wide and the poses twice
 * as fine. Where several turn, their poses multiply and each casts the whole sky again, and a dual
 * axis turns two ways, so those plots keep the light check's squares and steps
 */
export const preciseOptionsFor = (
  arrays: readonly PvArray[],
): Omit<SimulationOptions, 'backend'> => {
  const turning = arrays.filter((array) => array.tracker.mode !== 'fixed')
  const fewPoses = turning.length <= 1 && !hasDualAxis(arrays)
  return {
    ...FINAL_OPTIONS,
    dualAxisSubdivision: FINAL_OPTIONS.subdivision,
    substepsPerHour: 12,
    sunBinningDeg: 1 as Degrees,
    maxSkyPoseCount: Number.POSITIVE_INFINITY,
    ...(fewPoses ? { targetCellSizeM: 0.06 as Meters, trackerSkyPoses: 36 } : {}),
  }
}

/** Whether this light, or this bake, is the precise check's, which its suns an hour tell */
export const isPreciseLight = (quality: Pick<RasterQuality, 'substepsPerHour'>): boolean =>
  quality.substepsPerHour > FINAL_OPTIONS.substepsPerHour

export interface SimulationResult {
  readonly raster: DliRaster
  readonly bedLight: readonly BedLight[]
  readonly elapsedMs: number
  /**
   * Which implementation of the solar geometry and the decomposition produced this.
   *
   * Read off what the bake actually ran. Every number in this codebase is expected to be able to
   * say where it came from, and this is that provenance for a whole bake
   */
  readonly physics: PhysicsImplementation
}

/**
 * The seasonal PAR band's half width the raster's quality record carries for the compliance
 * estimate, `SEASONAL_PAR_HALF_WIDTH` in `crates/agv-agro/src/shade_response.rs`.
 *
 * A copy, because the bake runs in a worker that loads the physics and nothing else, and asking
 * the crop-science core for one number would mean fetching that core into the worker.
 * `src/recommend/yield-parity.test.ts` holds it to the Rust's `yield_constants` answer
 */
export const SEASONAL_PAR_HALF_WIDTH = 0.1

const SCENE_MARGIN_M = 5 as Meters

// the modules of a row lie edge to edge in one plane, so the bake casts each row as one quad the
// row's length, which shades what the modules shade. A dual axis turns each module on its own and
// keeps them
const rowsAsQuads = (array: PvArray): PvArray =>
  array.tracker.mode === 'dual-axis'
    ? array
    : { ...array, geometry: { ...array.geometry, modulesPerRow: 1 } }

// the height of the plane that stands for a row's low edge: the edge rounded down to the
// centimeter, so the row stands on or over it
const edgePlaneM = (lowerM: number): Meters => (Math.floor(lowerM * 100 + 1e-7) / 100) as Meters

// a plane this far under a row's low edge counts as level with it. The light on it still jumps at
// the edge, and a height typed in feet lands just over a plane, as 6.6 ft does at 2.012 m
const LEVEL_BELOW_M = 0.02

/**
 * The heights a bake reads the light at above the ground: the option's, and the low edge of every
 * row that comes under the highest of them, since a cell under a row is read no higher than that
 */
const planeHeightsFor = (
  cropPlanesM: readonly Meters[],
  arrays: readonly PvArray[],
): readonly Meters[] => {
  const topM = Math.max(...cropPlanesM)
  const edgesM = arrays
    .map((array) => edgePlaneM(edgeReachM(array).lowerM))
    .filter((edgeM) => edgeM > 0 && edgeM < topM)
  return [...new Set([...cropPlanesM, ...edgesM])].sort((a, b) => a - b)
}

/**
 * The planes' grid, over the rectangle around the beds, and the ground cell under the center of
 * each of its cells. The cells are the ground's own where all the planes of a bake fit in as many
 * cells as the largest ground grid holds, which five planes do at the light check's cells where the
 * rectangle is up to about 3,000 m2.
 *
 * Past that a wide plot's planes take too much memory and time, so their cells are squares about as
 * narrow as lets all of them fit, whatever the ground's cells are, so that the precise check's
 * narrower ones don't widen them. Measured on the CPU on 44 by 8 m of rows and beds, cells of
 * 0.24 m move a bed's season light from its figure at 0.12 m by 0.1 to 0.3 points of the open sky
 * on average, and by 4 points at most beside fixed rows 0.6, 0.8 and 2 m up and under a tracker
 */
export const gridOverBeds = (
  ground: GridSpec,
  beds: readonly Bed[],
  planeCount: number,
): { readonly grid: GridSpec; readonly groundCells: Uint32Array } => {
  const { extent, cellSizeM } = ground
  const corners = beds.flatMap((bed) => bed.footprint.exterior)
  const xs = corners.map((corner) => corner.xM)
  const ys = corners.map((corner) => corner.yM)
  const westM = Math.min(...xs) as Meters
  const southM = Math.min(...ys) as Meters
  const eastM = Math.max(...xs) as Meters
  const northM = Math.max(...ys) as Meters
  // the rectangle in the ground's cells
  const col = Math.floor((westM - extent.minXM) / cellSizeM)
  const row = Math.floor((southM - extent.minYM) / cellSizeM)
  const cols = Math.max(1, Math.ceil((eastM - extent.minXM) / cellSizeM) - col)
  const rows = Math.max(1, Math.ceil((northM - extent.minYM) / cellSizeM) - row)
  let grid: GridSpec = {
    extent: {
      minXM: (extent.minXM + col * cellSizeM) as Meters,
      minYM: (extent.minYM + row * cellSizeM) as Meters,
      maxXM: (extent.minXM + (col + cols) * cellSizeM) as Meters,
      maxYM: (extent.minYM + (row + rows) * cellSizeM) as Meters,
    },
    cellSizeM,
    cols,
    rows,
  }
  if (planeCount * cols * rows > GRID_CELL_CAP ** 2) {
    const widthM = eastM - westM
    const depthM = northM - southM
    // the side of a square cell if the cells filled the rectangle exactly
    const sideM = Math.sqrt((planeCount * widthM * depthM) / GRID_CELL_CAP ** 2)
    const planeCellM = Math.max(
      widthM / Math.max(1, Math.floor(widthM / sideM)),
      depthM / Math.max(1, Math.floor(depthM / sideM)),
    ) as Meters
    // counted again, since the longer of those two sides may cover the other way in fewer cells.
    // The 1e-9 keeps rounding from adding one
    const across = Math.ceil(widthM / planeCellM - 1e-9)
    const along = Math.ceil(depthM / planeCellM - 1e-9)
    grid = {
      extent: {
        minXM: westM,
        minYM: southM,
        maxXM: (westM + across * planeCellM) as Meters,
        maxYM: (southM + along * planeCellM) as Meters,
      },
      cellSizeM: planeCellM,
      cols: across,
      rows: along,
    }
  }
  // the ground cell that holds a cell's center, held on the ground grid, which a cell can reach
  // past
  const holding = (fromM: number, index: number, originM: number, count: number): number =>
    Math.min(count - 1, Math.floor((fromM + (index + 0.5) * grid.cellSizeM - originM) / cellSizeM))
  return {
    grid,
    groundCells: Uint32Array.from(
      { length: grid.cols * grid.rows },
      (_unused, cell) =>
        holding(grid.extent.minYM, Math.floor(cell / grid.cols), extent.minYM, ground.rows) *
          ground.cols +
        holding(grid.extent.minXM, cell % grid.cols, extent.minXM, ground.cols),
    ),
  }
}

/**
 * The share of each cell one array's rows cover, seen from straight above with the sun straight
 * below, where trackers rest level. An upright panel has no area from above and covers nothing.
 *
 * `levelShares` counts a cell by its center, which is where it was cast, except along a fixed row's
 * low edge, where the light jumps and the cell keeps its share. A plane level with that edge, or
 * just under it, takes these as its shares, since a panel stands at about its height nowhere else
 */
const rowSharesOf = (
  grid: GridSpec,
  array: PvArray,
  peakMillis: EpochMillis,
  latitudeDeg: DegreesLatitude,
): { readonly shares: Float64Array; readonly levelShares: Float64Array } => {
  const { panels } = panelSnapshot(
    [rowsAsQuads(array)],
    peakMillis,
    NIGHT_ELEVATION_DEG,
    0 as Degrees,
    latitudeDeg,
  )
  const cellsIn = (exterior: Polygon2D['exterior']) =>
    cellSharesInPolygon({ grid }, { exterior, holes: [] })
  const shares = new Float64Array(grid.cols * grid.rows)
  for (const panel of panels) {
    const covered = cellsIn(panel.corners.vertices)
    for (const [index, cell] of covered.indices.entries()) {
      // quads that meet inside a cell each cover their own part of it
      shares[cell] = Math.min(1, at(shares, cell) + at(covered.shares, index))
    }
  }
  const levelShares = shares.map((share) => (share > 0.5 ? 1 : 0))
  if (array.tracker.mode !== 'fixed') return { shares, levelShares }
  const corners = panels.map((panel) => panel.corners.vertices)
  const lowM = Math.min(...corners.flat().map((corner) => corner.zM))
  for (const quad of corners) {
    const middleX = quad.reduce((sum, corner) => sum + corner.xM, 0) / quad.length
    const middleY = quad.reduce((sum, corner) => sum + corner.yM, 0) / quad.length
    const inward = ({ xM, yM }: (typeof quad)[number]) => ({
      xM: (xM + 1e-4 * (middleX - xM)) as Meters,
      yM: (yM + 1e-4 * (middleY - yM)) as Meters,
    })
    for (const [index, from] of quad.entries()) {
      const to = quad[(index + 1) % quad.length]!
      if (Math.max(from.zM, to.zM) - lowM > 1e-6) continue
      // the cells a sliver along this low side of the quad reaches
      for (const cell of cellsIn([from, to, inward(to), inward(from)]).indices) {
        levelShares[cell] = at(shares, cell)
      }
    }
  }
  return { shares, levelShares }
}

/**
 * The light on one side of the rows at a cell: under the row numbered `side`, or clear of them all
 * where that's -1. A cell is cast at its center, so where that lies on another side, or about on an
 * edge, this is the mean of the cells touching it with their centers on the side asked for, and the
 * cell's own only where there's none
 */
const lightOnSide = (
  values: Float32Array,
  castUnder: Int16Array,
  side: number,
  { cols, rows }: GridSpec,
  cell: number,
): number => {
  if (at(castUnder, cell) === side) return at(values, cell)
  const col = cell % cols
  const row = (cell - col) / cols
  let sum = 0
  let count = 0
  for (let r = Math.max(0, row - 1); r <= Math.min(rows - 1, row + 1); r += 1) {
    for (let c = Math.max(0, col - 1); c <= Math.min(cols - 1, col + 1); c += 1) {
      if (at(castUnder, r * cols + c) !== side) continue
      sum += at(values, r * cols + c)
      count += 1
    }
  }
  return count > 0 ? sum / count : at(values, cell)
}

// the rows of one array, as one plane holds their light under them
interface HeldRows {
  readonly shares: Float64Array
  // `rowSharesOf`'s, which also say on which side of the rows each cell was cast
  readonly levelShares: Float64Array
  // the light as cast on the highest plane at or under their low edge, or the ground's
  readonly atEdge: ByMonth<Float32Array>
}

/**
 * A plane's light as cast, held under the rows whose low edge is under it, level with it or just
 * over it. The part of a cell a row covers takes the light at the row's low edge and the rest keeps
 * its own. The highest rows come first, so a lower row has the last word. What it leaves of a cell
 * stays under the higher rows as far as their shares reach, so two arrays laid edge to edge cover a
 * cell as the quads of one row do
 */
const holdUnderRows = (
  grid: GridSpec,
  cast: ByMonth<Float32Array>,
  held: readonly HeldRows[],
): ByMonth<Float32Array> => {
  // the row each cell was cast under, or -1 for none, by the lowest row with more than 0.4 of it in
  // `levelShares`, which only a low edge leaves between 0 and 1. From 0.4 to 0.6 that edge runs
  // about through the center, where the cast is partly lit or rounding picks the side, so the cell
  // counts for neither side, -2
  const castUnder = new Int16Array(grid.cols * grid.rows).fill(-1)
  for (const [row, { levelShares }] of held.entries()) {
    for (let cell = 0; cell < castUnder.length; cell += 1) {
      const share = at(levelShares, cell)
      if (share > 0.4) castUnder[cell] = share > 0.6 ? row : -2
    }
  }
  return byMonth((month) => {
    const own = monthValue(cast, month)
    const values = own.slice()
    const thisMonth = held.map(({ shares, atEdge }) => ({
      shares,
      kept: monthValue(atEdge, month),
    }))
    for (let cell = 0; cell < values.length; cell += 1) {
      // how much of the cell the rows so far cover, and the light on those parts times their shares
      let covered = 0
      let under = 0
      for (let row = 0; row < thisMonth.length; row += 1) {
        const { shares, kept } = thisMonth[row]!
        const share = at(shares, cell)
        if (share === 0) continue
        const earlier = Math.min(covered, 1 - share)
        if (covered > 0) under *= earlier / covered
        under += share * lightOnSide(kept, castUnder, row, grid, cell)
        covered = earlier + share
      }
      if (covered === 0) continue
      values[cell] =
        covered < 1 ? under + (1 - covered) * lightOnSide(own, castUnder, -1, grid, cell) : under
    }
    return values
  })
}

/**
 * The site's own half of a bake, kept between bakes.
 *
 * Solar positions, the decomposition and the cumulative sky set depend on the place, the weather
 * record and the quality, and on nothing the grower draws. They're most of a site's first bake
 * (about 370 ms of 520 for the starting garden on an M-series GPU), and the layout search asks for
 * five bakes at one site in a row, so the last set is kept and handed to the next bake that matches
 * it. One entry, because a session is at one site at a time
 */
interface SiteSky {
  readonly key: string
  readonly hourlyInstants: Float64Array
  readonly hourlyPosition: SolarPositionSeries
  // the weather the bake reads, closed against the sun (`resolveWeather`), whose hours are the sky's
  readonly resolved: TmySeries
  readonly windowSampling: WindowSampling
  readonly skies: CumulativeSkySet
  readonly sky: CumulativeSky
  /**
   * Each sky hour's patch contributions, which a tracking plot sums into its pose groups' weights.
   * Built by the first bake with a tracking array at this site, since a fixed plot never reads it
   * and it holds a float for every sky hour and patch, 40 MB at Reinhart mf4
   */
  contributions: HourlyPatchContributions | null
}

let lastSiteSky: SiteSky | null = null

const siteSkyFor = (site: Site, weather: TmySeries, options: SimulationOptions): SiteSky => {
  const observer = observerFor(site)
  // the weather's identity is the same set of fields worker/client.ts keys its memo on
  const key = JSON.stringify([
    observer,
    weather.source,
    weather.decomposition,
    weather.provenance.datasetLabel,
    weather.provenance.retrievedUtcMillis,
    weather.startUtcMillis,
    weather.utcOffsetHours,
    weather.irradianceOffsetMs,
    weather.utcMillis.length,
    options.subdivision,
    options.substepsPerHour,
    options.sunBinningDeg,
    options.windows,
  ])
  if (lastSiteSky?.key === key) return lastSiteSky

  // one sun an hour at the moment the row's irradiance stands for, which closes the components and
  // builds the hour's sky, and the beam's sub-steps spread around that same moment (Record 2.5a)
  const hourlyInstants = irradianceInstants(weather)
  const hourlyPosition = solarPositionSeries(hourlyInstants, observer, 'nrel-spa')
  const resolved = resolveWeather(weather, hourlyPosition)

  const geometryPosition = solarPositionSeries(
    irradianceInstants(weather, options.substepsPerHour),
    observer,
    'nrel-spa',
  )
  const binning = {
    substepsPerHour: options.substepsPerHour,
    binningDeg: options.sunBinningDeg,
  }
  const windowSampling = sampleTimeWindows(
    resolved,
    geometryPosition,
    options.windows,
    site.location.longitudeDeg as unknown as Degrees,
  )
  const skies = cumulativeSkySet(
    resolved,
    { hourly: hourlyPosition, substeps: geometryPosition },
    options.subdivision,
    binning,
    windowSampling,
  )
  const sky = annualFromMonthly(skies.monthly)
  lastSiteSky = {
    key,
    hourlyInstants,
    hourlyPosition,
    resolved,
    windowSampling,
    skies,
    sky,
    contributions: null,
  }
  return lastSiteSky
}

export const runSimulation = async (
  site: Site,
  plot: GardenPlot,
  weather: TmySeries,
  options: SimulationOptions,
  onProgress: (progress: AccumulationProgress) => void,
): Promise<SimulationResult> => {
  const started = Date.now()
  /*
    Installed here, as well as at the page's entry point, because the bake runs in a Worker, which
    has its own copy of every module and so its own empty `core.ts`. This install is awaited,
    because until a core is installed there is no implementation of the physics at all, and
    `requirePhysicsCore` would refuse the solar geometry below
  */
  await ensurePhysicsCore(import.meta.env)
  const subdivision = hasDualAxis(plot.arrays) ? options.dualAxisSubdivision : options.subdivision
  const siteSky = siteSkyFor(site, weather, { ...options, subdivision })
  // the arrays the bake poses and casts. The extent and the sky's pose groups read the plot's own
  const castArrays = plot.arrays.map(rowsAsQuads)
  const { hourlyInstants, hourlyPosition, resolved, skies, sky } = siteSky
  const monthlySkies = skies.monthly

  const extent = sceneExtent(
    plot.arrays,
    plot.beds.map((bed) => bed.footprint),
    SCENE_MARGIN_M,
    plot.boundary.exterior,
  )
  const grid = gridForExtent(extent, options.targetCellSizeM)
  // the diffuse half of the daylight-coefficient factorization needs time-invariant geometry, so
  // each pose of the panels casts its own set of sky patches. A fixed row has one pose all year,
  // which the snapshot below takes at the year's highest sun. A tracking array's year of sky is
  // cast in several, one for each group of hours that share a pose (`poseGroups` below)
  let peak = 0
  for (let i = 1; i < hourlyPosition.count; i += 1) {
    if (
      at(hourlyPosition.geometricElevationDeg, i) > at(hourlyPosition.geometricElevationDeg, peak)
    ) {
      peak = i
    }
  }
  const peakMillis = (at(hourlyInstants, peak) || Date.now()) as EpochMillis
  const snapshot = panelSnapshot(
    castArrays,
    peakMillis,
    at(hourlyPosition.geometricElevationDeg, peak) as Degrees,
    at(hourlyPosition.azimuthDeg, peak) as Degrees,
    site.location.latitudeDeg,
  )
  // a drawn house or tree doesn't move with the sun, so its quads join every pose the panels take
  const drawn = plot.obstructions.flatMap(obstructionQuads)
  const staticPanels = [...snapshot.panels, ...drawn]
  // null unless a deciduous tree is drawn, so a plot with none bakes with no leaf-season variant at
  // all. Computed here, off the site, so the memo (worker/client.ts) stays keyed on it
  const hasDeciduousTree = plot.obstructions.some((o) => o.kind === 'tree' && !o.evergreen)
  const leafOnMonths = hasDeciduousTree ? leafOnMonthsFor(site, weather) : null

  // the beam half doesn't: a sun-direction bin fixes the sun position, hence the tracker
  // rotation, so each beam pass can be posed for its own bin at no extra pass cost
  const tracking = plot.arrays.some((array) => array.tracker.mode !== 'fixed')
  const beamPanels = tracking
    ? (index: number): readonly Occluder[] => {
        const bin = sky.sunDirections[index]
        if (bin === undefined) return staticPanels
        const panels = panelSnapshot(
          castArrays,
          peakMillis,
          (Math.asin(Math.max(-1, Math.min(1, bin.z))) * RAD_TO_DEG) as Degrees,
          (Math.atan2(bin.x, bin.y) * RAD_TO_DEG) as Degrees,
          site.location.latitudeDeg,
        ).panels
        return [...panels, ...drawn]
      }
    : null

  // the sky half: the year's sky hours grouped by the pose the trackers take in them, and each
  // group's patches cast against the panels in that pose. A fixed row has the one group, with the
  // weights the site's sky already carries. A tracking array's groups sum their hours' weights from
  // the site's per-hour contributions, which the first such bake at the site builds
  const hourGroups = groupSkyHours(
    plot.arrays,
    skyHoursOf(resolved, hourlyPosition),
    hourlyPosition,
    resolved.dhiWM2,
    site.location.latitudeDeg,
    options.trackerSkyPoses,
    options.maxSkyPoseCount,
  )
  const aggregate = patchWeightsOfSkies(sky, monthlySkies, skies.windows)
  if (tracking) {
    siteSky.contributions ??= hourlyPatchContributions(resolved, hourlyPosition, subdivision)
  }
  const contributions = tracking ? siteSky.contributions : null
  // a group is posed at the sun of its hour, and the night pose has the sun straight below, where
  // every tracker is at rest
  const panelsPosedAt = (hour: number | null): readonly Occluder[] => {
    const night = hour === null
    const { panels } = panelSnapshot(
      castArrays,
      night ? peakMillis : (at(hourlyInstants, hour) as EpochMillis),
      night ? NIGHT_ELEVATION_DEG : (at(hourlyPosition.geometricElevationDeg, hour) as Degrees),
      night ? (0 as Degrees) : (at(hourlyPosition.azimuthDeg, hour) as Degrees),
      site.location.latitudeDeg,
    )
    return [...panels, ...drawn]
  }
  // each group's panels and weights are built as the backend reaches it, since hundreds of poses
  // take too much memory held at once. It's a method, so every walk builds them again
  const poseGroups: SkyPoseGroups = {
    length: hourGroups.length,
    *[Symbol.iterator]() {
      for (const group of hourGroups) {
        yield {
          panels: tracking ? panelsPosedAt(group.poseHour) : staticPanels,
          weights:
            contributions === null
              ? aggregate
              : patchWeightsOfHours(contributions, group.hours, resolved, siteSky.windowSampling),
          carriesSkyViewFactor: group.carriesSkyViewFactor,
        }
      }
    },
  }

  const backend = await createBackendAsync(options.backend)
  // the light check falls back on the CPU where the worker gets no WebGL2. The precise check has
  // more of everything to cast, from minutes there to hours, so it says so and stops
  if (
    backend.kind === 'cpu-reference' &&
    options.backend !== 'cpu-reference' &&
    isPreciseLight(options)
  ) {
    backend.dispose()
    throw new Error(
      "this browser can't run it on the graphics processor, and on the CPU it would take too long",
    )
  }
  // the open sky is the same at every height, so with nothing over the plot there's no plane to
  // read
  const planeHeightsM =
    plot.beds.length > 0 && staticPanels.length > 0
      ? planeHeightsFor(options.cropPlanesM, plot.arrays)
      : []
  // the planes are read over the beds alone, in cells made of the ground's own
  const overBeds =
    planeHeightsM.length > 0 ? gridOverBeds(grid, plot.beds, planeHeightsM.length) : null
  const request: AccumulationRequest = {
    grid,
    above:
      overBeds === null ? [] : planeHeightsM.map((heightM) => ({ heightM, grid: overBeds.grid })),
    panels: staticPanels,
    beamPanels,
    poseGroups,
    sky,
    monthlySkies,
    windowSkies: skies.windows,
    leafOnMonths,
    passesPerFrame: options.passesPerFrame,
    frameBudgetMs: options.frameBudgetMs,
  }
  // the reference stays the open sky (openSkyAccumulation below), so a house or tree's shade
  // compounds with the panels' in the shade ratio the same way the surroundings' share does in
  // `shadedBySurroundings` (Record 26)
  const underArray = await backend
    .accumulate(request, onProgress)
    // a bake that fails or is canceled frees the backend too
    .finally(() => backend.dispose())
  const openSky = openSkyAccumulation(grid, sky, monthlySkies, skies.windows)

  const quality: RasterQuality = {
    subdivision,
    sunDirectionCount: sky.sunDirections.length,
    skyPoseCount: poseGroups.length,
    substepsPerHour: options.substepsPerHour,
    parFraction: options.parFraction,
    photonConversionUmolPerJ: PHOTON_CONVERSION_UMOL_PER_J,
    interreflectionApplied: false,
    seasonalParHalfWidthFraction: SEASONAL_PAR_HALF_WIDTH as Fraction,
  }
  const groundAlbedo = groundAlbedoOf(plot.groundCover)
  const moduleReflectance = plot.arrays[0]?.module.rearReflectance ?? (0.05 as Fraction)
  let raster = applyInterreflection(
    dliRasterFromAccumulation(grid, underArray, openSky, quality, skies.sampling),
    groundAlbedo,
    moduleReflectance,
  )

  if (overBeds !== null) {
    const { grid: planeGrid, groundCells } = overBeds
    // the ground's months under the planes' cells, which a row standing on the ground keeps
    const ground = byMonth((month) =>
      gather(monthValue(raster.monthlyUnderArrayMolM2Day, month), groundCells),
    )
    // the highest low edge first, as `holdUnderRows` takes them
    const arrayRows = plot.arrays
      .map((array) => ({
        lowerM: edgeReachM(array).lowerM,
        ...rowSharesOf(planeGrid, array, peakMillis, site.location.latitudeDeg),
        atEdge: ground,
      }))
      .sort((a, b) => b.lowerM - a.lowerM)
    const planes: LightPlane[] = []
    for (const [index, heightM] of planeHeightsM.entries()) {
      const plane = lightPlaneFromAccumulation(
        heightM,
        planeGrid,
        underArray.above[index]!,
        options.parFraction,
        groundAlbedo,
        moduleReflectance,
      )
      const cast = plane.monthlyUnderArrayMolM2Day
      // at or under a row's low edge, past the rounding in a tracker's
      for (const array of arrayRows) if (heightM - array.lowerM <= 1e-9) array.atEdge = cast
      // the light jumps at a row's edge on a plane level with its low edge, or just under it, as it
      // does above it
      const held = arrayRows
        .filter(({ lowerM }) => lowerM - heightM <= LEVEL_BELOW_M + 1e-9)
        .map(({ lowerM, shares, levelShares, atEdge }) => ({
          shares: heightM - lowerM > 1e-9 ? shares : levelShares,
          levelShares,
          atEdge,
        }))
      planes.push(
        held.length === 0
          ? plane
          : { ...plane, monthlyUnderArrayMolM2Day: holdUnderRows(planeGrid, cast, held) },
      )
    }
    raster = { ...raster, planes }
  }

  return {
    raster,
    bedLight: plot.beds.map((bed) => bedLight(raster, bed)),
    elapsedMs: Date.now() - started,
    physics: physicsImplementation(),
  }
}
