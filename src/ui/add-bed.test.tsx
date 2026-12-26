import { beforeEach, describe, expect, it } from 'bun:test'
import { distanceToPolygonM, polygonOf, polygonsOverlap, rectangleRing, vec2 } from '../state/geom'
import { getAppState, resetAppStore, useAppStore } from '../state/store'
import { GroundPanel } from './BedPanel'
import { mount } from './testkit'

/**
 * The "Add bed" press hands `makeBed` the plot, so the bed goes where the plot has room. Without
 * the plot it goes to the row the defaults lay out, which runs off a plot this narrow
 */

beforeEach(() => {
  localStorage.clear()
  resetAppStore()
})

const FOOT_M = 0.3048

describe('the "Add bed" press', () => {
  it('lays the bed inside a 25 by 40 ft plot, clear of the three there', async () => {
    const boundary = polygonOf(rectangleRing(vec2(0, 0), 25 * FOOT_M, 40 * FOOT_M))
    useAppStore.setState((s) => ({ plot: s.plot === null ? null : { ...s.plot, boundary } }))
    const harness = await mount(<GroundPanel />)

    await harness.click('action-bed-add')

    const beds = getAppState().plot?.beds ?? []
    expect(beds).toHaveLength(4)
    const added = beds[3]
    if (added === undefined) throw new Error('no bed was added')
    const ring = added.footprint.exterior
    for (const corner of ring)
      expect(distanceToPolygonM(boundary, corner.xM, corner.yM)).toBeLessThan(1e-6)
    // taken in by a millimeter toward its middle, so touching a neighbor isn't covering it
    const xM = ring.reduce((sum, p) => sum + p.xM, 0) / ring.length
    const yM = ring.reduce((sum, p) => sum + p.yM, 0) / ring.length
    const inner = polygonOf(
      ring.map((p) =>
        vec2(p.xM - 0.001 * Math.sign(p.xM - xM), p.yM - 0.001 * Math.sign(p.yM - yM)),
      ),
    )
    expect(beds.slice(0, 3).filter((bed) => polygonsOverlap(inner, bed.footprint))).toEqual([])
    await harness.unmount()
  })
})
