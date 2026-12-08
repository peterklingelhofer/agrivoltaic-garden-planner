import { describe, expect, it } from 'bun:test'
import type { Quad } from '../state/derive'
import type { Angle, Framing, Triple } from './framing'
import { anglesNear, clearAngle, cutBy, rowFaces, viewBlocked } from './sight'

/** A panel surface standing in the plane x = 5, from 1 m to 3 m up, 8 m long along z */
const PANEL: Quad = [
  [5, 1, -4],
  [5, 1, 4],
  [5, 3, 4],
  [5, 3, -4],
]

const DEG = Math.PI / 180

describe('a line of sight and a panel', () => {
  it('is cut where the line passes through the surface, and not past its edges', () => {
    // through the middle of the panel, 2 m up where it crosses x = 5
    expect(cutBy(PANEL, [10, 3, 0], [0, 1, 0])).toBe(true)
    // over the top, under the bottom, and past the end
    expect(cutBy(PANEL, [10, 6, 0], [0, 4, 0])).toBe(false)
    expect(cutBy(PANEL, [10, 0.5, 0], [0, 0.5, 0])).toBe(false)
    expect(cutBy(PANEL, [10, 2, 6], [0, 2, 6])).toBe(false)
    // a line that stops short of the surface, and one that starts beyond it
    expect(cutBy(PANEL, [10, 2, 0], [6, 2, 0])).toBe(false)
    expect(cutBy(PANEL, [4, 2, 0], [0, 2, 0])).toBe(false)
    // and one lying in the surface's own plane
    expect(cutBy(PANEL, [5, 2, -3], [5, 2, 3])).toBe(false)
  })

  it('hangs the space under a row from its edges down to the ground', () => {
    const faces = rowFaces(PANEL)
    expect(faces).toHaveLength(5)
    expect(faces[0]).toBe(PANEL)
    // the face under the panel's near edge reaches the ground, and a line under the panel cuts it
    expect(faces[1]).toEqual([
      [5, 1, -4],
      [5, 1, 4],
      [5, 0, 4],
      [5, 0, -4],
    ])
    expect(faces.some((face) => cutBy(face, [10, 0.5, 0], [0, 0.5, 0]))).toBe(true)
  })

  it('blocks the view when the center is hidden, or two corners are, and not for one corner', () => {
    const camera: Triple = [10, 3, 0]
    const corners: readonly Triple[] = [
      [-1, 0, -1],
      [1, 0, -1],
      [1, 0, 1],
      [-1, 0, 1],
    ]
    // from 3 m up at x = 10, the line to the ground at x = 0 crosses x = 5 at 1.5 m: the panel
    expect(viewBlocked([PANEL], camera, [0, 0, 0], corners)).toBe(true)
    // from 1 m up it crosses at 0.5 m, under the panel, which is as blocked
    expect(viewBlocked([PANEL], [10, 1, 0], [0, 0, 0], corners)).toBe(true)
    // from 8 m up the lines to the center and the corners all pass over it
    expect(viewBlocked([PANEL], [10, 8, 0], [0, 0, 0], corners)).toBe(false)
    // from 6.3 m up the center shows over the panel and the near corners hide behind it: two of
    // them hidden is blocked, one isn't
    const high: Triple = [10, 6.3, 0]
    expect(cutBy(PANEL, high, [0, 0, 0])).toBe(false)
    expect(
      viewBlocked(
        [PANEL],
        high,
        [0, 0, 0],
        [
          [1, 0, -1],
          [1, 0, 1],
        ],
      ),
    ).toBe(true)
    expect(
      viewBlocked(
        [PANEL],
        high,
        [0, 0, 0],
        [
          [1, 0, -1],
          [-1, 0, 1],
        ],
      ),
    ).toBe(false)
    expect(viewBlocked([], camera, [0, 0, 0], corners)).toBe(false)
  })
})

describe('the angles near the camera', () => {
  const range = { minPhi: 1 * DEG, maxPhi: 88 * DEG }

  it('come nearest first, leave the camera own out and keep to the orbit range', () => {
    const own: Angle = { theta: 0.3, phi: 60 * DEG }
    const near = anglesNear(own, range)
    expect(near.length).toBeGreaterThan(100)
    expect(near.some((angle) => angle.theta === own.theta && angle.phi === own.phi)).toBe(false)
    const away = (angle: Angle): number => Math.hypot(angle.theta - own.theta, angle.phi - own.phi)
    for (let index = 1; index < near.length; index += 1) {
      expect(away(near[index] as Angle)).toBeGreaterThanOrEqual(
        away(near[index - 1] as Angle) - 1e-9,
      )
    }
    expect(near.every((angle) => angle.phi >= range.minPhi && angle.phi <= range.maxPhi)).toBe(true)
    // the first few are one step away: a rise, a drop, or a turn either way
    expect(away(near[0] as Angle)).toBeCloseTo(7.5 * DEG, 9)
  })

  it('lands at the camera own angle while the bed shows from it, and the nearest clear one otherwise', () => {
    // the camera stands 8 m from the bed at the center, at the angle's height. The panel at x = 5,
    // 3 m up at its top, hides the bed from the +x side until the camera stands high enough to
    // look over it, 22.5° up in three steps, which is nearer than the 45° turn that looks past
    // its end. The panel floats 1 m off the ground, and looking under it counts for nothing
    const framingAt = (angle: Angle): Framing => {
      const sinPhi = Math.sin(angle.phi)
      return {
        position: [
          8 * sinPhi * Math.sin(angle.theta),
          8 * Math.cos(angle.phi),
          8 * sinPhi * Math.cos(angle.theta),
        ],
        target: [0, 0, 0],
      }
    }
    const corners: readonly Triple[] = [
      [-0.5, 0, -0.5],
      [0.5, 0, -0.5],
      [0.5, 0, 0.5],
      [-0.5, 0, 0.5],
    ]
    // theta of 90° puts the camera at +x, on the far side of the panel, 15° over the horizon
    const low: Angle = { theta: 90 * DEG, phi: 75 * DEG }
    const landed = clearAngle(low, range, [PANEL], corners, framingAt)
    const at = framingAt(landed)
    expect(viewBlocked([PANEL], at.position, at.target, corners)).toBe(false)
    expect(landed.theta).toBeCloseTo(low.theta, 9)
    expect(landed.phi).toBeCloseTo(52.5 * DEG, 9)
    // from the other side the camera's own angle stands
    const clear: Angle = { theta: -90 * DEG, phi: 75 * DEG }
    expect(clearAngle(clear, range, [PANEL], corners, framingAt)).toEqual(clear)
    // and with no panels at all
    expect(clearAngle(low, range, [], corners, framingAt)).toEqual(low)
  })
})
