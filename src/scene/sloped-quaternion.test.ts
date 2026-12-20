import { describe, expect, it } from 'bun:test'
import { Quaternion, Vector3 } from 'three'
import { axisFrame } from '../sim/geometry'
import { degrees } from '../types/units'
import { moduleQuaternion, slopedModuleQuaternion, slopedTubeQuaternion } from './sceneMath'

const DEG = Math.PI / 180

/** A direction in east, north and up, as the scene has it: east, up and south */
const inScene = ([east, north, up]: readonly [number, number, number]): Vector3 =>
  new Vector3(east, up, -north)

const turned = (q: readonly [number, number, number, number], v: Vector3): Vector3 =>
  v.clone().applyQuaternion(new Quaternion(...q))

const near = (got: Vector3, want: Vector3): void => {
  expect(got.x).toBeCloseTo(want.x, 9)
  expect(got.y).toBeCloseTo(want.y, 9)
  expect(got.z).toBeCloseTo(want.z, 9)
}

const AXES = [
  [20, 180],
  [20, 0],
  [10, 90],
  [30, 225],
  [-15, 180],
] as const

describe('a row on a sloped axis, drawn', () => {
  it('lays the torque tube along the axis, which descends toward its azimuth', () => {
    for (const [tilt, azimuth] of AXES) {
      // the tube's cylinder lies along x, and the axis points east, up and south as pvlib's does
      const along = turned(slopedTubeQuaternion(tilt, azimuth), new Vector3(1, 0, 0))
      near(
        along,
        new Vector3(
          Math.sin(azimuth * DEG) * Math.cos(tilt * DEG),
          -Math.sin(tilt * DEG),
          -Math.cos(azimuth * DEG) * Math.cos(tilt * DEG),
        ),
      )
    }
  })

  it('lays a module with its width along the axis, its height across the axis and its face along the normal', () => {
    for (const [tilt, azimuth] of AXES) {
      for (const rotation of [-55, -20, 0, 30, 55]) {
        const frame = axisFrame(degrees(tilt), degrees(azimuth), degrees(rotation))
        const q = slopedModuleQuaternion(tilt, azimuth, rotation)
        near(turned(q, new Vector3(1, 0, 0)), inScene(frame.along))
        // the module's height runs against the frame's slope vector
        near(turned(q, new Vector3(0, 1, 0)), inScene(frame.across).negate())
        near(turned(q, new Vector3(0, 0, 1)), inScene(frame.normal))
      }
    }
  })

  it('faces a module the way moduleQuaternion does on a level axis', () => {
    // a level axis turned a positive rotation faces a quarter turn round from the axis, tilted by
    // the rotation, and the module's width lies along the axis either way
    for (const azimuth of [0, 90, 180, 225]) {
      for (const rotation of [10, 30, 55]) {
        const level = slopedModuleQuaternion(0, azimuth, rotation)
        const old = moduleQuaternion(rotation, azimuth + 90)
        for (const axis of [new Vector3(1, 0, 0), new Vector3(0, 1, 0), new Vector3(0, 0, 1)]) {
          near(turned(level, axis), turned(old, axis))
        }
      }
    }
  })
})
