import { useThree, type ThreeEvent } from '@react-three/fiber'
import { useCallback, useEffect, useRef } from 'react'
import type { Object3D } from 'three'
import { movedCorner, translateRing } from '../state/geom'
import { useAppStore } from '../state/store'
import type { Vec2M } from '../types/geo'
import type { ObstructionKind } from '../types/garden'
import type { ArrayId, BedId, ObstructionId } from '../types/ids'
import { rayGroundHit } from './sceneMath'

export interface GroundDragHandlers {
  onPointerDown(event: ThreeEvent<PointerEvent>): void
  onPointerMove(event: ThreeEvent<PointerEvent>): void
  onPointerUp(event: ThreeEvent<PointerEvent>): void
}

/**
 * Dragging a thing across the ground in Move mode.
 *
 * In Move mode the camera holds still (`OrbitControls` keeps only its zoom) and a press on a bed, a
 * row of panels or a plot corner moves that thing, by the ground the pointer crosses. Outside Move
 * mode none of these handlers do anything, and a drag orbits the camera.
 *
 * The objects named are moved in place while the pointer is down and the store is written once
 * on release, the way the gizmo committed: a store write per pointer move re-renders the sidebar
 * per move. `dragging` is raised for the duration so the ground under the pointer doesn't read
 * the press as a request to clear the selection, and the plants group is named alongside its bed
 * so the foliage travels with the soil, with nothing to catch up on release.
 *
 * `onPressed` selects what was picked up, so the arrows move the thing last pressed. The click
 * that follows can't be counted on for that: a browser delivers it before the scene has rendered
 * the release, and a click handler that still reads `dragging` true turns it away
 */
export const useGroundDrag = (
  enabled: boolean,
  names: readonly string[],
  onMoved: (dxM: number, dzM: number) => void,
  onPressed: () => void,
): GroundDragHandlers => {
  const scene = useThree((s) => s.scene)
  const invalidate = useThree((s) => s.invalidate)
  const setDragging = useAppStore((s) => s.setDragging)
  const start = useRef<readonly [number, number] | null>(null)
  const moving = useRef<Object3D[]>([])

  const onPointerDown = useCallback(
    (event: ThreeEvent<PointerEvent>) => {
      if (!enabled) return
      const hit = rayGroundHit(event.ray)
      if (hit === null) return
      event.stopPropagation()
      start.current = hit
      moving.current = names.flatMap((name) => {
        const found = scene.getObjectByName(name)
        return found === undefined ? [] : [found]
      })
      onPressed()
      // the pointer stays with this object until release, wherever it goes on screen
      const target = event.target as { setPointerCapture?(pointerId: number): void }
      target.setPointerCapture?.(event.pointerId)
      setDragging(true)
    },
    [enabled, names, scene, setDragging, onPressed],
  )

  const onPointerMove = useCallback(
    (event: ThreeEvent<PointerEvent>) => {
      const from = start.current
      if (from === null) return
      const hit = rayGroundHit(event.ray)
      if (hit === null) return
      event.stopPropagation()
      for (const object of moving.current)
        object.position.set(hit[0] - from[0], 0, hit[1] - from[1])
      invalidate()
    },
    [invalidate],
  )

  const onPointerUp = useCallback(
    (event: ThreeEvent<PointerEvent>) => {
      if (start.current === null) return
      event.stopPropagation()
      const target = event.target as { releasePointerCapture?(pointerId: number): void }
      target.releasePointerCapture?.(event.pointerId)
      const first = moving.current[0]
      const dxM = first?.position.x ?? 0
      const dzM = first?.position.z ?? 0
      for (const object of moving.current) object.position.set(0, 0, 0)
      start.current = null
      moving.current = []
      setDragging(false)
      if (Math.abs(dxM) + Math.abs(dzM) > 1e-6) onMoved(dxM, dzM)
    },
    [onMoved, setDragging],
  )

  return { onPointerDown, onPointerMove, onPointerUp }
}

/**
 * A bed moved east and north by plot meters, written back as one footprint. The one write a
 * drag and an arrow key both end in, so the two can never disagree about what a move is.
 *
 * It starts from the garden's own bed, as each move below starts from the garden's own thing. The
 * scene can be drawing a suggested layout, whose beds carry the same ids, and a bed read off
 * `scenePlot` would then be written over the grower's, plants and all
 */
export const moveBed = (bedId: BedId, dxM: number, dyM: number): void => {
  const state = useAppStore.getState()
  const bed = state.plot?.beds.find((entry) => entry.id === bedId)
  if (bed === undefined) return
  state.upsertBed({
    ...bed,
    footprint: {
      exterior: translateRing(bed.footprint.exterior, dxM, dyM),
      holes: bed.footprint.holes.map((hole) => translateRing(hole, dxM, dyM)),
    },
  })
}

/** A whole array of rows, moved by its origin */
export const moveArray = (arrayId: ArrayId, dxM: number, dyM: number): void => {
  const state = useAppStore.getState()
  const array = state.plot?.arrays.find((entry) => entry.id === arrayId)
  if (array === undefined) return
  const origin = translateRing([array.geometry.originM], dxM, dyM)[0] ?? array.geometry.originM
  state.upsertArray({ ...array, geometry: { ...array.geometry, originM: origin } })
}

/** An obstruction moved east and north by plot meters, written back as one footprint */
export const moveObstruction = (id: ObstructionId, dxM: number, dyM: number): void => {
  const state = useAppStore.getState()
  const house = state.plot?.obstructions.find((entry) => entry.id === id)
  if (house === undefined) return
  state.upsertObstruction({
    ...house,
    footprint: {
      exterior: translateRing(house.footprint.exterior, dxM, dyM),
      holes: house.footprint.holes.map((hole) => translateRing(hole, dxM, dyM)),
    },
  })
}

/** One corner of an obstruction dragged: the rectangle stays a rectangle, as a plot corner does */
export const moveObstructionCorner = (id: ObstructionId, index: number, to: Vec2M): void => {
  const state = useAppStore.getState()
  const house = state.plot?.obstructions.find((entry) => entry.id === id)
  if (house === undefined) return
  state.upsertObstruction({
    ...house,
    footprint: { ...house.footprint, exterior: movedCorner(house.footprint.exterior, index, to) },
  })
}

/** A bed and its plants, moved together */
export const useBedDrag = (bedId: BedId): GroundDragHandlers => {
  const enabled = useAppStore((s) => s.mode === 'move')
  // scene z runs south, plot y runs north
  const onMoved = useCallback((dxM: number, dzM: number) => moveBed(bedId, dxM, -dzM), [bedId])
  const onPressed = useCallback(() => useAppStore.getState().selectBed(bedId), [bedId])
  const names = [`bed-${bedId as string}`, `plants-${bedId as string}`]
  return useGroundDrag(enabled, names, onMoved, onPressed)
}

export const useArrayDrag = (arrayId: ArrayId): GroundDragHandlers => {
  const enabled = useAppStore((s) => s.mode === 'move')
  const onMoved = useCallback(
    (dxM: number, dzM: number) => moveArray(arrayId, dxM, -dzM),
    [arrayId],
  )
  const onPressed = useCallback(() => useAppStore.getState().selectArray(arrayId), [arrayId])
  return useGroundDrag(enabled, [`array-${arrayId as string}`], onMoved, onPressed)
}

/** A house or a tree, moved by the ground the pointer crosses, the same way a bed or a row of
 *  panels is. `kind` picks the object name the drag looks for, `house-<id>` or `tree-<id>` */
export const useObstructionDrag = (
  id: ObstructionId,
  kind: ObstructionKind,
): GroundDragHandlers => {
  const enabled = useAppStore((s) => s.mode === 'move')
  // scene z runs south, plot y runs north
  const onMoved = useCallback((dxM: number, dzM: number) => moveObstruction(id, dxM, -dzM), [id])
  const onPressed = useCallback(() => useAppStore.getState().selectObstruction(id), [id])
  return useGroundDrag(enabled, [`${kind}-${id as string}`], onMoved, onPressed)
}

/** How far one arrow press moves the selected thing, in meters, without and with Shift */
export const NUDGE_M = 0.1
export const SHIFT_NUDGE_M = 1

/** East and north per press of each arrow */
const ARROWS: Readonly<Record<string, readonly [number, number]>> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, 1],
  ArrowDown: [0, -1],
}

/**
 * The parts of the page an arrow belongs to while the focus is in them. In a field it steps a
 * number. The layout tabs, the place list and the step headers walk by two of the four, and the
 * other two are theirs as well, or a press on the wrong axis would move the bed under somebody
 * walking the tabs. A bed's crop list has no arrow keys of its own and keeps all four too, since
 * nobody with the focus in a list expects an arrow to move a bed. The assistant's transcript
 * scrolls by them when it's long, with the focus on it or on anything inside it
 */
const ARROW_OWNERS =
  'input, textarea, select, [role="tab"], [role="option"], .step-button, .agent-log'

/**
 * Move mode from the keyboard: the arrows carry the selected bed, row of panels, house or tree, so
 * moving is open to a switch, a screen reader or anyone whose mouse hand isn't steady, and the
 * drag above stops being the only way. Gated on the mode the way `SceneHint` gates Enter and
 * Escape, and listening on `window` for the same reason: the canvas can't hold focus after a click
 * on a sidebar field. A press on one of `ARROW_OWNERS` is that control's, and so is a press
 * somebody already claimed
 */
export const useNudgeKeys = (): void => {
  const enabled = useAppStore((s) => s.mode === 'move')
  useEffect(() => {
    if (!enabled) return undefined
    const onKey = (event: KeyboardEvent): void => {
      if (event.defaultPrevented) return
      // with one of these held the arrow is the browser's or the system's: Alt or Command with
      // Left goes back a page
      if (event.altKey || event.ctrlKey || event.metaKey) return
      const arrow = ARROWS[event.key]
      if (arrow === undefined) return
      const target = event.target
      if (target instanceof HTMLElement && target.closest(ARROW_OWNERS) !== null) return
      const { selectedBedId, selectedArrayId, selectedObstructionId } = useAppStore.getState()
      if (selectedBedId === null && selectedArrayId === null && selectedObstructionId === null)
        return
      event.preventDefault()
      const step = event.shiftKey ? SHIFT_NUDGE_M : NUDGE_M
      if (selectedBedId !== null) moveBed(selectedBedId, arrow[0] * step, arrow[1] * step)
      else if (selectedArrayId !== null)
        moveArray(selectedArrayId, arrow[0] * step, arrow[1] * step)
      else if (selectedObstructionId !== null)
        moveObstruction(selectedObstructionId, arrow[0] * step, arrow[1] * step)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [enabled])
}
