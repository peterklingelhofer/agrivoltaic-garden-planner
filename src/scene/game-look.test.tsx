import ReactThreeTestRenderer from '@react-three/test-renderer'
import { beforeEach, describe, expect, it } from 'bun:test'
import { Matrix4, Vector3 } from 'three'
import type { InstancedMesh, Mesh, MeshPhysicalMaterial, Object3D } from 'three'
import { type BedLook, useBedLook } from '../state/bed-look'
import { makeBed } from '../state/defaults'
import { polygonOf, rectangleRing, vec2 } from '../state/geom'
import { PLANTING_S, useSceneEffects } from '../state/scene-effects'
import { resetAppStore, useAppStore } from '../state/store'
import type { Bed } from '../types/garden'
import { bedId, cropId, plantingId } from '../types/ids'
import { type DayOfYear, epochMillis } from '../types/units'
import { BedMesh } from './BedMesh'
import { PlantInstances } from './PlantInstances'
import { WETTED_SHARE } from './sceneMath'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const named = (root: { instance: Object3D }, name: string): Object3D | null =>
  root.instance.getObjectByName(name) ?? null

const BED = bedId('bed-game')
const PLANTING = plantingId('bed-game:lettuce:100')
/** Day of year 165, inside the planting's window */
const IN_SEASON = epochMillis(Date.UTC(2024, 5, 14, 16, 0, 0))
const PLAIN: BedLook = { wet: false, thirsty: false, ripe: false }

const plantedBed = (): Bed =>
  makeBed(1, {
    id: BED,
    footprint: polygonOf(rectangleRing(vec2(2, 1), 3, 1.2)),
    plantings: [
      {
        id: PLANTING,
        bedId: BED,
        cropId: cropId('lactuca-sativa'),
        cultivarId: null,
        role: 'target-crop',
        tier: 'herb-ground',
        sowDay: 100 as DayOfYear,
        harvestStartDay: 150 as DayOfYear,
        harvestEndDay: 180 as DayOfYear,
        plantCount: 12,
      },
    ],
  })

beforeEach(() => {
  resetAppStore()
  useBedLook.getState().clear()
  useSceneEffects.setState({ watering: [], sowings: [], harvests: [] })
  useAppStore.getState().upsertBed(plantedBed())
  useAppStore.getState().setTime(IN_SEASON)
})

/** The soil's color, as the material holds it, under the look the store has for the bed */
const soilUnder = async (look: BedLook | null): Promise<readonly number[]> => {
  if (look === null) useBedLook.getState().clear()
  else useBedLook.getState().set({ [BED]: look })
  const renderer = await ReactThreeTestRenderer.create(<BedMesh bedId={BED} selected={false} />)
  const soil = named(renderer.scene, `bed-${BED}-soil`) as unknown as Mesh
  const { r, g, b } = (soil.material as MeshPhysicalMaterial).color
  await renderer.unmount()
  return [r, g, b]
}

describe("the game's look of a bed on the scene", () => {
  it('reads a looked-at bed as dry soil, darkens it wet and pales it thirsty', async () => {
    // the planner's own tint carries the irrigation method's wetness; a game bed's look says
    // whether the soil is wet this morning, so under a look the soil starts dry and lighter
    const own = await soilUnder(null)
    const plain = await soilUnder(PLAIN)
    const [r, g, b] = plain
    expect(r ?? 0).toBeGreaterThan(own[0] ?? 0)
    const wet = await soilUnder({ ...PLAIN, wet: true })
    expect(wet[0]).toBeCloseTo((r ?? 0) * WETTED_SHARE, 6)
    expect(wet[2]).toBeCloseTo((b ?? 0) * WETTED_SHARE, 6)
    const thirsty = await soilUnder({ ...PLAIN, thirsty: true })
    expect(thirsty[0]).toBeGreaterThan(r ?? 0)
    expect(thirsty[1]).toBeGreaterThan(g ?? 0)
  })

  it('floats a marker over a ripe crop, above its tallest plant, and none over another', async () => {
    const bare = await ReactThreeTestRenderer.create(<PlantInstances bedId={BED} atYear={1} />)
    expect(named(bare.scene, `ripe-${BED}`)).toBeNull()
    await bare.unmount()

    useBedLook.getState().set({ [BED]: { ...PLAIN, ripe: true } })
    const renderer = await ReactThreeTestRenderer.create(<PlantInstances bedId={BED} atYear={1} />)
    const marker = named(renderer.scene, `ripe-${BED}`)
    const plants = named(renderer.scene, `plants-${BED}-sphere`) as InstancedMesh | null
    expect(marker).not.toBeNull()
    expect(plants).not.toBeNull()
    const matrix = new Matrix4()
    let top = 0
    for (let index = 0; index < (plants?.count ?? 0); index += 1) {
      plants?.getMatrixAt(index, matrix)
      top = Math.max(top, new Vector3().setFromMatrixScale(matrix).y)
    }
    const bed = plantedBed()
    expect(marker?.position.y).toBeGreaterThan(bed.raisedHeightM + top)
    // a quarter of the 3 m bed east of its middle at 2 m, clear of the label, 1 m north, the
    // scene's z running south
    expect(marker?.position.x).toBeCloseTo(2.75, 6)
    expect(marker?.position.z).toBeCloseTo(-1, 6)
    await renderer.unmount()
  })
})

describe('a planting growing in on the scene', () => {
  /** How wide plant `index` of the planting is drawn, on the first frame or after `frames` */
  const widthOf = async (index: number, frames = 0): Promise<number> => {
    const renderer = await ReactThreeTestRenderer.create(<PlantInstances bedId={BED} atYear={1} />)
    // a frame can end the moment, a store write, so React re-renders the plants inside `act`
    if (frames > 0)
      await ReactThreeTestRenderer.act(async () => {
        await renderer.advanceFrames(frames, 0.016)
      })
    const plants = named(renderer.scene, `plants-${BED}-sphere`) as InstancedMesh | null
    const matrix = new Matrix4()
    plants?.getMatrixAt(index, matrix)
    await renderer.unmount()
    return new Vector3().setFromMatrixScale(matrix).x
  }

  it('draws its last plant at nothing as it begins, and every plant whole once it has grown', async () => {
    const whole = await widthOf(11)
    expect(whole).toBeGreaterThan(0)
    // sown just now: the last plant's turn comes late in the moment
    useSceneEffects.getState().plant(BED, PLANTING)
    expect(await widthOf(11)).toBe(0)
    // sown longer ago than the moment lasts: the frame takes it down, and the plants stand whole
    useSceneEffects.setState({ sowings: [] })
    useSceneEffects.getState().plant(BED, PLANTING, performance.now() - 2000 * PLANTING_S)
    expect(await widthOf(11, 2)).toBeCloseTo(whole, 9)
    expect(useSceneEffects.getState().sowings).toHaveLength(0)
  })
})
