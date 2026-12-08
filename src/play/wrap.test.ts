import { describe, expect, it } from 'bun:test'
import { keepFigures } from './wrap'

describe("the page's line breaks", () => {
  it("breaks a line only where the shell's wrap would, keeping each figure with its words", () => {
    const nb = '\u00a0'
    expect(keepFigures('Beds 1, 2, 3, 4 and 6 want water.')).toBe(
      `Beds${nb}1,${nb}2,${nb}3,${nb}4${nb}and${nb}6${nb}want water.`,
    )
    expect(keepFigures('May 30: high 23 °C, low -4 °C, no rain.')).toBe(
      `May${nb}30: high${nb}23${nb}°C, low -4${nb}°C, no rain.`,
    )
    expect(keepFigures('Bed 1: sow arugula Mar 15, bok choy Apr 2')).toBe(
      `Bed${nb}1: sow arugula Mar${nb}15, bok choy Apr${nb}2`,
    )
    expect(keepFigures('Nothing needs you this morning.')).toBe('Nothing needs you this morning.')
  })
})
