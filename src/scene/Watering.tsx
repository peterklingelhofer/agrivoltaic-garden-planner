import { useFrame } from '@react-three/fiber'
import { useEffect, useMemo, useRef, type ReactElement } from 'react'
import { BufferAttribute, BufferGeometry, type Points } from 'three'
import { extentOf } from '../state/geom'
import { useSceneEffects, WATERING_S, type Watering as Given } from '../state/scene-effects'
import { scenePlot, useAppStore } from '../state/store'
import type { Bed } from '../types/garden'
import { advanceDrops, rainDrops } from './sceneMath'

/** A can's height over the bed, where the drops start */
const CEILING_M = 2.2
/** Slower than rain: water from a can falls from close */
const FALL_M_PER_S = 3.5
/** Drops over one bed: thick enough to read as water from a can, over a bed a few meters wide */
const DROPS = 220

/**
 * The water a bed was just given, in the game: drops falling over the bed for a moment, from a
 * can's height, the way the hour's rain falls over the whole plot. Nothing while no bed was
 * watered, which is always in the planner
 */
export const Watering = (): ReactElement | null => {
  const watering = useSceneEffects((s) => s.watering)
  const plot = useAppStore(scenePlot)
  if (watering.length === 0) return null
  return (
    <>
      {watering.map((given) => {
        const bed = plot?.beds.find((each) => each.id === given.bedId)
        return bed === undefined ? null : <Shower key={given.id} given={given} bed={bed} />
      })}
    </>
  )
}

const Shower = ({ given, bed }: { readonly given: Given; readonly bed: Bed }): ReactElement => {
  const ref = useRef<Points | null>(null)
  const finish = useSceneEffects((s) => s.finish)
  const geometry = useMemo(() => {
    const made = new BufferGeometry()
    const drops = rainDrops(DROPS, extentOf([bed.footprint.exterior]), CEILING_M)
    made.setAttribute('position', new BufferAttribute(drops, 3))
    return made
  }, [bed])
  useEffect(() => () => geometry.dispose(), [geometry])

  // every frame of the shower asks for the next, since on the demand frameloop nothing else may
  useFrame((state, delta) => {
    const points = ref.current
    if (!points) return
    if ((performance.now() - given.startedAt) / 1000 >= WATERING_S) {
      finish(given.id)
      return
    }
    const attribute = points.geometry.getAttribute('position') as BufferAttribute
    advanceDrops(attribute.array as Float32Array, FALL_M_PER_S * Math.min(delta, 0.1), CEILING_M)
    attribute.needsUpdate = true
    state.invalidate()
  })

  return (
    <points ref={ref} name={`watering-${bed.id}`} geometry={geometry}>
      {/* left out of the tone mapping, which turned a light blue over the shaded ground to gray */}
      <pointsMaterial
        color={0xe4f2ff}
        size={0.12}
        sizeAttenuation
        transparent
        opacity={0.95}
        depthWrite={false}
        toneMapped={false}
      />
    </points>
  )
}
