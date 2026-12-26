import { type RootState, useFrame, useThree } from '@react-three/fiber'
import ReactThreeTestRenderer from '@react-three/test-renderer'
import { afterEach, beforeEach, describe, expect, it } from 'bun:test'
import type { ReactElement } from 'react'
import { vi } from '../../test/vi'
import { makeArray, makeBed, makePlot } from '../state/defaults'
import { withDerived } from '../state/derive'
import { polygonOf, rectangleRing, vec2 } from '../state/geom'
import { useCameraSubject } from '../state/camera-subject'
import { COMPASS_ELEMENT_ID, headingDeg } from '../state/compass'
import { resetAppStore, useAppStore } from '../state/store'
import type { GardenPlot } from '../types/garden'
import type { PvArray } from '../types/pv'
import { degrees, meters } from '../types/units'
import { type Camera, type PerspectiveCamera, Vector3 } from 'three'
import { arrayLayout } from '../state/derive'
import { CompassBridge } from './Compass'
import { type OrbitPose, poseOf, positionOf, shortArc } from './flight'
import { viewBlocked } from './sight'
import {
  type Framing,
  framingFor,
  framingForBed,
  framingForSubject,
  type Triple,
  type View,
} from './framing'
import { type GuidedTour, TOUR_DEGREES_PER_SECOND, useGuidedTour } from './useGuidedTour'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

beforeEach(() => {
  resetAppStore()
  useCameraSubject.getState().set({ kind: 'plot' })
})
afterEach(() => vi.unstubAllGlobals())

const arrayFixture = (): PvArray =>
  withDerived({
    ...makeArray(1),
    geometry: {
      ...makeArray(1).geometry,
      rowAzimuthDeg: degrees(180),
      rowCount: 3,
      pitchM: meters(9),
    },
  })

const plotWith = (array: PvArray): GardenPlot => ({ ...makePlot(), arrays: [array] })

/** Registered after `useGuidedTour`'s own `useFrame`, so it reads the camera each frame only
 *  once the hook under test has had its chance to move it */
const makeHarness = (onFrame: (position: Triple) => void): (() => null) => {
  const Harness = (): null => {
    useGuidedTour()
    const { camera } = useThree()
    useFrame(() => {
      onFrame([camera.position.x, camera.position.y, camera.position.z])
    })
    return null
  }
  return Harness
}

describe('useGuidedTour', () => {
  it("doesn't re-teleport when a plot swap leaves the framed array numerically unchanged", async () => {
    const array = arrayFixture()
    const plot = plotWith(array)
    useAppStore.setState({ plot, example: 'showing' })

    let lastPosition: Triple | null = null
    const Harness = makeHarness((position) => {
      lastPosition = position
    })

    const renderer = await ReactThreeTestRenderer.create(<Harness />)
    const expected = framingFor(plot)
    expect(expected).not.toBeNull()

    // first frame: nothing has been framed yet, so this is the teleport
    await renderer.advanceFrames(1, 0.1)
    expect(lastPosition).toEqual(expected?.position)

    // second frame: already framed, so this is an orbit step away from the teleport point
    await renderer.advanceFrames(1, 0.1)
    expect(lastPosition).not.toEqual(expected?.position)

    // a scenario preview replaces `plot` with a different object carrying the same array
    // values: the bug this guards against was every such swap rebuilding `framing` and
    // teleporting the camera straight back to `expected`, undoing the orbit above.
    // `advanceFrames` re-invokes the last committed frame callback directly, bypassing React,
    // so the store update is wrapped in `act` to force the re-render that hands `useGuidedTour`
    // the new `plot` before the next frame runs
    await ReactThreeTestRenderer.act(async () => {
      useAppStore.setState({ previewPlot: plotWith({ ...array, geometry: { ...array.geometry } }) })
    })
    await renderer.advanceFrames(1, 0.1)

    expect(lastPosition).not.toEqual(expected?.position)
    await renderer.unmount()
  })

  it('does re-teleport when the swapped plot actually reframes the array', async () => {
    const array = arrayFixture()
    const plot = plotWith(array)
    useAppStore.setState({ plot, example: 'showing' })

    let lastPosition: Triple | null = null
    const Harness = makeHarness((position) => {
      lastPosition = position
    })

    const renderer = await ReactThreeTestRenderer.create(<Harness />)
    await renderer.advanceFrames(1, 0.1)
    await renderer.advanceFrames(1, 0.1)

    const reframed = plotWith({ ...array, geometry: { ...array.geometry, pitchM: meters(20) } })
    await ReactThreeTestRenderer.act(async () => {
      useAppStore.setState({ previewPlot: reframed })
    })
    await renderer.advanceFrames(1, 0.1)

    expect(lastPosition).toEqual(framingFor(reframed)?.position)
    await renderer.unmount()
  })

  /**
   * The compass reads the camera in a frame callback of its own. `GardenScene` mounts it below the
   * tour, as here, so it subscribes first. A jump to a new framing asks for no frame after itself,
   * so the needle has to be read after the camera has moved, in that same frame
   */
  it('turns the compass in the frame that jumps the camera', async () => {
    // the scene tests run with no page, and the needle is all the compass asks of one
    const needle = { style: { transform: '' }, dataset: { heading: '' } }
    vi.stubGlobal('document', {
      getElementById: (id: string) => (id === COMPASS_ELEMENT_ID ? needle : null),
    })
    useAppStore.setState({ plot: plotWith(arrayFixture()) })
    const seen: { camera: Camera | null } = { camera: null }
    const Harness = (): ReactElement => {
      useGuidedTour()
      seen.camera = useThree((s) => s.camera)
      return <CompassBridge />
    }
    const renderer = await ReactThreeTestRenderer.create(<Harness />)
    const camera = seen.camera as unknown as Camera
    // looking from the east, so the jump has somewhere to turn the needle from
    camera.position.set(30, 10, 0)
    camera.lookAt(0, 0, 0)
    await renderer.advanceFrames(1, 0.1)

    const up = new Vector3(0, 1, 0).applyQuaternion(camera.quaternion)
    const heading = Math.round(headingDeg(up.x, up.z))
    expect(heading).not.toBe(270)
    expect(needle.dataset.heading).toBe(String(heading))
    await renderer.unmount()
  })

  /**
   * `lookAt` rebuilds the camera's matrices before it turns it, and the bed labels project through
   * them in the frame of a jump
   */
  it('hands the frame that jumps the camera matrices turned with it', async () => {
    useAppStore.setState({ plot: plotWith(arrayFixture()) })
    const point = new Vector3(5, 0, 5)
    const seen: { camera: Camera | null; projected: Vector3 | null } = {
      camera: null,
      projected: null,
    }
    const Harness = (): null => {
      useGuidedTour()
      seen.camera = useThree((s) => s.camera)
      useFrame(({ camera }) => {
        seen.projected = point.clone().project(camera)
      })
      return null
    }
    const renderer = await ReactThreeTestRenderer.create(<Harness />)
    const camera = seen.camera as unknown as Camera
    // looking from the east, so the jump turns the camera as well as moving it
    camera.position.set(30, 10, 0)
    camera.lookAt(0, 0, 0)
    await renderer.advanceFrames(1, 0.1)
    const inFrame = seen.projected as unknown as Vector3

    camera.updateMatrixWorld()
    const turned = point.clone().project(camera)
    expect(inFrame.x).toBeCloseTo(turned.x, 6)
    expect(inFrame.y).toBeCloseTo(turned.y, 6)
    await renderer.unmount()
  })

  /**
   * The scene's OrbitControls, as far as the hook reads them: the point the camera orbits, which a
   * flight is measured from, and the limits a landing is held inside. The test renderer mounts no
   * controls of its own
   */
  const fakeControls = () => ({
    target: new Vector3(),
    minPolarAngle: 0,
    maxPolarAngle: Math.PI / 2.05,
    minDistance: 0,
    maxDistance: Number.POSITIVE_INFINITY,
  })

  /**
   * The hook over a plot with one bed, with the camera and the picture's shape read each frame.
   * No rows unless a plot is given, so nothing stands between the camera and the bed
   */
  const bedScene = async (given?: GardenPlot) => {
    const bed =
      given?.beds[0] ?? makeBed(1, { footprint: polygonOf(rectangleRing(vec2(10, 4), 4, 2)) })
    const plot: GardenPlot = given ?? { ...makePlot(), arrays: [], beds: [bed] }
    useAppStore.setState({ plot })
    const seen: {
      position: Triple | null
      view: View
      tour: GuidedTour | null
      camera: Camera | null
      set: RootState['set'] | null
    } = { position: null, view: { aspect: 1, fovDeg: 45 }, tour: null, camera: null, set: null }
    const Harness = (): null => {
      seen.tour = useGuidedTour()
      const { camera, size, set } = useThree()
      seen.camera = camera
      seen.set = set
      useFrame(() => {
        seen.view = { aspect: size.width / size.height, fovDeg: (camera as PerspectiveCamera).fov }
        seen.position = [camera.position.x, camera.position.y, camera.position.z]
      })
      return null
    }
    const renderer = await ReactThreeTestRenderer.create(<Harness />)
    await ReactThreeTestRenderer.act(async () => {
      seen.set?.({ controls: fakeControls() as unknown as RootState['controls'] })
    })
    // the first frame places the camera on the whole plot
    await renderer.advanceFrames(1, 0.1)
    const whole = framingForSubject(plot, 'plot', seen.view) as Framing
    expect(seen.position).toEqual(whole.position)
    return { bed, plot, seen, renderer, whole }
  }

  const expectAt = (position: Triple | null, expected: Triple): void => {
    for (const axis of [0, 1, 2]) {
      expect(position?.[axis]).toBeCloseTo(expected[axis] as number, 6)
    }
  }

  /**
   * The game's page points the camera at the bed it chose, and the camera eases there over the
   * flight's length rather than jumping, then eases back out when the page points it at the plot
   * again. The legs keep the angle the camera looks from, which here is the plot framing's own, so
   * the bed is framed at that angle, and so is the whole plot on the way back. The ends are
   * framings, so handing the camera back to the visitor can't snap
   */
  it('flies to the bed the page points it at, and back out to the whole plot', async () => {
    const { bed, plot, seen, renderer, whole } = await bedScene()
    const standing = poseOf(whole.position, whole.target)
    const close = framingForBed(plot, bed.id, seen.view, standing)?.position as Triple

    await ReactThreeTestRenderer.act(async () => {
      useCameraSubject.getState().set({ kind: 'bed', id: bed.id })
    })
    // a tenth of a second in, the camera has left the plot's pose and hasn't reached the bed's
    await renderer.advanceFrames(1, 0.1)
    expect(seen.position).not.toEqual(whole.position)
    expect(seen.position).not.toEqual(close)
    // and a second in, it stands where the bed's framing from that side says
    await renderer.advanceFrames(10, 0.1)
    expectAt(seen.position, close)

    await ReactThreeTestRenderer.act(async () => {
      useCameraSubject.getState().set({ kind: 'plot' })
    })
    await renderer.advanceFrames(12, 0.1)
    const back = framingForSubject(plot, 'plot', seen.view, standing) as Framing
    expectAt(seen.position, back.position)
    expect(poseOf(back.position, back.target).phi).toBeCloseTo(standing.phi, 9)
    await renderer.unmount()
  })

  /**
   * A player who has turned the garden to look at it from their own side keeps that side: the key
   * that chooses a bed closes the camera in on the bed from where it already looks, and the
   * morning that puts the bed down draws it back out the same way, with nothing swung back to the
   * framing's own side
   */
  it('keeps the side and the height a hand turned the camera to, and only closes in', async () => {
    const { bed, plot, seen, renderer, whole } = await bedScene()
    const standing = poseOf(whole.position, whole.target)
    // a quarter turn round the garden, and lower
    const turned: OrbitPose = {
      ...standing,
      theta: standing.theta + Math.PI / 2,
      phi: Math.PI / 2.5,
    }
    await ReactThreeTestRenderer.act(async () => {
      seen.tour?.onControlsStart()
      seen.camera?.position.set(...positionOf(turned))
      seen.camera?.lookAt(...turned.target)
    })
    // the grab leaves the camera where the hand put it
    await renderer.advanceFrames(1, 0.1)
    expectAt(seen.position, positionOf(turned))

    await ReactThreeTestRenderer.act(async () => {
      useCameraSubject.getState().set({ kind: 'bed', id: bed.id })
    })
    await renderer.advanceFrames(12, 0.1)
    const close = framingForBed(plot, bed.id, seen.view, turned) as Framing
    const landed = poseOf(seen.position as Triple, close.target)
    expect(shortArc(landed.theta, turned.theta)).toBeCloseTo(0, 6)
    expect(landed.phi).toBeCloseTo(turned.phi, 6)
    expect(landed.radiusM).toBeLessThan(turned.radiusM)
    expectAt(seen.position, close.position)

    await ReactThreeTestRenderer.act(async () => {
      useCameraSubject.getState().set({ kind: 'plot' })
    })
    await renderer.advanceFrames(12, 0.1)
    const out = framingForSubject(plot, 'plot', seen.view, turned) as Framing
    const back = poseOf(seen.position as Triple, out.target)
    expect(shortArc(back.theta, turned.theta)).toBeCloseTo(0, 6)
    expect(back.phi).toBeCloseTo(turned.phi, 6)
    expect(seen.position).not.toEqual(whole.position)
    await renderer.unmount()
  })

  /**
   * A bed behind the panel row is hidden from across it: the leg to it lands at the nearest angle
   * from which the row doesn't stand between the camera and the bed, over the row or round its
   * end, and not at the angle the hand left
   */
  it('lands where the panels do not hide the bed, when they would from the camera own angle', async () => {
    // the default row runs east to west through the origin, and the bed lies 4 m north of it
    const array = makeArray(1)
    const behind = makeBed(1, { footprint: polygonOf(rectangleRing(vec2(0, 4), 2, 2)) })
    const { bed, plot, seen, renderer, whole } = await bedScene({
      ...plotWith(array),
      beds: [behind],
    })
    // from the south, 30° over the horizon
    const standing = poseOf(whole.position, whole.target)
    const across: OrbitPose = { ...standing, theta: 0, phi: (60 * Math.PI) / 180 }
    await ReactThreeTestRenderer.act(async () => {
      seen.tour?.onControlsStart()
      seen.camera?.position.set(...positionOf(across))
      seen.camera?.lookAt(...across.target)
    })
    await renderer.advanceFrames(1, 0.1)
    // the default row is fixed, so neither the sun nor the latitude moves its collectors
    const { collectors } = arrayLayout(array, 45, 180, 0)
    const corners = behind.footprint.exterior.map((point): Triple => [point.xM, 0, -point.yM])
    // from there the row hides the bed
    const blocked = framingForBed(plot, bed.id, seen.view, across) as Framing
    expect(viewBlocked(collectors, blocked.position, blocked.target, corners)).toBe(true)

    await ReactThreeTestRenderer.act(async () => {
      useCameraSubject.getState().set({ kind: 'bed', id: bed.id })
    })
    await renderer.advanceFrames(12, 0.1)
    const landed = poseOf(seen.position as Triple, blocked.target)
    expect(landed.target).toEqual(blocked.target)
    expect(viewBlocked(collectors, seen.position as Triple, blocked.target, corners)).toBe(false)
    const moved = shortArc(landed.theta, across.theta) !== 0 || landed.phi !== across.phi
    expect(moved).toBe(true)

    // the way back out is at the player's own angle, not the one the row forced
    await ReactThreeTestRenderer.act(async () => {
      useCameraSubject.getState().set({ kind: 'plot' })
    })
    await renderer.advanceFrames(12, 0.1)
    const out = framingForSubject(plot, 'plot', seen.view, across) as Framing
    const back = poseOf(seen.position as Triple, out.target)
    expect(shortArc(back.theta, across.theta)).toBeCloseTo(0, 6)
    expect(back.phi).toBeCloseTo(across.phi, 6)
    await renderer.unmount()
  })

  /**
   * The orbit turned about y and nothing else, which is the motion of a model on a plinth. Both
   * halves are pinned here because each one alone passes for the wrong reason: a bob with no turn
   * and a turn with no bob would each satisfy "the camera moved", and the elevation in particular
   * would go unnoticed if it stopped, since the azimuth would still be carrying the shot
   */
  it('turns and rises', async () => {
    const plot = plotWith(arrayFixture())
    useAppStore.setState({ plot, example: 'showing' })

    const seenPositions: Triple[] = []
    const Harness = makeHarness((position) => {
      seenPositions.push(position)
    })
    const renderer = await ReactThreeTestRenderer.create(<Harness />)
    // the first frame is the teleport, and the rise is measured from the pose it lands on
    await renderer.advanceFrames(1, 0.1)
    const target = framingFor(plot)?.target as Triple
    // a quarter of the rise period, where the sine is at its peak and the elevation has moved most
    await renderer.advanceFrames(65, 0.1)

    const start = poseOf(seenPositions[0] as Triple, target)
    const end = poseOf(seenPositions[seenPositions.length - 1] as Triple, target)
    const inDegrees = (radians: number): number => (radians * 180) / Math.PI

    // the azimuth carries on as it always did, at the rate the constant names
    expect(inDegrees(Math.abs(shortArc(start.theta, end.theta)))).toBeCloseTo(
      TOUR_DEGREES_PER_SECOND * 6.5,
      0,
    )
    // and the elevation has left where it started
    expect(inDegrees(Math.abs(end.phi - start.phi))).toBeGreaterThan(3)
    // without pulling the camera in or pushing it out: an orbit changes where it looks from, and
    // a radius that drifts is the pose being accumulated, when it should be stated directly
    expect(end.radiusM).toBeCloseTo(start.radiusM, 6)
    await renderer.unmount()
  })
})
