import type { GridSpec, Polygon2D, Ring2D, UnitVec3, Vec2M, Vec3M } from '../types/geo'
import type { Occluder } from '../types/pv'
import type { Degrees, Fraction, Meters, Radians } from '../types/units'
import { glassReflectance } from './glass'
import { at, cosDeg, sinDeg } from './math'

// the part of a quad at or above z = 0, one step of Sutherland and Hodgman's clip. The light on a
// plane above the ground is read with every quad lowered by the plane's height, which leaves some of
// them partly under it, and a part under the plane casts nothing on it. A quad with no corner under
// 0 comes back as it is
const aboveGround = (vertices: readonly Vec3M[]): readonly Vec3M[] => {
  if (!vertices.some((corner) => corner.zM < 0)) return vertices
  const kept: Vec3M[] = []
  for (let i = 0; i < vertices.length; i += 1) {
    const from = vertices[i] as Vec3M
    const to = vertices[(i + 1) % vertices.length] as Vec3M
    const fromKept = from.zM >= 0
    const toKept = to.zM >= 0
    if (fromKept) kept.push(from)
    if (fromKept === toKept) continue
    const t = from.zM / (from.zM - to.zM)
    kept.push({
      xM: (from.xM + t * (to.xM - from.xM)) as Meters,
      yM: (from.yM + t * (to.yM - from.yM)) as Meters,
      zM: 0 as Meters,
    })
  }
  return kept
}

export const projectPanelToGround: (panel: Occluder, sun: UnitVec3) => Polygon2D = (panel, sun) => {
  if (sun.z <= 1e-6) return { exterior: [], holes: [] }
  const exterior: Vec2M[] = aboveGround(panel.corners.vertices).map((corner) => {
    const t = corner.zM / sun.z
    return { xM: (corner.xM - sun.x * t) as Meters, yM: (corner.yM - sun.y * t) as Meters }
  })
  return { exterior, holes: [] }
}

const ringContains = (ring: Ring2D, point: Vec2M): boolean => {
  let inside = false
  for (let i = 0, j = ring.length - 1; i < ring.length; j = i, i += 1) {
    const pi = ring[i] as Vec2M
    const pj = ring[j] as Vec2M
    const crosses =
      pi.yM > point.yM !== pj.yM > point.yM &&
      point.xM < ((pj.xM - pi.xM) * (point.yM - pi.yM)) / (pj.yM - pi.yM) + pi.xM
    if (crosses) inside = !inside
  }
  return inside
}

export const pointInPolygon: (point: Vec2M, polygon: Polygon2D) => boolean = (point, polygon) =>
  ringContains(polygon.exterior, point) && !polygon.holes.some((hole) => ringContains(hole, point))

interface GroundShadow {
  readonly polygon: Polygon2D
  readonly minX: number
  readonly maxX: number
  readonly minY: number
  readonly maxY: number
  readonly transmittance: Fraction
}

const ringBounds = (ring: Ring2D): Omit<GroundShadow, 'polygon' | 'transmittance'> => {
  let minX = Infinity
  let maxX = -Infinity
  let minY = Infinity
  let maxY = -Infinity
  for (const p of ring) {
    minX = Math.min(minX, p.xM)
    maxX = Math.max(maxX, p.xM)
    minY = Math.min(minY, p.yM)
    maxY = Math.max(maxY, p.yM)
  }
  return { minX, maxX, minY, maxY }
}

// the stretch of a line of constant y that lies inside a shadow
interface ShadowStretch {
  readonly fromX: number
  readonly toX: number
  readonly transmittance: Fraction
}

// where a line of constant y passes through the shadows. An edge's crossing is `ringContains`' own,
// and so is the rule: a point lies inside where an odd number of crossings are beyond it, which is
// between the first crossing and the second, the third and the fourth, and so on
const stretchesAt = (shadows: readonly GroundShadow[], y: number): ShadowStretch[] => {
  const stretches: ShadowStretch[] = []
  for (const { polygon, minY, maxY, transmittance } of shadows) {
    if (y < minY || y > maxY) continue
    const ring = polygon.exterior
    const crossings: number[] = []
    for (let i = 0, j = ring.length - 1; i < ring.length; j = i, i += 1) {
      const pi = ring[i] as Vec2M
      const pj = ring[j] as Vec2M
      if (pi.yM > y !== pj.yM > y) {
        crossings.push(((pj.xM - pi.xM) * (y - pi.yM)) / (pj.yM - pi.yM) + pi.xM)
      }
    }
    crossings.sort((a, b) => a - b)
    for (let i = 0; i + 1 < crossings.length; i += 2) {
      stretches.push({
        fromX: crossings[i] as number,
        toX: crossings[i + 1] as number,
        transmittance,
      })
    }
  }
  return stretches
}

export const beamVisibilityRaster: (
  grid: GridSpec,
  panels: readonly Occluder[],
  sun: UnitVec3,
  moduleTransmittance: Fraction,
  subSamplesPerCell: number,
) => Float32Array = (grid, panels, sun, moduleTransmittance, subSamplesPerCell) => {
  const result = new Float32Array(grid.cols * grid.rows)
  if (sun.z <= 1e-6) return result

  const shadows: GroundShadow[] = []
  for (const panel of panels) {
    const polygon = projectPanelToGround(panel, sun)
    if (polygon.exterior.length === 0) continue
    shadows.push({
      polygon,
      ...ringBounds(polygon.exterior),
      transmittance: panel.transmittance ?? moduleTransmittance,
    })
  }

  const subSamples = Math.max(1, subSamplesPerCell)
  const totalSamples = subSamples * subSamples
  const step = grid.cellSizeM / subSamples

  result.fill(1)
  for (let row = 0; row < grid.rows; row += 1) {
    const cellMinY = grid.extent.minYM + row * grid.cellSizeM
    // a row of cells asks the shadows once for each of its lines of samples
    const lines = Array.from({ length: subSamples }, (_, sj) =>
      stretchesAt(shadows, cellMinY + (sj + 0.5) * step),
    )
    if (lines.every((line) => line.length === 0)) continue
    for (let col = 0; col < grid.cols; col += 1) {
      const cellMinX = grid.extent.minXM + col * grid.cellSizeM
      let total = 0
      for (let si = 0; si < subSamples; si += 1) {
        const sampleX = cellMinX + (si + 0.5) * step
        for (const line of lines) {
          // the open figure is 1. A sample under one or more shadows keeps the smallest of their
          // transmittances, so a ray through two faces of one crown counts once
          let sampleTransmittance = 1
          for (const { fromX, toX, transmittance } of line) {
            if (sampleX >= fromX && sampleX < toX && transmittance < sampleTransmittance) {
              sampleTransmittance = transmittance
            }
          }
          total += sampleTransmittance
        }
      }
      result[row * grid.cols + col] = total / totalSamples
    }
  }
  return result
}

/** Two normals whose components are this close to each other mirror a direction the same way */
const NORMAL_TOLERANCE = 1e-9

export const sameNormal = (a: UnitVec3, b: UnitVec3): boolean =>
  Math.abs(a.x - b.x) <= NORMAL_TOLERANCE &&
  Math.abs(a.y - b.y) <= NORMAL_TOLERANCE &&
  Math.abs(a.z - b.z) <= NORMAL_TOLERANCE

/**
 * Quads this close along a ray lie on each other, as the panels of an array added on top of another
 * do. A ray leaving a mirror passes one that lies on it, and of two mirrors in one place the earlier
 * in the list reflects
 */
export const MIRROR_CLEARANCE_M = 1e-3

// a quad as the rays of one direction meet it from the ground: its shadow, and the plane through its
// first, second and last corners, which is where the GPU's shader takes it too
interface CastQuad extends GroundShadow {
  readonly normalX: number
  readonly normalY: number
  // the plane's normal dotted with a point of the plane, and with the direction
  readonly offset: number
  readonly across: number
}

const castQuads = (quads: readonly Occluder[], direction: UnitVec3): readonly CastQuad[] =>
  quads.map((quad) => {
    const polygon = projectPanelToGround(quad, direction)
    const { vertices } = quad.corners
    const origin = vertices[0] as Vec3M
    const second = vertices[1] as Vec3M
    const last = vertices[vertices.length - 1] as Vec3M
    const ax = second.xM - origin.xM
    const ay = second.yM - origin.yM
    const az = second.zM - origin.zM
    const bx = last.xM - origin.xM
    const by = last.yM - origin.yM
    const bz = last.zM - origin.zM
    const nx = ay * bz - az * by
    const ny = az * bx - ax * bz
    const nz = ax * by - ay * bx
    return {
      polygon,
      ...ringBounds(polygon.exterior),
      transmittance: quad.transmittance ?? (0 as Fraction),
      normalX: nx,
      normalY: ny,
      offset: nx * origin.xM + ny * origin.yM + nz * origin.zM,
      across: nx * direction.x + ny * direction.y + nz * direction.z,
    }
  })

// how far along its direction a ground point's ray meets a quad, or 0 where it misses
const distanceTo = (quad: CastQuad, point: Vec2M): number => {
  if (
    point.xM < quad.minX ||
    point.xM > quad.maxX ||
    point.yM < quad.minY ||
    point.yM > quad.maxY ||
    Math.abs(quad.across) < 1e-9 ||
    !pointInPolygon(point, quad.polygon)
  ) {
    return 0
  }
  return (quad.offset - quad.normalX * point.xM - quad.normalY * point.yM) / quad.across
}

// the least transmittance of the quads a ground point's ray meets between `near` and `far` along it,
// 1 where it meets none, leaving out the mirror itself. A quad that lies on the mirror at `far` counts
// when it comes earlier in the list, so of two mirrors in one place one reflects
const passing = (
  quads: readonly CastQuad[],
  point: Vec2M,
  mirror: number,
  near: number,
  far: number,
): number => {
  let least = 1
  for (let i = 0; i < quads.length && least > 0; i += 1) {
    if (i === mirror) continue
    const quad = quads[i] as CastQuad
    const t = distanceTo(quad, point)
    if (t > near && t < far + (i < mirror ? MIRROR_CLEARANCE_M : -MIRROR_CLEARANCE_M)) {
      least = Math.min(least, quad.transmittance)
    }
  }
  return least
}

/**
 * The light of one direction that the panels' glass mirrors on to each cell's center, over what the
 * direction lays on open level ground. A quad with a `normal` mirrors on both faces, and a ground
 * point sees the source of direction s in it along q = s - 2 (s.n) n, so the cells that see it are
 * those in the mirror's projection along q. A cell is lit when nothing stands nearer along q and nothing stands
 * along s from the mirror. Each of the two legs lets through the least transmittance of what it
 * crosses, and the light takes the lesser of the two
 */
export const mirroredLightRaster: (
  grid: GridSpec,
  panels: readonly Occluder[],
  sun: UnitVec3,
) => Float32Array = (grid, panels, sun) => {
  const { cols, rows, cellSizeM, extent } = grid
  const result = new Float32Array(cols * rows)
  if (sun.z <= 1e-6) return result

  const alongSun = castQuads(panels, sun)
  // the panels of an array share their normal, so their mirrored direction and its shadows
  let cast: { readonly normal: UnitVec3; readonly quads: readonly CastQuad[] } | null = null
  for (let mirror = 0; mirror < panels.length; mirror += 1) {
    const normal = panels[mirror]?.normal
    if (normal === undefined) continue
    const facing = sun.x * normal.x + sun.y * normal.y + sun.z * normal.z
    const q: UnitVec3 = {
      x: sun.x - 2 * facing * normal.x,
      y: sun.y - 2 * facing * normal.y,
      z: sun.z - 2 * facing * normal.z,
    }
    if (q.z <= 1e-6) continue
    if (cast === null || !sameNormal(cast.normal, normal)) {
      cast = { normal, quads: castQuads(panels, q) }
    }
    const image = cast.quads[mirror] as CastQuad
    const worth = (glassReflectance(Math.abs(facing)) * q.z) / sun.z
    const lastCol = Math.min(cols - 1, Math.floor((image.maxX - extent.minXM) / cellSizeM - 0.5))
    const lastRow = Math.min(rows - 1, Math.floor((image.maxY - extent.minYM) / cellSizeM - 0.5))
    const firstCol = Math.max(0, Math.ceil((image.minX - extent.minXM) / cellSizeM - 0.5))
    const firstRow = Math.max(0, Math.ceil((image.minY - extent.minYM) / cellSizeM - 0.5))
    for (let row = firstRow; row <= lastRow; row += 1) {
      for (let col = firstCol; col <= lastCol; col += 1) {
        const point: Vec2M = {
          xM: (extent.minXM + (col + 0.5) * cellSizeM) as Meters,
          yM: (extent.minYM + (row + 0.5) * cellSizeM) as Meters,
        }
        const t = distanceTo(image, point)
        if (t <= 0) continue
        const first = passing(cast.quads, point, mirror, 0, t)
        if (first === 0) continue
        // the ground point whose ray toward the sun passes through that point of the mirror, `back`
        // along it
        const back = (t * q.z) / sun.z
        const foot: Vec2M = {
          xM: (point.xM + t * q.x - back * sun.x) as Meters,
          yM: (point.yM + t * q.y - back * sun.y) as Meters,
        }
        const second = passing(alongSun, foot, mirror, back + MIRROR_CLEARANCE_M, Infinity)
        const cell = row * cols + col
        result[cell] = at(result, cell) + Math.min(first, second) * worth
      }
    }
  }
  return result
}

export const shadedGroundFractionInfiniteRows: (
  collectorWidthM: Meters,
  pitchM: Meters,
  tiltDeg: Degrees,
  profileAngleRad: Radians,
  side: -1 | 0 | 1,
) => Fraction = (collectorWidthM, pitchM, tiltDeg, profileAngleRad, side) => {
  if (profileAngleRad <= 0) return 1 as Fraction
  const shaded =
    (collectorWidthM / pitchM) *
    Math.abs(cosDeg(tiltDeg) + (side * sinDeg(tiltDeg)) / Math.tan(profileAngleRad))
  return Math.min(1, shaded) as Fraction
}

// the Sun's mean angular diameter, 0.533 deg limb to limb, so the width needs no doubling
const SUN_ANGULAR_DIAMETER_RAD = 0.0093

/** The penumbra's width across the ray at a slant distance. On the ground it is 1/sin(elevation) wider */
export const penumbraWidthM: (slantDistanceM: Meters) => Meters = (slantDistanceM) =>
  (SUN_ANGULAR_DIAMETER_RAD * slantDistanceM) as Meters
