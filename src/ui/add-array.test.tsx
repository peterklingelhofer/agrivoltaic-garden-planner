import { act } from 'react'
import { beforeEach, describe, expect, it } from 'bun:test'
import { makeArray } from '../state/defaults'
import { getAppState, resetAppStore } from '../state/store'
import { arrayId } from '../types/ids'
import { degrees } from '../types/units'
import { ArrayPanel } from './ArrayPanel'
import { mount } from './testkit'

/**
 * "Add array" numbers the new row of panels from the ids the plot holds. Counting the arrays and
 * adding one gave "Array 3" a second time once Array 2 was removed, which replaced the Array 3
 * already there and added none
 */

beforeEach(() => {
  localStorage.clear()
  resetAppStore()
})

/** A tilt of 40 degrees where a default array has 25, so a default put in its place shows */
const TILTED = { mode: 'fixed', tiltDeg: degrees(40), surfaceAzimuthDeg: degrees(180) } as const

const arrayIds = (): readonly string[] => getAppState().plot?.arrays.map((array) => array.id) ?? []

describe('the Add array button', () => {
  it('takes the lowest free number and replaces no array', async () => {
    const harness = await mount(<ArrayPanel />)
    await harness.click('action-array-add')
    await harness.click('action-array-add')
    expect(arrayIds()).toEqual(['array-1', 'array-2', 'array-3'])
    // the button reads the plot the panel last drew, so `act` redraws it with these two changes
    // before the next press
    await act(async () => {
      getAppState().upsertArray(makeArray(3, { tracker: TILTED }))
      getAppState().removeArray(arrayId('array-2'))
    })
    expect(arrayIds()).toEqual(['array-1', 'array-3'])

    await harness.click('action-array-add')

    // three arrays with three ids, the new one on the number Array 2 freed
    expect([...arrayIds()].sort()).toEqual(['array-1', 'array-2', 'array-3'])
    const third = getAppState().plot?.arrays.find((array) => array.id === arrayId('array-3'))
    expect(third?.tracker).toEqual(TILTED)
    await harness.unmount()
  })
})
