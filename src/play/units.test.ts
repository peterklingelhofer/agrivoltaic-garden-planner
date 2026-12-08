import { describe, expect, it } from 'bun:test'
import { inUnit } from './units'

describe('the temperatures in the unit the player picks', () => {
  it('rewrites each Celsius reading in Fahrenheit, to the places the rules gave it', () => {
    expect(inUnit('May 30: high 23 °C, low -4 °C, no rain.', 'F')).toBe(
      'May 30: high 73 °F, low 25 °F, no rain.',
    )
    expect(inUnit('Frost tonight at -1.5 °C in Bed 2.', 'F')).toBe(
      'Frost tonight at 29.3 °F in Bed 2.',
    )
    expect(inUnit("1.11 times the typical year's degree-days above 10 °C", 'F')).toBe(
      "1.11 times the typical year's degree-days above 50 °F",
    )
    // -18 °C is -0.4 °F, which rounds to a zero with no sign
    expect(inUnit('high -18 °C', 'F')).toBe('high 0 °F')
  })

  it('leaves a line as the rules wrote it in Celsius', () => {
    expect(inUnit('May 30: high 23 °C, low -4 °C, no rain.', 'C')).toBe(
      'May 30: high 23 °C, low -4 °C, no rain.',
    )
  })
})
