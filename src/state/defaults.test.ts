import { describe, expect, it } from 'bun:test'
import type { Bed, GardenPlot } from '../types/garden'
import type { Polygon2D } from '../types/geo'
import { makeBed, makePlot, makeTree, newBedFootprint, nextBedIndex } from './defaults'
import {
  distanceToPolygonM,
  extentOf,
  polygonAreaM2,
  polygonOf,
  polygonsOverlap,
  rectangleRing,
  vec2,
} from './geom'

/**
 * "Add bed" laid every bed on one row, 3 m apart going north, whatever the outline was. On a 40 by
 * 30 ft plot the fourth bed landed outside the fence
 */

/** The bed lies along the axes, so a fine grid across its box is the whole bed */
const isInside = (outline: Polygon2D, bed: Polygon2D): boolean => {
  const { minXM, minYM, maxXM, maxYM } = extentOf([bed.exterior])
  const steps = Array.from({ length: 81 }, (_, i) => i / 80)
  return steps.every((u) =>
    steps.every(
      (v) =>
        distanceToPolygonM(outline, minXM + (maxXM - minXM) * u, minYM + (maxYM - minYM) * v) <
        1e-6,
    ),
  )
}

/** Taken in by a millimeter, so a bed lying exactly on another counts as covering it */
const isClear = (plot: GardenPlot, bed: Polygon2D): boolean => {
  const { minXM, minYM, maxXM, maxYM } = extentOf([bed.exterior])
  const inner = polygonOf(
    rectangleRing(
      vec2((minXM + maxXM) / 2, (minYM + maxYM) / 2),
      maxXM - minXM - 0.002,
      maxYM - minYM - 0.002,
    ),
  )
  return [...plot.beds, ...plot.obstructions].every(
    (item) => !polygonsOverlap(inner, item.footprint),
  )
}

const placed = (plot: GardenPlot): { inside: boolean; clear: boolean; areaM2: number } => {
  const footprint = newBedFootprint(plot)
  return {
    inside: isInside(plot.boundary, footprint),
    clear: isClear(plot, footprint),
    areaM2: Math.round(polygonAreaM2(footprint) * 100) / 100,
  }
}

const round2 = (value: number): number => Math.round(value * 100) / 100

const sidesOf = (bed: Polygon2D): { widthM: number; depthM: number } => {
  const { minXM, minYM, maxXM, maxYM } = extentOf([bed.exterior])
  return { widthM: round2(maxXM - minXM), depthM: round2(maxYM - minYM) }
}

/** A bed's two sides and its middle, to the centimeter */
const spotOf = (bed: Polygon2D): { widthM: number; depthM: number; xM: number; yM: number } => {
  const { minXM, minYM, maxXM, maxYM } = extentOf([bed.exterior])
  // adding zero turns a -0 into 0, which `toEqual` tells apart
  const middle = { xM: round2((minXM + maxXM) / 2) + 0, yM: round2((minYM + maxYM) / 2) + 0 }
  return { ...sidesOf(bed), ...middle }
}

/** The beds that several presses in a row lay, each with the plot as it stood before */
const presses = (
  start: GardenPlot,
  times: number,
): readonly { before: GardenPlot; footprint: Polygon2D }[] => {
  let plot = start
  return Array.from({ length: times }, () => {
    const before = plot
    const bed = makeBed(nextBedIndex(before.beds), {}, before)
    plot = { ...before, beds: [...before.beds, bed] }
    return { before, footprint: bed.footprint }
  })
}

/** How each of several presses in a row went down */
const pressed = (
  start: GardenPlot,
  times: number,
): readonly { inside: boolean; clear: boolean; widthM: number; depthM: number }[] =>
  presses(start, times).map(({ before, footprint }) => ({
    inside: isInside(before.boundary, footprint),
    clear: isClear(before, footprint),
    ...sidesOf(footprint),
  }))

/** Where each of several presses in a row laid its bed */
const laid = (start: GardenPlot, times: number): readonly ReturnType<typeof spotOf>[] =>
  presses(start, times).map(({ footprint }) => spotOf(footprint))

/** True for each press whose bed lies inside the outline and clear of everything there */
const roomy = (beds: ReturnType<typeof pressed>): readonly boolean[] =>
  beds.map(({ inside, clear }) => inside && clear)

const plotOf = (boundary: Polygon2D, beds: readonly Bed[]): GardenPlot => ({
  ...makePlot(),
  boundary,
  beds,
  arrays: [],
})

const rectangle = (widthM: number, depthM: number): Polygon2D =>
  polygonOf(rectangleRing(vec2(0, 0), widthM, depthM))

const FOOT_M = 0.3048

describe('where "Add bed" lays a bed', () => {
  it('keeps the row spot on the starting plot', () => {
    expect(newBedFootprint(makePlot())).toEqual(makeBed(4).footprint)
  })

  it('lays a fourth bed inside a 40 by 30 ft plot, clear of the three there', () => {
    const plot = plotOf(rectangle(40 * FOOT_M, 30 * FOOT_M), [makeBed(1), makeBed(2), makeBed(3)])
    expect(placed(plot)).toEqual({ inside: true, clear: true, areaM2: 11.2 })
  })

  it('shortens the bed only as far as a plot too small for it needs', () => {
    expect(placed(plotOf(rectangle(6, 4), []))).toEqual({ inside: true, clear: true, areaM2: 8.4 })
  })

  it('turns the bed north to south where it fits no other way', () => {
    expect(placed(plotOf(rectangle(4, 10), []))).toEqual({
      inside: true,
      clear: true,
      areaM2: 11.2,
    })
  })

  it('stays inside an outline drawn by hand, with a notch down the middle', () => {
    // the next row spot has all four corners inside and the notch cutting through it
    const notched = polygonOf([
      vec2(-8, -7),
      vec2(8, -7),
      vec2(8, 7),
      vec2(1, 7),
      vec2(0, 1),
      vec2(-1, 7),
      vec2(-8, 7),
    ])
    const plot = plotOf(notched, [makeBed(1), makeBed(2)])
    expect(placed(plot)).toEqual({ inside: true, clear: true, areaM2: 11.2 })
  })

  it('keeps off a tree, and off a bed lying exactly on the row spot', () => {
    const underTree = {
      ...makePlot(),
      obstructions: [{ ...makeTree(1, rectangle(32, 24), 'south'), footprint: rectangle(5, 14) }],
    }
    expect(placed(underTree)).toEqual({ inside: true, clear: true, areaM2: 11.2 })

    const covered = plotOf(rectangle(32, 24), [
      makeBed(1),
      makeBed(2),
      makeBed(3, { footprint: makeBed(4).footprint }),
    ])
    expect(placed(covered)).toEqual({ inside: true, clear: true, areaM2: 11.2 })
  })

  it('lands inside and in sight where nothing is clear', () => {
    // a plot that holds the bed turned either way, with four beds already over all of it
    const full = plotOf(
      rectangle(10, 9),
      [1, 2, 3, 4].map((index) => makeBed(index, { footprint: rectangle(10, 9) })),
    )
    expect(placed(full)).toEqual({ inside: true, clear: false, areaM2: 11.2 })

    // a second press stays inside too, and doesn't bury its bed exactly on the first
    const first = newBedFootprint(full)
    // still east to west, like the row
    expect(extentOf([first.exterior]).maxXM - extentOf([first.exterior]).minXM).toBeCloseTo(8, 9)
    const again = { ...full, beds: [...full.beds, makeBed(5, { footprint: first })] }
    expect(placed(again)).toEqual({ inside: true, clear: false, areaM2: 11.2 })
    expect(newBedFootprint(again)).not.toEqual(first)
  })

  it('turns a bed into a side strip where the middle is taken', () => {
    const plot = plotOf(rectangle(40 * FOOT_M, 25 * FOOT_M), [makeBed(1), makeBed(2), makeBed(3)])
    expect(roomy(pressed(plot, 4))).toEqual([true, true, true, true])
  })

  it('finds the room past three short beds on a plot narrower than 8 m', () => {
    const short = [1, 2, 3].map((index) =>
      makeBed(index, { footprint: polygonOf(rectangleRing(vec2(0, -6 + 3 * index), 7, 1.4)) }),
    )
    const plot = plotOf(rectangle(25 * FOOT_M, 40 * FOOT_M), short)
    expect(pressed(plot, 1)).toMatchObject([{ inside: true, clear: true }])
  })

  it('runs beds east to west where that costs less than a tenth of their size', () => {
    const plot = plotOf(rectangle(25 * FOOT_M, 40 * FOOT_M), [])
    expect(pressed(plot, 6)).toEqual(
      Array.from({ length: 6 }, () => ({ inside: true, clear: true, widthM: 7.62, depthM: 1.4 })),
    )
  })

  it('takes a little off a bed to fit three on a 20 by 15 ft plot', () => {
    const plot = plotOf(rectangle(20 * FOOT_M, 15 * FOOT_M), [])
    expect(roomy(pressed(plot, 3))).toEqual([true, true, true])
  })

  it('takes a tenth off a bed to fit beside one across the middle', () => {
    const plot = plotOf(rectangle(9, 4), [makeBed(1, { footprint: rectangle(8, 1.4) })])
    expect(pressed(plot, 1)).toMatchObject([{ inside: true, clear: true }])
  })

  it('keeps off a tree in the middle of a narrow plot', () => {
    const tree = { ...makeTree(1, rectangle(8.5, 3), 'south'), footprint: rectangle(1, 1) }
    const plot = { ...plotOf(rectangle(8.5, 3), []), obstructions: [tree] }
    expect(pressed(plot, 1)).toMatchObject([{ inside: true, clear: true }])
  })

  it.each([
    // a 7 by 3 m yard with a strip 1.2 m wide running 10 m north
    ['an L', 3, [vec2(0, 0), vec2(7, 0), vec2(7, 3), vec2(1.2, 3), vec2(1.2, 10), vec2(0, 10)]],
    // a 7 by 2.5 m yard with a path 1 m wide running north off its middle
    [
      'a T',
      2.5,
      [
        vec2(0, 0),
        vec2(7, 0),
        vec2(7, 2.5),
        vec2(4, 2.5),
        vec2(4, 9),
        vec2(3, 9),
        vec2(3, 2.5),
        vec2(0, 2.5),
      ],
    ],
  ])("lays the whole yard's length in %s, where the strip holds less", (_, yardTopM, ring) => {
    const footprint = newBedFootprint(plotOf(polygonOf(ring), []))
    expect(sidesOf(footprint)).toEqual({ widthM: 7, depthM: 1.4 })
    expect(extentOf([footprint.exterior]).maxYM).toBeLessThanOrEqual(yardTopM)
    expect(isInside(polygonOf(ring), footprint)).toBe(true)
  })

  it('finds a strip between two sides of the outline that only just holds the bed', () => {
    // a Z: the strip across its middle is 12 m long and 1.45 m deep, and neither of the strip's
    // sides is on the outline's box
    const zed = polygonOf([
      vec2(0, 0),
      vec2(3, 0),
      vec2(3, 4),
      vec2(12, 4),
      vec2(12, 10),
      vec2(9, 10),
      vec2(9, 5.45),
      vec2(0, 5.45),
    ])
    const footprint = newBedFootprint(plotOf(zed, []))
    expect(sidesOf(footprint)).toEqual({ widthM: 8, depthM: 1.4 })
    expect(isInside(zed, footprint)).toBe(true)
  })

  it("lays the row's own bed where nothing down to three tenths fits inside", () => {
    const strip = polygonOf(rectangleRing(vec2(0, 0), 20, 1.2, 45))
    expect(newBedFootprint(plotOf(strip, []))).toEqual(makeBed(1).footprint)
  })

  it('goes down to three tenths where nothing larger fits inside', () => {
    const strip = polygonOf(rectangleRing(vec2(0, 0), 20, 2.2, 45))
    expect(pressed(plotOf(strip, []), 1)).toEqual([
      { inside: true, clear: true, widthM: 2.4, depthM: 0.42 },
    ])
  })

  it('places the bed by the number it is named with', () => {
    const plot = plotOf(rectangle(32, 40), [makeBed(1), makeBed(2), makeBed(3)])
    const bed = makeBed(7, {}, plot)
    expect([bed.id, bed.label]).toEqual(['bed-7', 'Bed 7'])
    expect(bed.footprint).toEqual(makeBed(7).footprint)
  })

  it('turns the fourth bed north to south, a 0.5 m path from the three on the row', () => {
    const plot = plotOf(rectangle(40 * FOOT_M, 25 * FOOT_M), [makeBed(1), makeBed(2), makeBed(3)])
    expect(laid(plot, 1)).toEqual([{ widthM: 1.4, depthM: 7.62, xM: -5.2, yM: 0 }])
  })

  it("lays the first bed on an empty plot by the row's own spot", () => {
    const plot = plotOf(rectangle(25 * FOOT_M, 40 * FOOT_M), [])
    expect(laid(plot, 1)).toEqual([{ widthM: 7.62, depthM: 1.4, xM: 0, yM: -3 }])
  })

  it('lays a second usual bed 0.1 m from the first before a shorter one with a wider path', () => {
    expect(laid(plotOf(rectangle(12, 3), []), 2)).toEqual([
      { widthM: 8, depthM: 1.4, xM: 0, yM: -0.8 },
      { widthM: 8, depthM: 1.4, xM: 0, yM: 0.7 },
    ])
  })

  it('fills a 40 by 30 ft plot north to south at the sides, then between the rows', () => {
    const plot = plotOf(rectangle(40 * FOOT_M, 30 * FOOT_M), [makeBed(1), makeBed(2), makeBed(3)])
    expect(laid(plot, 4)).toEqual([
      // 0.5 m from the three on the row
      { widthM: 1.4, depthM: 8, xM: -5.2, yM: 0.57 },
      { widthM: 1.4, depthM: 8, xM: 5.2, yM: 0.57 },
      // 0.1 m from the rows either side
      { widthM: 8, depthM: 1.4, xM: 0, yM: 1.5 },
      { widthM: 8, depthM: 1.4, xM: 0, yM: -1.5 },
    ])
  })

  it('takes a long bed above a tree over a short one as wide as the usual bed', () => {
    const tree = { ...makeTree(1, rectangle(8.5, 3), 'south'), footprint: rectangle(1, 1) }
    const plot = { ...plotOf(rectangle(8.5, 3), []), obstructions: [tree] }
    expect(pressed(plot, 1)).toEqual([{ inside: true, clear: true, widthM: 5.6, depthM: 0.98 }])
  })

  it('takes the largest bed a shallow triangle holds', () => {
    const triangle = polygonOf([vec2(-6, 0), vec2(6, 0), vec2(0, 1.2)])
    expect(pressed(plotOf(triangle, []), 1)).toEqual([
      { inside: true, clear: true, widthM: 4.8, depthM: 0.72 },
    ])
  })

  it('takes the largest bed that fits beside one across the middle', () => {
    const plot = plotOf(rectangle(10, 3), [makeBed(1, { footprint: rectangle(8, 1.4) })])
    expect(pressed(plot, 1)).toEqual([{ inside: true, clear: true, widthM: 4, depthM: 0.7 }])
  })

  it('lays the bed that has to overlap east to west on a plot a little under a bed wide', () => {
    const plot = plotOf(rectangle(25 * FOOT_M, 40 * FOOT_M), [makeBed(1), makeBed(2), makeBed(3)])
    const over = pressed(plot, 8).find(({ clear }) => !clear)
    expect(over).toEqual({ inside: true, clear: false, widthM: 7.62, depthM: 1.4 })
  })

  it('tries two sizes together when one is nine tenths of the other or more', () => {
    // 7.2 m wide: east to west is 10.08 m², nine tenths of north to south's 11.2 m² exactly
    expect(laid(plotOf(rectangle(7.2, 12), []), 3)).toEqual([
      { widthM: 7.2, depthM: 1.4, xM: 0, yM: -3 },
      { widthM: 7.2, depthM: 1.4, xM: 0, yM: 0 },
      { widthM: 7.2, depthM: 1.4, xM: 0, yM: 3 },
    ])
    // 7.4 m wide: 10.36 m², inside the tenth
    expect(laid(plotOf(rectangle(7.4, 12), []), 1)).toEqual([
      { widthM: 7.4, depthM: 1.4, xM: 0, yM: -3 },
    ])
  })

  it('compares two areas in whole square millimeters', () => {
    // bars across a 7.2 m plot leave room for a bed at nine tenths only, either way. East to west
    // that's 8.1648 m², nine tenths of north to south's 9.072 m², and floats put it just under
    const bars = [-5.5, -3.2, -0.9, 1.4, 3.7, 5.75].map((yM, index) => ({
      ...makeTree(index + 1, rectangle(7.2, 12), 'south'),
      footprint: polygonOf(rectangleRing(vec2(0.65, yM), 5.9, index === 5 ? 0.5 : 1)),
    }))
    const plot = { ...plotOf(rectangle(7.2, 12), []), obstructions: bars }
    expect(laid(plot, 1)).toEqual([{ widthM: 6.48, depthM: 1.26, xM: 0, yM: -2.07 }])
  })

  it('reads a turned bed by its own outline', () => {
    // read by the box around it, the turned bed would leave no room for the usual one
    const turned = makeBed(1, { footprint: polygonOf(rectangleRing(vec2(0, 0), 8, 1.4, 30)) })
    const plot = plotOf(rectangle(10, 8), [turned])
    expect(pressed(plot, 1)).toEqual([{ inside: true, clear: true, widthM: 8, depthM: 1.4 }])
    expect(laid(plot, 1)).toEqual([{ widthM: 8, depthM: 1.4, xM: -1, yM: 3.3 }])
  })
})
