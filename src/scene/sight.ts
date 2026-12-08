import type { Quad } from '../state/derive'
import { type Angle, cross, dot, type Framing, type Triple } from './framing'

/**
 * The line of sight from the camera to a bed, and the panel rows that can stand in it.
 *
 * A flight that keeps the player's angle can land where the row hides the bed from that angle: a
 * bed on the far side of the row is behind it from across it, over the panels or under them. The
 * leg then lands at the angle nearest the player's own from which the bed shows, over the row or
 * round its end, which keeps as much of their view as the row allows. A bed under the panels
 * shows from nowhere, and the leg keeps the player's angle
 */

const sub = (a: Triple, b: Triple): Triple => [a[0] - b[0], a[1] - b[1], a[2] - b[2]]

/** Whether the straight line from `from` to `to` passes through the surface `quad` spans */
export const cutBy = (quad: Quad, from: Triple, to: Triple): boolean => {
  const [a, b, , d] = quad
  const along = sub(b, a)
  const across = sub(d, a)
  const normal = cross(along, across)
  const line = sub(to, from)
  const facing = dot(line, normal)
  // a line in the surface's own plane cuts nothing
  if (Math.abs(facing) < 1e-9) return false
  const at = dot(sub(a, from), normal) / facing
  if (at <= 0 || at >= 1) return false
  const hit = sub([from[0] + line[0] * at, from[1] + line[1] * at, from[2] + line[2] * at], a)
  const u = dot(hit, along) / dot(along, along)
  const v = dot(hit, across) / dot(across, across)
  return u >= 0 && u <= 1 && v >= 0 && v <= 1
}

const grounded = (corner: Triple): Triple => [corner[0], 0, corner[2]]

/**
 * A row as the eye meets it: the panels and the space under them down to the ground, as the
 * collector and the four faces hanging from its edges. A bed seen under a panel's edge is a bed
 * behind a panel, with the row filling the frame, so a line of sight that passes under the row
 * is as cut as one through it
 */
export const rowFaces = (collector: Quad): readonly Quad[] => {
  const [a, b, c, d] = collector
  const hanging = (from: Triple, to: Triple): Quad => [from, to, grounded(to), grounded(from)]
  return [collector, hanging(a, b), hanging(b, c), hanging(c, d), hanging(d, a)]
}

/**
 * Whether the rows stand between the camera and a bed: the line to the bed's center, or the
 * lines to two of its corners, pass through a row's panels or under them. One corner behind a
 * row's end is a bed still in view
 */
export const viewBlocked = (
  collectors: readonly Quad[],
  position: Triple,
  target: Triple,
  corners: readonly Triple[],
): boolean => {
  const faces = collectors.flatMap(rowFaces)
  const cut = (to: Triple): boolean => faces.some((quad) => cutBy(quad, position, to))
  if (cut(target)) return true
  let hidden = 0
  for (const corner of corners) if (cut(corner)) hidden += 1
  return hidden >= 2
}

/** The polar angles a leg may land at, the orbit's own range */
export interface PolarRange {
  readonly minPhi: number
  readonly maxPhi: number
}

const DEG = Math.PI / 180
/** A turn round the garden the search takes at a time */
const THETA_STEP = 15 * DEG
/** A rise or a drop the search takes at a time */
const PHI_STEP = 7.5 * DEG
/** How far round the search goes either way: all the way to the far side */
const THETA_STEPS = 12

/**
 * The angles near the camera's own, the nearest first: every turn of up to half a circle either
 * way, in steps, with every polar angle in the orbit's range reached in steps from the camera's
 * own, the camera's own left out. Ordered by the angular distance from the camera's own, so the
 * first clear one is the least move away from the view the player chose
 */
export const anglesNear = (angle: Angle, range: PolarRange): readonly Angle[] => {
  const phis: number[] = []
  for (let phi = angle.phi; phi >= range.minPhi; phi -= PHI_STEP) phis.push(phi)
  for (let phi = angle.phi + PHI_STEP; phi <= range.maxPhi; phi += PHI_STEP) phis.push(phi)
  const near: { readonly angle: Angle; readonly away: number }[] = []
  for (let turn = -THETA_STEPS; turn <= THETA_STEPS; turn += 1) {
    for (const phi of phis) {
      if (turn === 0 && phi === angle.phi) continue
      near.push({
        angle: { theta: angle.theta + turn * THETA_STEP, phi },
        away: Math.hypot(turn * THETA_STEP, phi - angle.phi),
      })
    }
  }
  return near.sort((a, b) => a.away - b.away).map((each) => each.angle)
}

/**
 * The angle a leg to a bed lands at: the camera's own where nothing stands between it and the
 * bed from there, and otherwise the nearest angle from which the panels don't hide the bed. The
 * camera's own again where no angle in reach is clear, since a blocked view from the player's
 * side beats a swing to nowhere. `framingAt` frames the bed from a candidate angle
 */
export const clearAngle = (
  angle: Angle,
  range: PolarRange,
  collectors: readonly Quad[],
  corners: readonly Triple[],
  framingAt: (angle: Angle) => Framing | null,
): Angle => {
  const clear = (candidate: Angle): boolean => {
    const framing = framingAt(candidate)
    return framing !== null && !viewBlocked(collectors, framing.position, framing.target, corners)
  }
  if (collectors.length === 0 || clear(angle)) return angle
  return anglesNear(angle, range).find(clear) ?? angle
}
