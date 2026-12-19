import type { GardenPlot } from '../types/garden'
import { groundAlbedoOf } from '../types/ground'
import type { BedLight, DliRaster, RasterQuality, TimeWindowSpec } from '../types/light'
import type { Occluder } from '../types/pv'
import type { Site } from '../types/site'
import type { Degrees, EpochMillis, Fraction, Meters } from '../types/units'
import type {
  CumulativeSky,
  SkySubdivision,
  SolarPositionSeries,
  TmySeries,
} from '../types/weather'
import { bedLight } from './aggregate'
import type { AccumulationProgress, BackendKind, SkyPoseGroup } from './backend'
import { createBackendAsync, openSkyAccumulation } from './backend'
import { MA_GROWING_SEASON_HOURS } from './compliance'
import type { PhysicsImplementation } from './core'
import { physicsImplementation } from './core'
import { resolveWeather } from './decomposition'
import { ensurePhysicsCore } from './rust-core-load'
import { gridForExtent, panelSnapshot, sceneExtent } from './geometry'
import { at, RAD_TO_DEG } from './math'
import { leafOnMonthsFor, obstructionQuads } from './obstruction'
import { applyInterreflection, dliRasterFromAccumulation } from './raster'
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
import { PHOTON_CONVERSION_UMOL_PER_J } from './units'

export interface SimulationOptions {
  readonly subdivision: SkySubdivision
  readonly substepsPerHour: number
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
}

export const FINAL_OPTIONS: Omit<SimulationOptions, 'backend'> = {
  subdivision: 'reinhart-mf2',
  substepsPerHour: DEFAULT_SUBSTEPS_PER_HOUR,
  targetCellSizeM: 0.12 as Meters,
  parFraction: 0.45 as Fraction,
  frameBudgetMs: 8,
  passesPerFrame: 40,
  windows: [MA_GROWING_SEASON_HOURS],
  trackerSkyPoses: 18,
  maxSkyPoseCount: 64,
}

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

/**
 * The site's own half of a bake, kept between bakes.
 *
 * Solar positions, the decomposition and the cumulative sky set depend on the place, the weather
 * record and the quality, and on nothing the grower draws. They're nearly half of a full bake (250
 * ms of 550 on an M-series GPU), and the layout search asks for five bakes at one site in a row, so
 * the last set is kept and handed to the next bake that matches it. One entry, because a session is
 * at one site at a time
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
   * and it holds a float for every sky hour and patch, 10 MB at Reinhart mf2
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
    binningDeg: DEFAULT_SUN_BINNING_DEG as Degrees,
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
  const siteSky = siteSkyFor(site, weather, options)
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
    plot.arrays,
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
  const posed = new Map<number, readonly Occluder[]>()
  const beamPanels = tracking
    ? (index: number): readonly Occluder[] => {
        const cached = posed.get(index)
        if (cached !== undefined) return cached
        const bin = sky.sunDirections[index]
        if (bin === undefined) return staticPanels
        const panels = panelSnapshot(
          plot.arrays,
          peakMillis,
          (Math.asin(Math.max(-1, Math.min(1, bin.z))) * RAD_TO_DEG) as Degrees,
          (Math.atan2(bin.x, bin.y) * RAD_TO_DEG) as Degrees,
          site.location.latitudeDeg,
        ).panels
        const withDrawn = [...panels, ...drawn]
        posed.set(index, withDrawn)
        return withDrawn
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
    siteSky.contributions ??= hourlyPatchContributions(
      resolved,
      hourlyPosition,
      options.subdivision,
    )
  }
  const contributions = tracking ? siteSky.contributions : null
  // a group is posed at the sun of its hour, and the night pose has the sun straight below, where
  // every tracker is at rest
  const panelsPosedAt = (hour: number | null): readonly Occluder[] => {
    const night = hour === null
    const { panels } = panelSnapshot(
      plot.arrays,
      night ? peakMillis : (at(hourlyInstants, hour) as EpochMillis),
      night ? NIGHT_ELEVATION_DEG : (at(hourlyPosition.geometricElevationDeg, hour) as Degrees),
      night ? (0 as Degrees) : (at(hourlyPosition.azimuthDeg, hour) as Degrees),
      site.location.latitudeDeg,
    )
    return [...panels, ...drawn]
  }
  const poseGroups: SkyPoseGroup[] = hourGroups.map((group) => ({
    panels: tracking ? panelsPosedAt(group.poseHour) : staticPanels,
    weights:
      contributions === null
        ? aggregate
        : patchWeightsOfHours(contributions, group.hours, resolved, siteSky.windowSampling),
    carriesSkyViewFactor: group.carriesSkyViewFactor,
  }))

  const backend = await createBackendAsync(options.backend)
  const request = {
    grid,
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
  const underArray = await backend.accumulate(
    { ...request, panels: staticPanels, beamPanels, poseGroups },
    onProgress,
  )
  backend.dispose()
  const openSky = openSkyAccumulation(grid, sky, monthlySkies, skies.windows)

  const quality: RasterQuality = {
    subdivision: options.subdivision,
    sunDirectionCount: sky.sunDirections.length,
    skyPoseCount: poseGroups.length,
    substepsPerHour: options.substepsPerHour,
    parFraction: options.parFraction,
    photonConversionUmolPerJ: PHOTON_CONVERSION_UMOL_PER_J,
    interreflectionApplied: false,
    seasonalParHalfWidthFraction: SEASONAL_PAR_HALF_WIDTH as Fraction,
  }
  const moduleReflectance = plot.arrays[0]?.module.rearReflectance ?? (0.05 as Fraction)
  const raster = applyInterreflection(
    dliRasterFromAccumulation(grid, underArray, openSky, quality, skies.sampling),
    groundAlbedoOf(plot.groundCover),
    moduleReflectance,
  )

  return {
    raster,
    bedLight: plot.beds.map((bed) => bedLight(raster, bed.id, bed.footprint)),
    elapsedMs: Date.now() - started,
    physics: physicsImplementation(),
  }
}
