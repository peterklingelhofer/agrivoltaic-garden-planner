import { describe, expect, it } from 'bun:test'
import type { ArrayId, BedId } from '../types/ids'
import type { Fraction, Meters } from '../types/units'
import type { BedRain, DripCrossing } from '../types/water'
import { bedDripLine } from './bed-drip-line'

const crossing = (acrossRow: boolean): DripCrossing => ({
  arrayId: 'array-1' as ArrayId,
  rowIndex: 1,
  rowCount: 3,
  side: 'east',
  stripWidthM: 6.6 as Meters,
  acrossRow,
})

const rainWith = (crossings: readonly DripCrossing[]): BedRain => ({
  bedId: 'bed-a' as BedId,
  shelteredFraction: 0.4 as Fraction,
  dripMultiple: 0.9,
  crossings,
})

describe("the bed panel's line on where the rain lands", () => {
  it('says no panel sheds onto a bed that no row crosses', () => {
    expect(bedDripLine(rainWith([]))).toBe('No panel sheds its rain onto this bed')
    expect(bedDripLine(null)).toBe('No panel sheds its rain onto this bed')
  })

  it("names the bed's edge for a row that sheds along it", () => {
    expect(bedDripLine(rainWith([crossing(false)]))).toBe(
      "Row 2 of 3 sheds onto this bed's east edge: the rain that runs off its panels lands in a strip of ground there",
    )
  })

  it('names the strips that cross the bed for a row that sheds across it', () => {
    expect(bedDripLine(rainWith([crossing(true)]))).toBe(
      'Row 2 of 3 sheds across this bed: the rain that runs off the low end of each module lands in strips of ground that cross it',
    )
  })
})
