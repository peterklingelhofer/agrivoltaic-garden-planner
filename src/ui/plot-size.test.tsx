import { act } from 'react'
import { beforeEach, describe, expect, it } from 'bun:test'
import { polygonOf, rectangleOf, vec2 } from '../state/geom'
import { undo } from '../state/history'
import { getAppState, resetAppStore } from '../state/store'
import type { Crop } from '../types/crop'
import type { Bed } from '../types/garden'
import type { Ring2D } from '../types/geo'
import { meters } from '../types/units'
import { GroundPanel } from './BedPanel'
import { rootDepthRemedy } from './format'
import { metersToFeet, roundTenth } from './onboarding'
import { mount } from './testkit'
import { autoRunKey } from './useAutoRecommend'

/**
 * The ground step asks how big the space is as two numbers, in meters or in feet. The same pair of
 * fields changes them afterward, with a unit switch, so the boundary never has to be drawn again
 * by hand on the 3D
 */

beforeEach(() => {
  localStorage.clear()
  resetAppStore()
})

const exterior = (): Ring2D => {
  const ring = getAppState().plot?.boundary.exterior
  if (ring === undefined) throw new Error('no plot')
  return ring
}

const drawnByHand = polygonOf([
  vec2(0, 0),
  vec2(10, 0),
  vec2(10, 6),
  vec2(5, 6),
  vec2(5, 12),
  vec2(0, 12),
])

describe('the size of the plot, typed, with the drawing left alone', () => {
  it('resizes a rectangular plot from either unit, around its own middle', async () => {
    const harness = await mount(<GroundPanel />)
    // meters first, and only the pair for the unit that is switched on is in the document
    expect(harness.get('control-plot-units').dataset.unit).toBe('m')
    expect((harness.get('control-plot-width-m') as HTMLInputElement).value).toBe('32')
    expect(harness.find('control-plot-width-ft')).toBeNull()
    expect(harness.get('readout-plot-area').textContent).toBe('768.0 m² (8267 sq ft)')

    await harness.type('control-plot-width-m', '10')
    const resized = rectangleOf(exterior())
    expect(resized?.widthM).toBeCloseTo(10, 6)
    // the other measurement, and the ground the plot sits over, are both left alone
    expect(resized?.depthM).toBeCloseTo(24, 6)
    expect(resized?.center.xM).toBeCloseTo(0, 6)
    expect(resized?.center.yM).toBeCloseTo(0, 6)

    await harness.click('control-plot-units-ft')
    expect((harness.get('control-plot-units-ft') as HTMLInputElement).checked).toBe(true)
    expect(harness.find('control-plot-depth-m')).toBeNull()
    expect((harness.get('control-plot-depth-ft') as HTMLInputElement).value).toBe('78.7')
    await harness.type('control-plot-depth-ft', '32.8')
    expect(rectangleOf(exterior())?.depthM).toBeCloseTo(10, 1)

    await harness.click('control-plot-units-m')
    expect((harness.get('control-plot-depth-m') as HTMLInputElement).value).toBe('10')
    await harness.unmount()
  })

  /**
   * The switch is saved with the design and read by every length field in the sidebar: a house
   * drawn on the ground and a bed sized by typing both follow it, alongside the plot's own pair
   */
  it('carries the switch to a house and a bed as well as the plot', async () => {
    const harness = await mount(<GroundPanel />)
    await harness.click('action-house-add')
    const houseWidthM = Number(
      (harness.get('control-house-width-house-1') as HTMLInputElement).value,
    )
    const bedWidthM = Number((harness.get('control-bed-width') as HTMLInputElement).value)

    await harness.click('control-plot-units-ft')

    // the house keeps its own id: only the plot's pair carries the unit in its id
    expect(harness.get('control-house-width-house-1').closest('label')?.textContent).toContain(
      '(ft)',
    )
    expect((harness.get('control-house-width-house-1') as HTMLInputElement).value).toBe(
      String(roundTenth(metersToFeet(houseWidthM))),
    )
    expect((harness.get('control-bed-width') as HTMLInputElement).value).toBe(
      String(roundTenth(metersToFeet(bedWidthM))),
    )
    await harness.unmount()
  })

  /**
   * A bed's own precision is a hundredth of a meter, finer than the tenth the plot and the other
   * length fields settled on: the switch this step carries to every field must not coarsen a
   * bed's own display down to it
   */
  it('shows a bed size to a hundredth of a meter, 1.25 m included', async () => {
    const harness = await mount(<GroundPanel />)
    await harness.type('control-bed-width', '1.25')
    expect((harness.get('control-bed-width') as HTMLInputElement).value).toBe('1.25')
    await harness.unmount()
  })

  /** Three default beds of 8 by 1.4 m, with nothing planted in them */
  it('gives every bed area in square feet once feet are chosen', async () => {
    const harness = await mount(<GroundPanel />)
    await harness.click('control-plot-units-ft')
    expect(harness.get('readout-ground-beds').textContent).toBe('3 beds, 121 sq ft each')
    expect(harness.get('item-bed-card-bed-1').textContent).toContain('121 sq ft, ')
    expect(harness.get('readout-bed-area').textContent).toBe('121 sq ft')
    expect(harness.get('readout-bed-space').textContent).toBe('121 sq ft of 121')
    await harness.unmount()
  })

  /**
   * The rest of the step: what shades the space and whether it can be watered on the face, the
   * beds as a summary row, and everything that edits a bed behind one fold with its ids intact
   */
  it('asks what shades the space and whether it can be watered, and folds the beds', async () => {
    const harness = await mount(<GroundPanel />)
    expect(harness.find('control-onboarding-exposure')).not.toBeNull()
    expect(harness.get('readout-onboarding-exposure-help').textContent).toMatch(
      /takes about \d+% off every bed's light/,
    )
    expect(harness.find('control-onboarding-irrigation')).not.toBeNull()
    expect(harness.get('readout-ground-beds').textContent).toMatch(/^\d+ beds?, \d+\.\d m² /)
    const fold = harness.get('details-ground-beds')
    for (const testId of [
      'control-plot-ground-cover',
      'action-bed-add',
      'action-bed-draw',
      'action-bed-draw-plot',
      'action-bed-close-polygon',
      'control-bed-select',
      'control-bed-raised-height',
      'control-bed-soil-depth',
      'action-bed-remove',
    ]) {
      expect(harness.get(testId).closest('details'), testId).toBe(fold)
    }
    await harness.unmount()
  })

  /** Drawing happens on the ground, so the press that starts it shows the garden */
  it('shows the garden when a bed is about to be drawn', async () => {
    const harness = await mount(<GroundPanel />)
    getAppState().setSurface('edit')
    await harness.click('action-bed-draw')
    expect(getAppState().mode).toBe('draw-bed')
    expect(getAppState().surface).toBe('garden')
    await harness.click('action-bed-draw')
    expect(getAppState().mode).toBe('select')
    await harness.unmount()
  })

  it("holds what is typed against a shape two numbers can't describe, and says why", async () => {
    getAppState().setBoundary(drawnByHand)
    const harness = await mount(<GroundPanel />)
    expect(harness.get('status-plot-shape').textContent).toMatch(/isn't a plain rectangle/i)
    // the fields start at the widest and the deepest points of what is actually there
    expect((harness.get('control-plot-width-m') as HTMLInputElement).value).toBe('10')
    expect((harness.get('control-plot-depth-m') as HTMLInputElement).value).toBe('12')
    // and the area is the shape's own, smaller than the box drawn around it
    expect(harness.get('readout-plot-area').textContent).toContain('90.0 m²')

    await harness.type('control-plot-width-m', '4')
    expect((harness.get('control-plot-width-m') as HTMLInputElement).value).toBe('4')
    expect(exterior()).toBe(drawnByHand.exterior)

    await harness.click('action-plot-rectangle')
    const replaced = rectangleOf(exterior())
    expect(replaced?.widthM).toBeCloseTo(4, 6)
    expect(replaced?.depthM).toBeCloseTo(12, 6)
    // over the middle of the shape it replaced. Never over the origin
    expect(replaced?.center.xM).toBeCloseTo(5, 6)
    expect(replaced?.center.yM).toBeCloseTo(6, 6)
    expect(harness.find('status-plot-shape')).toBeNull()
    await harness.unmount()
  })

  it('forgets a size typed for a shape that is no longer on the ground', async () => {
    getAppState().setBoundary(drawnByHand)
    const harness = await mount(<GroundPanel />)
    await harness.type('control-plot-width-m', '4')
    await act(async () => {
      getAppState().setBoundary(polygonOf([vec2(0, 0), vec2(20, 0), vec2(20, 8), vec2(0, 16)]))
    })
    expect((harness.get('control-plot-width-m') as HTMLInputElement).value).toBe('20')
    await harness.unmount()
  })

  it('offers no replacement for a plot that is already a rectangle', async () => {
    const harness = await mount(<GroundPanel />)
    expect(harness.find('status-plot-shape')).toBeNull()
    expect(harness.find('action-plot-rectangle')).toBeNull()
    await harness.unmount()
  })
})

describe('the depth of soil under a bed, typed', () => {
  // the panel edits the first bed while none is selected
  const bed = (): Bed => {
    const first = getAppState().plot?.beds[0]
    if (first === undefined) throw new Error('no bed')
    return first
  }
  const depth = (): number => bed().soil.effectiveDepthM

  it('writes the depth alone, moves the ranking key, and undo takes it back', async () => {
    const harness = await mount(<GroundPanel />)
    const before = bed().soil
    const key = autoRunKey(getAppState())
    await harness.type('control-bed-soil-depth', '1.2')
    // the source says where the pH came from, so a typed depth leaves it as it was
    expect(bed().soil).toEqual({ ...before, effectiveDepthM: meters(1.2) })
    // the crop list is ranked again off this key, with no reload
    expect(autoRunKey(getAppState())).not.toBe(key)
    await act(async () => {
      undo()
    })
    expect(bed().soil).toEqual(before)
    await harness.unmount()
  })

  it('says the depth is assumed until another one is typed', async () => {
    const harness = await mount(<GroundPanel />)
    expect(harness.get('readout-bed-soil-depth-source').textContent).toBe(
      'Assumed: 0.6 m of soil that roots can use. Change it if you know how deep yours is.',
    )
    await harness.click('control-plot-units-ft')
    // the field shows feet to a tenth, and the note says the same number
    expect((harness.get('control-bed-soil-depth') as HTMLInputElement).value).toBe('2')
    expect(harness.get('readout-bed-soil-depth-source').textContent).toContain(
      'Assumed: 2 ft of soil',
    )
    await harness.type('control-bed-soil-depth', '3')
    expect(depth()).toBeCloseTo(0.9144, 6)
    expect(harness.find('readout-bed-soil-depth-source')).toBeNull()
    await harness.unmount()
  })

  it('gives roots of 1.1 m their room in a bed with 0.15 m sides once 1.2 m is typed', async () => {
    const harness = await mount(<GroundPanel />)
    const crop = { roots: { maxEffectiveDepthM: 1.1 } } as unknown as Crop
    await harness.type('control-bed-raised-height', '0.15')
    expect(rootDepthRemedy(crop, bed()).shortfallM).toBeCloseTo(0.35, 6)
    await harness.type('control-bed-soil-depth', '1.2')
    expect(rootDepthRemedy(crop, bed()).shortfallM).toBeLessThan(0)
    await harness.unmount()
  })

  it('keeps the depth between 0.1 m and 3 m', async () => {
    const harness = await mount(<GroundPanel />)
    await harness.type('control-bed-soil-depth', '0.02')
    expect(depth()).toBe(0.1)
    await harness.type('control-bed-soil-depth', '8')
    expect(depth()).toBe(3)
    await harness.unmount()
  })

  // the 0 that starts "0.8" is under the floor, and writing the floor over it would spoil the rest
  it('leaves what is being typed on screen, and shows the kept depth once the field is left', async () => {
    const harness = await mount(<GroundPanel />)
    const field = harness.get('control-bed-soil-depth') as HTMLInputElement
    await act(async () => field.focus())
    await harness.type('control-bed-soil-depth', '0')
    expect(field.value).toBe('0')
    await harness.type('control-bed-soil-depth', '0.8')
    expect(field.value).toBe('0.8')
    expect(depth()).toBe(0.8)
    await harness.type('control-bed-soil-depth', '0')
    await act(async () => field.blur())
    expect(field.value).toBe('0.1')
    expect(depth()).toBe(0.1)
    await harness.unmount()
  })

  // 49 crops are held back for root depth at the 0.1 m floor, against 23 at the 0.6 m assumed
  it('writes nothing for an emptied field, and shows the kept depth once it is left', async () => {
    const harness = await mount(<GroundPanel />)
    const field = harness.get('control-bed-soil-depth') as HTMLInputElement
    await act(async () => field.focus())
    await harness.type('control-bed-soil-depth', '')
    expect(field.value).toBe('')
    expect(depth()).toBe(0.6)
    await act(async () => field.blur())
    expect(field.value).toBe('0.6')
    expect(depth()).toBe(0.6)
    await harness.unmount()
  })

  // a bed picked in the 3D view can leave the field focused, with text typed for the other bed
  it('shows each bed its own depth, whatever was being typed for the last one', async () => {
    const harness = await mount(<GroundPanel />)
    const other = getAppState().plot?.beds[1]
    if (other === undefined) throw new Error('no second bed')
    await harness.type('control-bed-soil-depth', '0')
    await act(async () => getAppState().selectBed(other.id))
    expect((harness.get('control-bed-soil-depth') as HTMLInputElement).value).toBe('0.6')
    await harness.unmount()
  })

  it('shows a depth typed in feet to a hundredth of a meter', async () => {
    const harness = await mount(<GroundPanel />)
    await harness.click('control-plot-units-ft')
    await harness.type('control-bed-soil-depth', '3')
    await harness.click('control-plot-units-m')
    expect((harness.get('control-bed-soil-depth') as HTMLInputElement).value).toBe('0.91')
    await harness.unmount()
  })
})
