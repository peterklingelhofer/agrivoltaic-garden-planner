import ReactThreeTestRenderer from '@react-three/test-renderer'
import { beforeEach, describe, expect, it } from 'bun:test'
import { Ray, Vector3 } from 'three'
import type { Mesh, Object3D } from 'three'
import { takeCardScroll } from '../state/card-scroll'
import { makeBed, makePlot } from '../state/defaults'
import { polygonOf, rectangleRing, vec2 } from '../state/geom'
import { resetAppStore, useAppStore } from '../state/store'
import type { Obstruction } from '../types/garden'
import { obstructionId } from '../types/ids'
import { meters } from '../types/units'
import { HouseMesh } from './HouseMesh'
import { occluderHeightM } from './sceneMath'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

beforeEach(() => resetAppStore())

const named = (root: { instance: Object3D }, name: string): Object3D | null =>
  root.instance.getObjectByName(name) ?? null

const namedAll = (root: { instance: Object3D }, prefix: string): Object3D[] => {
  const hits: Object3D[] = []
  root.instance.traverse((object) => {
    if (object.name.startsWith(prefix)) hits.push(object)
  })
  return hits
}

const houseFixture = (heightM = 6): Obstruction => ({
  id: obstructionId('house-1'),
  kind: 'house',
  label: 'House 1',
  footprint: polygonOf(rectangleRing(vec2(0, 0), 10, 8)),
  heightM: meters(heightM),
})

/** A pointer event over (x, z), its ray falling straight down on the ground there */
const press = (x: number, z: number): Record<string, unknown> => ({
  ray: new Ray(new Vector3(x, 10, z), new Vector3(0, -1, 0)),
  pointerId: 1,
  target: { setPointerCapture: () => {}, releasePointerCapture: () => {} },
  stopPropagation: () => {},
})

describe('HouseMesh', () => {
  it('draws the same box the bake shades with, and casts and receives its shadow', async () => {
    const house = houseFixture(6)
    useAppStore.getState().upsertObstruction(house)
    const renderer = await ReactThreeTestRenderer.create(
      <HouseMesh obstructionId={house.id} selected={false} />,
    )
    const solid = named(renderer.scene, `house-${house.id}-solid`) as unknown as Mesh
    expect(solid).not.toBeNull()
    expect(solid.castShadow).toBe(true)
    expect(solid.receiveShadow).toBe(true)
    solid.geometry.computeBoundingBox()
    const box = solid.geometry.boundingBox
    expect((box?.max.z ?? 0) - (box?.min.z ?? 0)).toBeCloseTo(6, 6)
    await renderer.unmount()
  })

  /**
   * A drag across the ground in Move mode carries the house with it and writes the footprint
   * once on release. The same gesture in Select mode is the camera's and moves nothing, exactly
   * the case pinned for a bed in `scene.test.tsx`
   */
  it('moves the footprint by the ground the pointer crosses, in Move mode only', async () => {
    const house = houseFixture(6)
    useAppStore.getState().upsertObstruction(house)
    const dragFrom = async (mode: 'select' | 'move'): Promise<Obstruction | undefined> => {
      useAppStore.getState().setMode(mode)
      const renderer = await ReactThreeTestRenderer.create(
        <HouseMesh obstructionId={house.id} selected={false} />,
      )
      const group = renderer.scene.findByProps({ name: `house-${house.id}` })
      await renderer.fireEvent(group, 'pointerDown', press(1, 1))
      await renderer.fireEvent(group, 'pointerMove', press(3, -1))
      await renderer.fireEvent(group, 'pointerUp', press(3, -1))
      await renderer.unmount()
      return useAppStore.getState().plot?.obstructions.find((entry) => entry.id === house.id)
    }
    const looked = await dragFrom('select')
    expect(looked?.footprint.exterior[0]).toEqual(house.footprint.exterior[0])
    const moved = await dragFrom('move')
    // 2 m east and 2 m north: scene z runs south, so a -2 in z is +2 in plot y
    expect(moved?.footprint.exterior[0]?.xM).toBeCloseTo(
      (house.footprint.exterior[0]?.xM ?? 0) + 2,
      6,
    )
    expect(moved?.footprint.exterior[0]?.yM).toBeCloseTo(
      (house.footprint.exterior[0]?.yM ?? 0) + 2,
      6,
    )
    expect(useAppStore.getState().dragging).toBe(false)
  })

  /**
   * A camera below the eaves looks up at a wall, and that ray never meets the ground. A drag has
   * nothing to measure from there, so the press is left alone
   */
  it('selects nothing and starts no move when the press ray never meets the ground', async () => {
    const house = houseFixture(6)
    useAppStore.getState().upsertObstruction(house)
    useAppStore.getState().setMode('move')
    const renderer = await ReactThreeTestRenderer.create(
      <HouseMesh obstructionId={house.id} selected={false} />,
    )
    const group = renderer.scene.findByProps({ name: `house-${house.id}` })
    // from 2 m up, 4 m south of the wall, to a point 5 m up it
    const upward = new Ray(new Vector3(0, 2, 8), new Vector3(0, 0.6, -0.8))
    await renderer.fireEvent(group, 'pointerDown', { ...press(0, 4), ray: upward })
    expect(useAppStore.getState().selectedObstructionId).toBeNull()
    expect(useAppStore.getState().dragging).toBe(false)
    await renderer.fireEvent(group, 'pointerMove', press(3, -1))
    await renderer.fireEvent(group, 'pointerUp', press(3, -1))
    expect(useAppStore.getState().plot?.obstructions[0]?.footprint).toEqual(house.footprint)
    await renderer.unmount()
  })

  /**
   * A click on the house selects it, opens the ground step, where its card is, the way a click on
   * a plant opens the plants step, and asks for the card to scroll into view. A press a corner
   * handle owns is the handle's, and does none of the three
   */
  it('selects the house and opens the ground step when it is clicked', async () => {
    const house = houseFixture(6)
    useAppStore.getState().upsertObstruction(house)
    useAppStore.getState().setSidebarStep('plants')
    const renderer = await ReactThreeTestRenderer.create(
      <HouseMesh obstructionId={house.id} selected={false} />,
    )
    await renderer.fireEvent(
      renderer.scene.findByProps({ name: `house-${house.id}-solid` }),
      'click',
    )
    expect(useAppStore.getState().selectedObstructionId).toBe(house.id)
    expect(useAppStore.getState().sidebarStep).toBe('ground')
    expect(takeCardScroll(house.id)).toBe(true)
    await renderer.unmount()
  })

  it('leaves the selection and the step alone while a corner handle is being dragged', async () => {
    const house = houseFixture(6)
    useAppStore.getState().upsertObstruction(house)
    useAppStore.getState().setSidebarStep('plants')
    useAppStore.getState().setDragging(true)
    const renderer = await ReactThreeTestRenderer.create(
      <HouseMesh obstructionId={house.id} selected={false} />,
    )
    await renderer.fireEvent(
      renderer.scene.findByProps({ name: `house-${house.id}-solid` }),
      'click',
    )
    expect(useAppStore.getState().selectedObstructionId).toBeNull()
    expect(useAppStore.getState().sidebarStep).toBe('plants')
    expect(takeCardScroll(house.id)).toBe(false)
    await renderer.unmount()
  })

  it('shows a corner handle per vertex in Move mode, and none while looking', async () => {
    const house = houseFixture(6)
    useAppStore.getState().upsertObstruction(house)
    useAppStore.getState().setMode('move')
    const renderer = await ReactThreeTestRenderer.create(
      <HouseMesh obstructionId={house.id} selected={false} />,
    )
    expect(namedAll(renderer.scene, 'vertex-handle-').length).toBe(4)
    await renderer.unmount()

    useAppStore.getState().setMode('select')
    const looking = await ReactThreeTestRenderer.create(
      <HouseMesh obstructionId={house.id} selected={false} />,
    )
    expect(namedAll(looking.scene, 'vertex-handle-').length).toBe(0)
    await looking.unmount()
  })

  /**
   * The arrows and Delete act on the selection, so a press on a corner handle has to take it from
   * whatever was pressed before, as a press on the house's body does. The sidebar stays put
   */
  it('selects the house when one of its corner handles is pressed', async () => {
    const house = houseFixture(6)
    useAppStore.getState().upsertObstruction(house)
    const bed = makeBed(1)
    useAppStore.getState().upsertBed(bed)
    useAppStore.getState().setMode('move')
    useAppStore.getState().selectBed(bed.id)
    useAppStore.getState().setSidebarStep('plants')
    const renderer = await ReactThreeTestRenderer.create(
      <HouseMesh obstructionId={house.id} selected={false} />,
    )
    await renderer.fireEvent(
      renderer.scene.findByProps({ name: 'vertex-handle-0' }),
      'pointerDown',
      // over the southwest corner, where the first handle stands
      press(-5, 4),
    )
    expect(useAppStore.getState().selectedObstructionId).toBe(house.id)
    expect(useAppStore.getState().selectedBedId).toBeNull()
    expect(useAppStore.getState().sidebarStep).toBe('plants')
    await renderer.unmount()
  })
})

describe('occluderHeightM', () => {
  it('reads a drawn house as tall as its own eaves', () => {
    const plot = { ...makePlot(), arrays: [], obstructions: [houseFixture(8)] }
    expect(occluderHeightM(plot)).toBe(8)
  })
})
