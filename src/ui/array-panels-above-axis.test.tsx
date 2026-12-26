import { act } from 'react'
import { beforeEach, describe, expect, it } from 'bun:test'
import { getAppState, resetAppStore } from '../state/store'
import type { PvArray } from '../types/pv'
import { degrees, degreesLatitude } from '../types/units'
import { ArrayPanel } from './ArrayPanel'
import { feetToMeters } from './onboarding'
import { mount, type Harness } from './testkit'

/**
 * A single-axis tracker's module plane stands above its axis, and the array panel has one control for
 * how far. It shows the height in use, which is the default for the module stack until a number is
 * typed, and writes the stored one
 */

beforeEach(async () => {
  localStorage.clear()
  resetAppStore()
})

const TESTID = 'control-array-panels-above-axis'

/** Picks an option as a person does: the select takes the value, then a change event follows */
const setSelect = async (harness: Harness, testId: string, value: string): Promise<void> => {
  const select = harness.get(testId) as HTMLSelectElement
  const setter = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')?.set
  setter?.call(select, value)
  await act(async () => {
    select.dispatchEvent(new Event('change', { bubbles: true }))
  })
}

const choose = (harness: Harness, mode: string): Promise<void> =>
  setSelect(harness, 'control-array-tracking', mode)

const array = (): PvArray => {
  const stored = getAppState().plot?.arrays[0]
  if (stored === undefined) throw new Error('the plot has no array')
  return stored
}

/** The stored height, or null where the tracker stores none */
const stored = (): number | null => {
  const { tracker } = array()
  return 'panelsAboveAxisM' in tracker && tracker.panelsAboveAxisM !== undefined
    ? tracker.panelsAboveAxisM
    : null
}

const input = (harness: Harness): HTMLInputElement => harness.get(TESTID) as HTMLInputElement

describe('"Fixed tilt" picked over a tracker', () => {
  it.each([
    ['east to west north of the equator', 90, 42, 180],
    ['east to west south of it', 90, -34, 0],
    ['north to south', 0, 42, 90],
  ])('faces the panels across rows that run %s', async (_, rows, latitudeDeg, facing) => {
    const { location, setLocation } = getAppState()
    setLocation({ ...location, latitudeDeg: degreesLatitude(latitudeDeg) }, 'a place')
    const harness = await mount(<ArrayPanel />)
    await choose(harness, 'single-axis-horizontal-ns')
    await act(async () => {
      const { geometry } = array()
      getAppState().upsertArray({
        ...array(),
        geometry: { ...geometry, rowAzimuthDeg: degrees(rows) },
      })
    })
    await choose(harness, 'fixed')
    expect(array().tracker).toEqual({
      mode: 'fixed',
      tiltDeg: degrees(25),
      surfaceAzimuthDeg: degrees(facing),
    })
    await harness.unmount()
  })
})

describe('the panels above the axis control', () => {
  it('shows after the axis height, for the three single-axis modes only', async () => {
    const harness = await mount(<ArrayPanel />)
    // the starting array is a fixed tilt, which has no axis for the panels to stand above
    expect(harness.find(TESTID)).toBeNull()
    for (const mode of [
      'single-axis-horizontal-ns',
      'single-axis-tilted',
      'single-axis-crop-favoring',
    ]) {
      await choose(harness, mode)
      expect(harness.find(TESTID), mode).not.toBeNull()
      expect(harness.get(TESTID).closest('label')?.textContent, mode).toContain(
        'Panels above the axis',
      )
      // after the field that sets the axis' height, in the same row
      const axis = harness.get('control-array-clearance')
      expect(
        axis.compareDocumentPosition(harness.get(TESTID)) & Node.DOCUMENT_POSITION_FOLLOWING,
        mode,
      ).toBeTruthy()
      expect(axis.closest('.row'), mode).toBe(harness.get(TESTID).closest('.row'))
    }
    for (const mode of ['dual-axis', 'fixed']) {
      await choose(harness, mode)
      expect(harness.find(TESTID), mode).toBeNull()
    }
    await harness.unmount()
  })

  it('shows the height in use, and writes the stored one', async () => {
    const harness = await mount(<ArrayPanel />)
    await choose(harness, 'single-axis-horizontal-ns')
    // the default array is two modules high, so the default is 0.2 m and nothing is stored yet
    expect(input(harness).value).toBe('0.2')
    expect(stored()).toBeNull()

    await harness.type(TESTID, '0.35')
    expect(stored()).toBe(0.35)
    expect(input(harness).value).toBe('0.35')

    // a stored 0 is a height, and the default doesn't take its place
    await harness.type(TESTID, '0')
    expect(stored()).toBe(0)
    expect(input(harness).value).toBe('0')
    await harness.unmount()
  })

  it('follows the module stack while it stores nothing', async () => {
    const harness = await mount(<ArrayPanel />)
    await choose(harness, 'single-axis-tilted')
    expect(input(harness).value).toBe('0.2')
    // a module as high as the collector is one module up the slope, which stands at 0.1 m
    await harness.type('control-array-module-height', String(array().geometry.collectorWidthM))
    expect(array().module.heightM).toBe(array().geometry.collectorWidthM)
    expect(input(harness).value).toBe('0.1')
    expect(stored()).toBeNull()
    // and a stored height stays where it was put when the stack changes
    await harness.type(TESTID, '0.15')
    await harness.type('control-array-module-height', '1.762')
    expect(input(harness).value).toBe('0.15')
    expect(stored()).toBe(0.15)
    await harness.unmount()
  })

  it("reads and writes in the user's length unit, from a floor of 0", async () => {
    const harness = await mount(<ArrayPanel />)
    await choose(harness, 'single-axis-horizontal-ns')
    expect(input(harness).min).toBe('0')
    expect(input(harness).step).toBe('0.05')
    await act(async () => {
      getAppState().setLengthUnit('ft')
    })
    expect(input(harness).min).toBe('0')
    expect(input(harness).step).toBe('0.05')
    // 0.2 m is 0.66 ft, shown to the hundredth in both units
    expect(input(harness).value).toBe('0.66')
    expect(harness.get(TESTID).closest('label')?.textContent).toContain('(ft)')
    await harness.type(TESTID, '1')
    expect(stored()).toBeCloseTo(feetToMeters(1), 12)
    expect(input(harness).value).toBe('1')
    // typed below the floor, it's stored as 0
    await harness.type(TESTID, '-2')
    expect(stored()).toBe(0)
    await act(async () => {
      getAppState().setLengthUnit('m')
    })
    expect(harness.get(TESTID).closest('label')?.textContent).toContain('(m)')
    await harness.type(TESTID, '-0.5')
    expect(stored()).toBe(0)
    await harness.unmount()
  })

  it('goes with a switch between the horizontal and crop-favoring modes, and every other switch drops it', async () => {
    const harness = await mount(<ArrayPanel />)
    await choose(harness, 'single-axis-horizontal-ns')
    await harness.type(TESTID, '0.35')
    await choose(harness, 'single-axis-crop-favoring')
    expect(array().tracker.mode).toBe('single-axis-crop-favoring')
    expect(stored()).toBe(0.35)
    expect(input(harness).value).toBe('0.35')
    await choose(harness, 'single-axis-horizontal-ns')
    expect(stored()).toBe(0.35)

    // every other switch starts the tracker over, so the module stack's default applies
    for (const mode of ['single-axis-tilted', 'dual-axis', 'fixed']) {
      await choose(harness, 'single-axis-horizontal-ns')
      await harness.type(TESTID, '0.35')
      await choose(harness, mode)
      expect('panelsAboveAxisM' in array().tracker, mode).toBe(false)
      await choose(harness, 'single-axis-horizontal-ns')
      expect(stored(), mode).toBeNull()
      expect(input(harness).value, mode).toBe('0.2')
    }
    // from the crop-favoring mode too: out to the tilted one, and the height is gone
    await choose(harness, 'single-axis-crop-favoring')
    await harness.type(TESTID, '0.4')
    await choose(harness, 'single-axis-tilted')
    expect(stored()).toBeNull()
    await harness.unmount()
  })
})
