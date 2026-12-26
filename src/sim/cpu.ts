import type { GridSpec, UnitVec3 } from '../types/geo'
import type { Occluder } from '../types/pv'
import type { Fraction, Meters } from '../types/units'
import type { CumulativeSky, SkyPatch } from '../types/weather'
import type {
  AccumulationProgress,
  AccumulationRequest,
  AccumulationResult,
  CastPlane,
  PlaneAccumulation,
  SkyMatrixBackend,
} from './backend'
import { at, sinDeg } from './math'
import { isSeasonal, leaflessQuads } from './obstruction'
import { beamVisibilityRaster, mirroredLightRaster } from './shading'
import { sunUnitVector } from './solar'

const yieldToHost = (): Promise<void> =>
  new Promise((resolve) => {
    setTimeout(resolve, 0)
  })

// these sums run once a cell for every direction, so they index the arrays themselves and read the
// length once: `at` serves arrays of every kind across the app, and the engine can't specialize it
const addScaled = (target: Float32Array, source: Float32Array, scale: number): void => {
  if (scale === 0) return
  const { length } = target
  for (let i = 0; i < length; i += 1) {
    target[i] = (target[i] as number) + (source[i] as number) * scale
  }
}

const patchDirection = (patch: SkyPatch): UnitVec3 =>
  sunUnitVector(patch.altitudeDeg, patch.azimuthDeg)

// one direction's share of the light on open ground that each cell gets: the direct view, and the
// light, which is that view with what the panels' glass mirrors down added
const castDirection = (
  grid: GridSpec,
  quads: readonly Occluder[],
  direction: UnitVec3,
): { readonly direct: Float32Array; readonly light: Float32Array } => {
  const direct = beamVisibilityRaster(grid, quads, direction, 0 as Fraction, 1)
  const light = mirroredLightRaster(grid, quads, direction)
  addScaled(light, direct, 1)
  return { direct, light }
}

// cos(zenith) x solid angle, normalized by pi so a clear hemisphere integrates to SVF = 1
const patchSvfWeight = (patch: SkyPatch): number =>
  (sinDeg(patch.altitudeDeg) * patch.solidAngleSr) / Math.PI

// the quads as a plane `heightM` above the ground meets them, every corner that much lower
const loweredBy = (quads: readonly Occluder[], heightM: Meters): readonly Occluder[] =>
  quads.map((quad) => ({
    ...quad,
    corners: {
      vertices: quad.corners.vertices.map((corner) => ({
        ...corner,
        zM: (corner.zM - heightM) as Meters,
      })),
    },
  }))

// the request as a plane above the ground is cast: its own cells, every quad lowered by its height,
// and no time window, which is read at the ground alone
const requestAt = (
  request: AccumulationRequest,
  { heightM, grid }: CastPlane,
): AccumulationRequest => {
  const { beamPanels, poseGroups } = request
  return {
    ...request,
    grid,
    panels: loweredBy(request.panels, heightM),
    beamPanels: beamPanels === null ? null : (bin) => loweredBy(beamPanels(bin), heightM),
    poseGroups: {
      length: poseGroups.length,
      *[Symbol.iterator]() {
        for (const group of poseGroups) yield { ...group, panels: loweredBy(group.panels, heightM) }
      },
    },
    windowSkies: [],
  }
}

// casts every direction on to the cells of the request's grid
const castPlane = async (
  request: AccumulationRequest,
  report: (passesDone: number, passesTotal: number) => void,
): Promise<PlaneAccumulation> => {
  const cells = request.grid.cols * request.grid.rows
  const beamWhPerM2 = new Float32Array(cells)
  const diffuseWhPerM2 = new Float32Array(cells)
  const skyViewFactor = new Float32Array(cells)
  const monthlyBeamWhPerM2 = Array.from({ length: 12 }, () => new Float32Array(cells))
  const monthlyDiffuseWhPerM2 = Array.from({ length: 12 }, () => new Float32Array(cells))

  const { sky, monthlySkies, windowSkies, panels, grid, leafOnMonths, poseGroups } = request
  const alignedTo = (skies: readonly CumulativeSky[]): readonly CumulativeSky[] =>
    skies.filter(
      (other) =>
        other.patches.length === sky.patches.length &&
        other.sunDirections.length === sky.sunDirections.length,
    )
  const aligned = alignedTo(monthlySkies)
  const windows = alignedTo(windowSkies)
  const windowWhPerM2 = windows.map(() => new Float32Array(cells))
  const passesTotal = sky.sunDirections.length + poseGroups.length * sky.patches.length
  const chunk = Math.max(1, request.passesPerFrame)
  let passesDone = 0
  // a leafless pass that would just repeat the in-leaf one is skipped: no tree drawn, or an
  // all-evergreen one, both leave every quad's two figures equal
  const seasonQuadsDiffer = leafOnMonths !== null && isSeasonal(panels)

  for (let j = 0; j < sky.sunDirections.length; j += 1) {
    const bin = sky.sunDirections[j]
    if (bin !== undefined && bin.z > 0) {
      const posed = request.beamPanels === null ? panels : request.beamPanels(j)
      if (leafOnMonths === null) {
        const { direct, light } = castDirection(grid, posed, bin)
        // the bin weight is DNI Wh/m2, so project onto the horizontal ground with dir.z
        addScaled(beamWhPerM2, light, bin.beamWeightWhPerM2 * bin.z)
        for (let m = 0; m < aligned.length; m += 1) {
          const monthBin = aligned[m]?.sunDirections[j]
          const target = monthlyBeamWhPerM2[m]
          if (monthBin !== undefined && target !== undefined) {
            addScaled(target, light, monthBin.beamWeightWhPerM2 * bin.z)
          }
        }
        for (let w = 0; w < windows.length; w += 1) {
          const windowBin = windows[w]?.sunDirections[j]
          const target = windowWhPerM2[w]
          if (windowBin !== undefined && target !== undefined) {
            addScaled(target, direct, windowBin.beamWeightWhPerM2 * bin.z)
          }
        }
      } else {
        const on = castDirection(grid, posed, bin)
        const lightOff = seasonQuadsDiffer
          ? castDirection(grid, leaflessQuads(posed), bin).light
          : on.light
        // annual has no weight of its own here: it's the sum of the months below, each shaded
        // by the crown it actually had that month, the way annualFromMonthly sums the sky itself
        for (let m = 0; m < aligned.length; m += 1) {
          const monthBin = aligned[m]?.sunDirections[j]
          const target = monthlyBeamWhPerM2[m]
          if (monthBin !== undefined && target !== undefined) {
            const variant = leafOnMonths[m] === true ? on.light : lightOff
            const weight = monthBin.beamWeightWhPerM2 * bin.z
            addScaled(target, variant, weight)
            addScaled(beamWhPerM2, variant, weight)
          }
        }
        // a time window reads the in-leaf figure whatever its months: the one window shipped is
        // the growing season, which the leaf-on months follow closely, and a window's weights
        // carry no month to pick a variant by. A documented approximation (Record 26)
        for (let w = 0; w < windows.length; w += 1) {
          const windowBin = windows[w]?.sunDirections[j]
          const target = windowWhPerM2[w]
          if (windowBin !== undefined && target !== undefined) {
            addScaled(target, on.direct, windowBin.beamWeightWhPerM2 * bin.z)
          }
        }
      }
    }
    passesDone += 1
    if (passesDone % chunk === 0) {
      report(passesDone, passesTotal)
      await yieldToHost()
    }
  }

  for (const group of poseGroups) {
    const { weights } = group
    // a group with no light, the night pose that only carries the sky view factor, would scale
    // every leafless pass by zero, so it casts none
    const groupLit = [weights.annual, ...weights.monthly, ...weights.windows].some((patches) =>
      patches.some((weight) => weight !== 0),
    )
    // the group's own panels decide whether a leafless pass would differ from the in-leaf one
    const groupSeasonal = leafOnMonths !== null && groupLit && isSeasonal(group.panels)
    for (let i = 0; i < sky.patches.length; i += 1) {
      const patch = sky.patches[i]
      if (patch !== undefined && patch.altitudeDeg > 0) {
        const dir = patchDirection(patch)
        // one group's passes build the sky view factor, and the rest add nothing to it
        const svfWeight = group.carriesSkyViewFactor ? patchSvfWeight(patch) : 0
        if (leafOnMonths === null) {
          const { direct, light } = castDirection(grid, group.panels, dir)
          addScaled(diffuseWhPerM2, light, at(weights.annual, i))
          // the sky-view factor is the sky a cell sees, so it keeps the direct view alone
          addScaled(skyViewFactor, direct, svfWeight)
          for (let m = 0; m < weights.monthly.length; m += 1) {
            const monthWeights = weights.monthly[m]
            const target = monthlyDiffuseWhPerM2[m]
            if (monthWeights !== undefined && target !== undefined) {
              addScaled(target, light, at(monthWeights, i))
            }
          }
          for (let w = 0; w < weights.windows.length; w += 1) {
            const windowWeights = weights.windows[w]
            const target = windowWhPerM2[w]
            if (windowWeights !== undefined && target !== undefined) {
              addScaled(target, direct, at(windowWeights, i))
            }
          }
        } else {
          const on = castDirection(grid, group.panels, dir)
          const lightOff = groupSeasonal
            ? castDirection(grid, leaflessQuads(group.panels), dir).light
            : on.light
          // the sky-view factor reads the in-leaf figure too, the growing season being what the
          // beds are judged over: the same documented approximation as the windows above
          addScaled(skyViewFactor, on.direct, svfWeight)
          for (let m = 0; m < weights.monthly.length; m += 1) {
            const monthWeights = weights.monthly[m]
            const target = monthlyDiffuseWhPerM2[m]
            if (monthWeights !== undefined && target !== undefined) {
              const variant = leafOnMonths[m] === true ? on.light : lightOff
              const weight = at(monthWeights, i)
              addScaled(target, variant, weight)
              addScaled(diffuseWhPerM2, variant, weight)
            }
          }
          for (let w = 0; w < weights.windows.length; w += 1) {
            const windowWeights = weights.windows[w]
            const target = windowWhPerM2[w]
            if (windowWeights !== undefined && target !== undefined) {
              addScaled(target, on.direct, at(windowWeights, i))
            }
          }
        }
      }
      passesDone += 1
      if (passesDone % chunk === 0) {
        report(passesDone, passesTotal)
        await yieldToHost()
      }
    }
  }

  report(passesDone, passesTotal)
  return {
    beamWhPerM2,
    diffuseWhPerM2,
    monthlyBeamWhPerM2,
    monthlyDiffuseWhPerM2,
    windowWhPerM2,
    skyViewFactor,
  }
}

export const createCpuReferenceBackend = (): SkyMatrixBackend => ({
  kind: 'cpu-reference',
  available: true,
  async accumulate(
    request: AccumulationRequest,
    onProgress: (progress: AccumulationProgress) => void,
  ): Promise<AccumulationResult> {
    const started = Date.now()
    const planes = request.above ?? []
    // the ground and each plane cast the same passes, so one bar counts them all and only moves on
    const progressOn =
      (cast: number) =>
      (passesDone: number, passesTotal: number): void =>
        onProgress({
          passesDone: cast * passesTotal + passesDone,
          passesTotal: (1 + planes.length) * passesTotal,
          elapsedMs: Date.now() - started,
        })
    const ground = await castPlane(request, progressOn(0))
    const above: PlaneAccumulation[] = []
    for (const [index, plane] of planes.entries()) {
      above.push(await castPlane(requestAt(request, plane), progressOn(index + 1)))
    }
    return { ...ground, above, backend: 'cpu-reference', elapsedMs: Date.now() - started }
  },
  dispose() {},
})

// xorshift32 keeps the sampler deterministic across platforms
const randomStream = (seed: number): (() => number) => {
  let state = seed === 0 ? 0x9e3779b9 : seed >>> 0
  return () => {
    state ^= state << 13
    state ^= state >>> 17
    state ^= state << 5
    return ((state >>> 0) % 0x1000000) / 0x1000000
  }
}

export const monteCarloSkyViewFactor = (
  visibility: (dirX: number, dirY: number, dirZ: number) => number,
  sampleCount: number,
  seed: number,
): { readonly svf: number; readonly standardError: number } => {
  const samples = Math.max(1, sampleCount)
  const random = randomStream(seed)
  let total = 0
  for (let i = 0; i < samples; i += 1) {
    // cosine-weighted hemisphere: theta = asin(sqrt(u1)) measured from the horizon
    const u1 = random()
    const u2 = random()
    const sinTheta = Math.sqrt(u1)
    const cosTheta = Math.sqrt(Math.max(0, 1 - u1))
    const phi = 2 * Math.PI * u2
    total += visibility(cosTheta * Math.cos(phi), cosTheta * Math.sin(phi), sinTheta)
  }
  const svf = total / samples
  return { svf, standardError: Math.sqrt(Math.max(0, svf * (1 - svf)) / samples) }
}
