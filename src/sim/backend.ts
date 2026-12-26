import type { GridSpec } from '../types/geo'
import type { Occluder } from '../types/pv'
import type { Meters } from '../types/units'
import type { CumulativeSky } from '../types/weather'
import { createCpuReferenceBackend } from './cpu'
import { createWebgl2Backend, isWebgl2Available } from './gpu/webgl2'
import { createWebgpuBackend, isWebgpuAvailable } from './gpu/webgpu'
import type { PatchWeights } from './skydome'

export type BackendKind = 'webgpu-raycast' | 'webgl2-shadowmap' | 'cpu-reference'

/**
 * One pose of the panels the sky is cast against, with the patch weights of the hours that stand
 * in it. A plot with no tracking array has one group, which holds every hour
 */
export interface SkyPoseGroup {
  // every quad the group's patch passes shade with: the panels in this pose, and any drawn house
  // or tree
  readonly panels: readonly Occluder[]
  readonly weights: PatchWeights
  // the sky view factor is built by one group's passes, since it's one number a cell
  readonly carriesSkyViewFactor: boolean
}

/**
 * The pose groups, which a backend reads one at a time and may read more than once. A plain array
 * fits, and so does an object that builds each group as the backend reaches it
 */
export type SkyPoseGroups = Iterable<SkyPoseGroup> & { readonly length: number }

/** A level plane above the ground the light is read on */
export interface CastPlane {
  readonly heightM: Meters
  readonly grid: GridSpec
}

export interface AccumulationRequest {
  // the ground's cells
  readonly grid: GridSpec
  // the planes above the ground the light is read on as well, absent where it's the ground alone
  readonly above?: readonly CastPlane[]
  // every quad the bake shades with: the panels, and the faces of any drawn house or tree. The
  // sky passes read `poseGroups` instead. This is what the beam passes use when `beamPanels` is
  // null, and what the WebGL2 draws are sized by
  readonly panels: readonly Occluder[]
  readonly sky: CumulativeSky
  readonly monthlySkies: readonly CumulativeSky[]
  // index-aligned with sky.sunDirections and sky.patches, same as monthlySkies. Each window is
  // one extra weight vector, so it adds accumulator writes but never a visibility pass
  readonly windowSkies: readonly CumulativeSky[]
  // null while no deciduous tree is drawn, so every path below bakes with no leaf-season variant.
  // Otherwise 12 entries, index 0 = January, true where that month is in leaf by the site's Growing
  // Season Index (Decision Record 26)
  readonly leafOnMonths: readonly boolean[] | null
  // a tracking array's pose is a function of the sun direction, so the beam term can be posed
  // per bin at no extra pass cost. Omit it and every direction sees request.panels
  readonly beamPanels: ((directionIndex: number) => readonly Occluder[]) | null
  // the sky half of the bake: one patch pass per patch of `sky` for each group, and at least one
  // group. The groups' weights add up to the patch weights of `sky`, `monthlySkies` and
  // `windowSkies`, which the patch passes no longer read, only their directions
  readonly poseGroups: SkyPoseGroups
  readonly passesPerFrame: number
  readonly frameBudgetMs: number
}

export interface AccumulationProgress {
  readonly passesDone: number
  readonly passesTotal: number
  readonly elapsedMs: number
}

/** What the cells of one plane collect */
export interface PlaneAccumulation {
  readonly beamWhPerM2: Float32Array
  readonly diffuseWhPerM2: Float32Array
  readonly monthlyBeamWhPerM2: readonly Float32Array[]
  readonly monthlyDiffuseWhPerM2: readonly Float32Array[]
  // beam and diffuse are only ever summed downstream, so a window needs a single channel. It holds
  // the light that gets past the panels and none that their glass mirrors, since the rule it's read
  // for limits the panels' shade (Decision Record 8). That rule is read at the ground, so a plane
  // above it has no window
  readonly windowWhPerM2: readonly Float32Array[]
  readonly skyViewFactor: Float32Array
}

/** The ground's figures, and the planes' above it */
export interface AccumulationResult extends PlaneAccumulation {
  // in the order of the request's `above`
  readonly above: readonly PlaneAccumulation[]
  readonly backend: BackendKind
  readonly elapsedMs: number
}

export interface SkyMatrixBackend {
  readonly kind: BackendKind
  readonly available: boolean
  accumulate(
    request: AccumulationRequest,
    onProgress: (progress: AccumulationProgress) => void,
  ): Promise<AccumulationResult>
  dispose(): void
}

export const detectBackendKind = (): BackendKind => {
  if (isWebgpuAvailable()) return 'webgpu-raycast'
  if (isWebgl2Available()) return 'webgl2-shadowmap'
  return 'cpu-reference'
}

// WebGPU resolves asynchronously, so the synchronous factory hands back the WebGL2 baseline
// and callers who want the compute path await createWebgpuBackend directly
export const createBackend = (kind: BackendKind): SkyMatrixBackend => {
  if ((kind === 'webgl2-shadowmap' || kind === 'webgpu-raycast') && isWebgl2Available()) {
    const backend = createWebgl2Backend(new OffscreenCanvas(1, 1))
    if (backend.available) return backend
  }
  return createCpuReferenceBackend()
}

export const createBackendAsync = async (kind: BackendKind): Promise<SkyMatrixBackend> => {
  if (kind === 'webgpu-raycast') {
    const backend = await createWebgpuBackend()
    if (backend.available) return backend
  }
  return createBackend(kind)
}

export const monthsOf = <T>(build: (month: number) => T): T[] =>
  Array.from({ length: 12 }, (_unused, month) => build(month))

// with no occluders every direction is fully visible, so the open-sky reference is a closed
// form: no ray casting, and it stays bit-identical to what either backend would produce
export const openSkyAccumulation = (
  grid: GridSpec,
  sky: CumulativeSky,
  monthlySkies: readonly CumulativeSky[],
  windowSkies: readonly CumulativeSky[] = [],
): AccumulationResult => {
  const cells = grid.cols * grid.rows
  const beam = (target: CumulativeSky | undefined): number =>
    target === undefined
      ? 0
      : target.sunDirections.reduce(
          (total, bin, j) =>
            total + bin.beamWeightWhPerM2 * Math.max(0, sky.sunDirections[j]?.z ?? 0),
          0,
        )
  const diffuse = (target: CumulativeSky | undefined): number =>
    target === undefined
      ? 0
      : target.patches.reduce(
          (total, patch) => total + (patch.altitudeDeg > 0 ? patch.cumulativeRadianceWhPerM2 : 0),
          0,
        )
  const filled = (value: number): Float32Array => new Float32Array(cells).fill(value)
  const aligned = monthlySkies.filter(
    (month) =>
      month.patches.length === sky.patches.length &&
      month.sunDirections.length === sky.sunDirections.length,
  )
  const svf = sky.patches.reduce(
    (total, patch) =>
      total +
      (patch.altitudeDeg > 0
        ? (Math.sin((patch.altitudeDeg * Math.PI) / 180) * patch.solidAngleSr) / Math.PI
        : 0),
    0,
  )
  return {
    beamWhPerM2: filled(beam(sky)),
    diffuseWhPerM2: filled(diffuse(sky)),
    monthlyBeamWhPerM2: monthsOf((month) => filled(beam(aligned[month]))),
    monthlyDiffuseWhPerM2: monthsOf((month) => filled(diffuse(aligned[month]))),
    windowWhPerM2: windowSkies.map((window) => filled(beam(window) + diffuse(window))),
    skyViewFactor: filled(svf),
    above: [],
    backend: 'cpu-reference',
    elapsedMs: 0,
  }
}
