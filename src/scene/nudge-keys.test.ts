import ReactThreeTestRenderer from '@react-three/test-renderer'
import { act, createElement, Fragment, type ReactElement } from 'react'
import { beforeEach, describe, expect, it } from 'bun:test'
import { Ray, Vector3 } from 'three'
import { makeArray, makeBed } from '../state/defaults'
import { polygonAreaM2, polygonOf, rectangleRing, translateRing, vec2 } from '../state/geom'
import { ready } from '../state/slices'
import { getAppState, resetAppStore, scenePlot, useAppStore } from '../state/store'
import { scenarioSetFixture } from '../state/testkit'
import type { Ring2D, Vec2M } from '../types/geo'
import { bedId, cropId, plantingId, type ObstructionId } from '../types/ids'
import type { DayOfYear } from '../types/units'
import { AgentPanel } from '../ui/AgentPanel'
import { Picker } from '../ui/Picker'
import { ScenarioComparison } from '../ui/ScenarioComparison'
import { Sidebar } from '../ui/Sidebar'
import { Stepper } from '../ui/Stepper'
import { mount } from '../ui/testkit'
import { BedMesh } from './BedMesh'
import { HouseMesh } from './HouseMesh'
import { PlantInstances } from './PlantInstances'
import { PvArrayMesh } from './PvArrayMesh'
import { TreeMesh } from './TreeMesh'
import { moveObstructionCorner, NUDGE_M, SHIFT_NUDGE_M, useNudgeKeys } from './useGroundDrag'

/*
  A `.test.ts` beside the scene's `.test.tsx` files on purpose: the scene half of the suite runs
  without a DOM and the DOM half skips `scene/*.test.tsx`, and this hook listens on `window`
*/

const Keys = (): null => {
  useNudgeKeys()
  return null
}

const press = async (
  key: string,
  init: KeyboardEventInit = {},
  target: EventTarget = window,
): Promise<KeyboardEvent> => {
  const event = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init })
  await act(async () => {
    target.dispatchEvent(event)
  })
  return event
}

const corner = (): { readonly xM: number; readonly yM: number } => {
  const point = getAppState().plot?.beds[0]?.footprint.exterior[0]
  if (point === undefined) throw new Error('no bed')
  return point
}

beforeEach(() => {
  resetAppStore()
  getAppState().upsertBed(makeBed(1, { footprint: polygonOf(rectangleRing(vec2(0, 0), 4, 2)) }))
})

describe('moving the selected thing with the arrow keys', () => {
  it('nudges a bed 0.1 m east, west, north and south in Move mode, 1 m with Shift', async () => {
    getAppState().setMode('move')
    getAppState().selectBed(getAppState().plot?.beds[0]?.id ?? null)
    const harness = await mount(createElement(Keys))
    const start = corner()
    await press('ArrowRight')
    expect(corner().xM).toBeCloseTo(start.xM + NUDGE_M, 9)
    await press('ArrowUp')
    expect(corner().yM).toBeCloseTo(start.yM + NUDGE_M, 9)
    await press('ArrowLeft', { shiftKey: true })
    expect(corner().xM).toBeCloseTo(start.xM + NUDGE_M - SHIFT_NUDGE_M, 9)
    await press('ArrowDown', { shiftKey: true })
    expect(corner().yM).toBeCloseTo(start.yM + NUDGE_M - SHIFT_NUDGE_M, 9)
    await harness.unmount()
  })

  it('nudges a selected row of panels by its origin', async () => {
    getAppState().upsertArray(makeArray(1))
    getAppState().setMode('move')
    const arrayId = getAppState().plot?.arrays[0]?.id ?? null
    getAppState().selectArray(arrayId)
    const harness = await mount(createElement(Keys))
    const before = getAppState().plot?.arrays[0]?.geometry.originM
    await press('ArrowUp')
    const after = getAppState().plot?.arrays[0]?.geometry.originM
    expect(after?.yM).toBeCloseTo((before?.yM ?? 0) + NUDGE_M, 9)
    expect(after?.xM).toBeCloseTo(before?.xM ?? 0, 9)
    await harness.unmount()
  })

  it('does nothing outside Move mode, with nothing selected, from inside a field, or on a press already claimed', async () => {
    getAppState().selectBed(getAppState().plot?.beds[0]?.id ?? null)
    const harness = await mount(createElement(Keys))
    const start = corner()
    await press('ArrowRight')
    expect(corner()).toEqual(start)

    await act(async () => {
      getAppState().setMode('move')
      getAppState().selectBed(null)
    })
    await press('ArrowRight')
    expect(corner()).toEqual(start)

    await act(async () => getAppState().selectBed(getAppState().plot?.beds[0]?.id ?? null))
    const field = document.createElement('input')
    document.body.append(field)
    await press('ArrowRight', {}, field)
    expect(corner()).toEqual(start)
    field.remove()

    document.body.addEventListener('keydown', (event) => event.preventDefault(), { once: true })
    await press('ArrowRight', {}, document.body)
    expect(corner()).toEqual(start)
    await harness.unmount()
  })

  it('leaves an arrow held with Alt, Ctrl or Command to the browser', async () => {
    getAppState().setMode('move')
    getAppState().selectBed(getAppState().plot?.beds[0]?.id ?? null)
    const harness = await mount(createElement(Keys))
    const claimed: string[] = []
    for (const held of ['altKey', 'ctrlKey', 'metaKey']) {
      const before = corner()
      const event = await press('ArrowLeft', { [held]: true })
      if (corner() !== before) claimed.push(`${held} moved the bed`)
      if (event.defaultPrevented) claimed.push(`${held} stopped the browser`)
    }
    expect(claimed).toEqual([])
    const start = corner()
    await press('ArrowRight', { shiftKey: true })
    expect(corner().xM).toBeCloseTo(start.xM + SHIFT_NUDGE_M, 9)
    await harness.unmount()
  })

  /**
   * A click on a house, a tree or a plant opens its step in the sidebar. A header that took the focus
   * with the step would keep the arrows, and the thing just clicked would stay where it is
   */
  it('moves a house by every arrow after the click that opened its step', async () => {
    const id = getAppState().addHouse()
    if (id === null) throw new Error('no house')
    getAppState().selectObstruction(null)
    getAppState().setMode('move')
    const harness = await mount([
      createElement(Keys, { key: 'keys' }),
      createElement(Sidebar, { key: 'sidebar' }),
      createElement('canvas', { key: 'view', 'data-testid': 'view' }),
    ])
    expect(getAppState().sidebarStep).toBe('place')
    // what `HouseMesh` does with a click
    harness.get('view').addEventListener('click', () => {
      getAppState().selectObstruction(id)
      getAppState().setSidebarStep('ground')
    })
    await harness.click('view')
    const at = (): unknown => getAppState().plot?.obstructions[0]?.footprint.exterior[0]
    const moved: string[] = []
    for (const key of ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown']) {
      const before = at()
      // a key goes to whatever holds the focus
      await press(key, {}, document.activeElement ?? document.body)
      if (at() !== before) moved.push(key)
    }
    expect(moved).toEqual(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'])
    expect(getAppState().sidebarStep).toBe('ground')
    await harness.unmount()
  })
})

/**
 * A suggested layout is drawn in the garden's place and numbers its beds the way the garden does,
 * so the Bed 2 in the picture shares its id with the Bed 2 the grower planted. A move is an edit of
 * the garden, so it starts from the grower's own bed and nothing of the suggestion is written
 */
describe('moving the selected thing while a suggested layout is drawn', () => {
  const planted = makeBed(2, {
    footprint: polygonOf(rectangleRing(vec2(3, 5), 6, 2)),
    plantings: [
      {
        id: plantingId('bed-2:kale:100'),
        bedId: bedId('bed-2'),
        cropId: cropId('kale'),
        cultivarId: null,
        role: 'target-crop',
        tier: 'herb-ground',
        sowDay: 100 as DayOfYear,
        harvestStartDay: 160 as DayOfYear,
        harvestEndDay: 200 as DayOfYear,
        plantCount: 12,
      },
    ],
  })

  /** Has the scene draw a searched layout, by the call the comparison on the panels step makes */
  const drawSuggestion = (): void => {
    useAppStore.setState({
      onboarding: { ...getAppState().onboarding, designs: ready(scenarioSetFixture()) },
    })
    getAppState().previewScenario('balanced')
    getAppState().setMode('move')
  }

  it("moves the grower's own bed one step, with its plants and its size", async () => {
    getAppState().upsertBed(planted)
    drawSuggestion()
    // the bed drawn under that id is another bed: empty, and another size
    const drawn = getAppState().previewPlot?.beds.find((bed) => bed.id === planted.id)
    expect(drawn?.plantings).toEqual([])
    expect(drawn?.areaM2).not.toBeCloseTo(planted.areaM2, 1)

    getAppState().selectBed(planted.id)
    const harness = await mount(createElement(Keys))
    await press('ArrowRight')
    const footprint = polygonOf(translateRing(planted.footprint.exterior, NUDGE_M, 0))
    expect(getAppState().plot?.beds.find((bed) => bed.id === planted.id)).toEqual({
      ...planted,
      footprint,
      areaM2: polygonAreaM2(footprint),
    })
    // and the picture shows it: the suggestion went off, so the garden is what's drawn
    expect(getAppState().previewArchetype).toBeNull()
    expect(getAppState().previewPlot).toBeNull()
    expect(scenePlot(getAppState())).toBe(getAppState().plot)
    await harness.unmount()
  })

  it("moves the grower's own panels, with their rows and their tilt", async () => {
    const own = getAppState().plot?.arrays[0]
    if (own === undefined) throw new Error('no array')
    drawSuggestion()
    getAppState().selectArray(own.id)
    const harness = await mount(createElement(Keys))
    await press('ArrowUp')
    expect(getAppState().plot?.arrays).toEqual([
      { ...own, geometry: { ...own.geometry, originM: vec2(0, NUDGE_M) } },
    ])
    await harness.unmount()
  })

  it("moves the grower's own house, each press on from the last", async () => {
    const id = getAppState().addHouse()
    if (id === null) throw new Error('no house')
    const ring = (): Ring2D => getAppState().plot?.obstructions[0]?.footprint.exterior ?? []
    const start = ring()
    drawSuggestion()
    getAppState().selectObstruction(id)
    const harness = await mount(createElement(Keys))
    // the first press takes the suggestion off the picture, and the second goes on from there
    await press('ArrowRight')
    await press('ArrowRight')
    expect(ring()[2]?.xM).toBeCloseTo((start[2]?.xM ?? 0) + 2 * NUDGE_M, 9)
    // and a corner drag holds the opposite corner where the grower's own house has it
    moveObstructionCorner(id, 0, vec2(-9, -30))
    expect(ring()[0]).toEqual(vec2(-9, -30))
    expect(ring()[2]?.xM).toBeCloseTo((start[2]?.xM ?? 0) + 2 * NUDGE_M, 9)
    await harness.unmount()
  })

  it('adds nothing to the garden for a bed only the suggestion has', async () => {
    getAppState().removeBed(planted.id)
    drawSuggestion()
    getAppState().selectBed(planted.id)
    const harness = await mount(createElement(Keys))
    await press('ArrowRight')
    expect(getAppState().plot?.beds.map((bed) => bed.label)).toEqual(['Bed 1', 'Bed 3'])
    await harness.unmount()
  })

  it('leaves all four arrows to a control that walks by two or scrolls, and moves the bed from a plain button', async () => {
    drawSuggestion()
    getAppState().selectBed(bedId('bed-1'))
    const harness = await mount([
      createElement(Keys, { key: 'keys' }),
      createElement(ScenarioComparison, { key: 'tabs' }),
      createElement(Stepper, {
        key: 'steps',
        label: 'Steps',
        steps: [
          { id: 'space', label: 'Space', summary: null, requirement: null },
          { id: 'panels', label: 'Panels', summary: null, requirement: null, next: true },
        ],
        selected: 'space',
        landOn: 'space',
        onSelect: () => {},
        renderPanel: () => null,
      }),
      createElement(Picker, {
        key: 'places',
        id: 'places',
        testId: 'places',
        label: 'Places',
        options: [{ key: 'amherst', testId: 'place-amherst', label: 'Amherst' }],
        activeIndex: 0,
        onActivate: () => {},
        onChoose: () => {},
        onDismiss: () => {},
      }),
      createElement(AgentPanel, { key: 'assistant' }),
    ])
    const start = corner()
    const moved: string[] = []
    for (const control of [
      'action-onboarding-show-balanced',
      'action-step-space',
      'place-amherst',
      'readout-agent-transcript',
    ])
      for (const key of ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown']) {
        const before = corner()
        await press(key, {}, harness.get(control))
        if (corner() !== before) moved.push(`${key} on ${control}`)
      }
    expect(moved).toEqual([])
    // the tabs still walk by theirs
    expect(getAppState().previewArchetype).not.toBe('balanced')
    // from a plain button, the Next at the foot of the open step, and then from the page itself
    await press('ArrowRight', {}, harness.get('action-step-next'))
    await press('ArrowRight')
    expect(corner().xM).toBeCloseTo(start.xM + 2 * NUDGE_M, 9)
    await harness.unmount()
  })
})

/** A pointer straight down over scene x and z, which is plot east and south */
const pointer = (x: number, z: number): Record<string, unknown> => ({
  ray: new Ray(new Vector3(x, 10, z), new Vector3(0, -1, 0)),
  pointerId: 1,
  target: { setPointerCapture: () => {}, releasePointerCapture: () => {} },
  stopPropagation: () => {},
})

const selected = (): readonly string[] => {
  const { selectedBedId, selectedArrayId, selectedObstructionId } = getAppState()
  return [selectedBedId, selectedArrayId, selectedObstructionId].filter((id) => id !== null)
}

/** Where a thing in the garden stands: its first corner, or a row of panels' origin */
const standsAt = (id: string): Vec2M => {
  const plot = getAppState().plot
  const corners = [...(plot?.beds ?? []), ...(plot?.obstructions ?? [])]
  const at =
    plot?.arrays.find((array) => array.id === id)?.geometry.originM ??
    corners.find((thing) => thing.id === id)?.footprint.exterior[0]
  if (at === undefined) throw new Error(`nothing called ${id}`)
  return at
}

/** A thing to press: its id in the garden, the group that takes the press, and what draws it */
interface Pressable {
  readonly id: string
  readonly group: string
  readonly drawn: ReactElement
}

const obstruction = (kind: 'house' | 'tree', id: ObstructionId | null): Pressable => {
  if (id === null) throw new Error(`no ${kind}`)
  const Mesh = kind === 'house' ? HouseMesh : TreeMesh
  return {
    id,
    group: `${kind}-${id}`,
    drawn: createElement(Mesh, { obstructionId: id, selected: false }),
  }
}

/** A second bed, pressed on its soil or on its plants */
const secondBed = (part: 'bed' | 'plants'): Pressable => {
  const bed = makeBed(2, { footprint: polygonOf(rectangleRing(vec2(8, 0), 4, 2)) })
  getAppState().upsertBed(bed)
  return {
    id: bed.id,
    group: `${part}-${bed.id}`,
    drawn: createElement(
      Fragment,
      null,
      createElement(BedMesh, { bedId: bed.id, selected: false }),
      createElement(PlantInstances, { bedId: bed.id, atYear: 1 }),
    ),
  }
}

const panels = (): Pressable => {
  const array = makeArray(1)
  getAppState().upsertArray(array)
  return {
    id: array.id,
    group: `array-${array.id}`,
    drawn: createElement(PvArrayMesh, { arrayId: array.id, showTrackerRotation: false }),
  }
}

/**
 * A browser delivers the click that ends a press before the scene has drawn the release, so the
 * press itself has to select what it picks up, or the arrows go on moving the thing selected before
 */
describe('what a Move-mode press picks up, the arrows move', () => {
  it.each<[string, () => Pressable]>([
    ['a house', () => obstruction('house', getAppState().addHouse())],
    ['a tree', () => obstruction('tree', getAppState().addTree())],
    ['a second bed', () => secondBed('bed')],
    ['a plant of a second bed', () => secondBed('plants')],
    ['a row of panels', panels],
  ])('%s', async (_, place) => {
    const thing = place()
    getAppState().setMode('move')
    getAppState().selectBed(bedId('bed-1'))
    const harness = await mount(createElement(Keys))
    const renderer = await ReactThreeTestRenderer.create(thing.drawn)
    const group = renderer.scene.findByProps({ name: thing.group })
    const stays = standsAt('bed-1')
    const start = standsAt(thing.id)
    await renderer.fireEvent(group, 'pointerDown', pointer(1, 1))
    expect(selected()).toEqual([thing.id])
    await renderer.fireEvent(group, 'pointerMove', pointer(3, -1))
    // the object the press took is still the one the scene draws
    expect(renderer.scene.instance.getObjectByName(thing.group)?.position.x).toBeCloseTo(2, 9)
    await renderer.fireEvent(group, 'pointerUp', pointer(3, -1))
    // scene z runs south, so that was 2 m east and 2 m north
    expect(standsAt(thing.id).xM).toBeCloseTo(start.xM + 2, 9)
    expect(standsAt(thing.id).yM).toBeCloseTo(start.yM + 2, 9)
    for (const [key, east, north] of [
      ['ArrowLeft', -1, 0],
      ['ArrowRight', 1, 0],
      ['ArrowUp', 0, 1],
      ['ArrowDown', 0, -1],
    ] as const) {
      const before = standsAt(thing.id)
      await press(key)
      expect(standsAt(thing.id).xM).toBeCloseTo(before.xM + east * NUDGE_M, 9)
      expect(standsAt(thing.id).yM).toBeCloseTo(before.yM + north * NUDGE_M, 9)
    }
    expect(standsAt('bed-1')).toEqual(stays)
    await renderer.unmount()
    await harness.unmount()
  })
})
