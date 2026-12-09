import { beforeEach, describe, expect, it } from 'bun:test'
import { obstructionId } from '../types/ids'
import { getAppState, resetAppStore } from './store'

/**
 * A house and a tree take their numbers from the ids the plot holds, and the two share one run of
 * numbers. Counting the obstructions and adding one gave "Tree 2" a second time once the first of
 * two trees was removed, which left two obstructions with one id: one Remove press took both and
 * one edit wrote both
 */

beforeEach(() => {
  localStorage.clear()
  resetAppStore()
})

const obstructionIds = (): readonly string[] =>
  getAppState().plot?.obstructions.map((obstruction) => obstruction.id) ?? []

describe('adding a house or a tree', () => {
  it('takes the lowest free number and gives no two obstructions one id', () => {
    getAppState().addTree()
    getAppState().addTree()
    expect(obstructionIds()).toEqual(['tree-1', 'tree-2'])
    getAppState().removeObstruction(obstructionId('tree-1'))

    const added = getAppState().addTree()

    // two trees with two ids, the new one on the number Tree 1 freed
    expect([...obstructionIds()].sort()).toEqual(['tree-1', 'tree-2'])
    expect(added).toBe('tree-1')
  })

  it('runs one set of numbers through houses and trees', () => {
    getAppState().addHouse()
    getAppState().addTree()
    getAppState().addTree()
    expect(obstructionIds()).toEqual(['house-1', 'tree-2', 'tree-3'])
    getAppState().removeObstruction(obstructionId('house-1'))

    // the number House 1 freed goes to the next tree
    expect(getAppState().addTree()).toBe('tree-1')
    expect(obstructionIds()).toEqual(['tree-2', 'tree-3', 'tree-1'])
  })
})
