import { describe, expect, it } from 'bun:test'
import {
  RETAIL_PRICE_CAVEAT,
  RETAIL_PRICE_CENTS,
  RETAIL_PRICE_YEAR,
  retailPriceAt,
  TDWG_LEVEL3_TO_USPS,
  usStateOf,
} from './retail-price'

describe('usStateOf', () => {
  it('maps the TDWG level 3 codes onto the states EIA prices', () => {
    expect(usStateOf('MAS')).toBe('MA')
    expect(usStateOf('ARI')).toBe('AZ')
    // the District of Columbia is a botanical region of its own and a priced sector of its own
    expect(usStateOf('WDC')).toBe('DC')
    // two botanical regions, one state: the Aleutians are priced as Alaska because Alaska is
    // the only thing EIA prices them as
    expect(usStateOf('ASK')).toBe('AK')
    expect(usStateOf('ALU')).toBe('AK')
    expect(usStateOf('HAW')).toBe('HI')
    // the pair a transcription slip would swap
    expect(usStateOf('MSI')).toBe('MS')
    expect(usStateOf('MSO')).toBe('MO')
  })

  it('is null off the map', () => {
    expect(usStateOf('NOR')).toBeNull()
    expect(usStateOf('PUE')).toBeNull()
    expect(usStateOf(null)).toBeNull()
    expect(usStateOf('')).toBeNull()
    expect(usStateOf('mas')).toBeNull()
  })

  it('covers the fifty states and the District of Columbia, and nothing else', () => {
    const codes = new Set(Object.values(TDWG_LEVEL3_TO_USPS.value))
    expect(codes.size).toBe(51)
    expect(Object.keys(TDWG_LEVEL3_TO_USPS.value)).toHaveLength(52)
    for (const code of codes) expect(code).toMatch(/^[A-Z]{2}$/)
  })

  it('cites the geographical scheme the region code came from', () => {
    expect(TDWG_LEVEL3_TO_USPS.provenance).toBe('derived')
    expect(TDWG_LEVEL3_TO_USPS.citations).toEqual(['govaerts2021-wcvp'])
    expect(TDWG_LEVEL3_TO_USPS.derivation).toContain('TDWG')
  })
})

describe('RETAIL_PRICE_CENTS', () => {
  it('holds a price for every state the crosswalk reaches, and for no other', () => {
    const codes = [...new Set(Object.values(TDWG_LEVEL3_TO_USPS.value))]
    expect(Object.keys(RETAIL_PRICE_CENTS).sort()).toEqual(codes.sort())
    expect(codes).toHaveLength(51)
  })

  it('holds every price in cents per kilowatt-hour', () => {
    // dollars read as cents come out near 0.3, and cents read as dollars near 3,000
    for (const cents of Object.values(RETAIL_PRICE_CENTS)) {
      expect(cents).toBeGreaterThanOrEqual(3)
      expect(cents).toBeLessThanOrEqual(70)
    }
  })
})

describe('retailPriceAt', () => {
  it("prices a garden at its state's average, in dollars per kilowatt-hour", () => {
    const price = retailPriceAt('MAS')
    expect(price?.usdPerKwh.value).toBeCloseTo(Number(RETAIL_PRICE_CENTS.MA) / 100, 10)
    expect(price?.year).toBe(RETAIL_PRICE_YEAR)
    expect(price?.stateCode).toBe('MA')
    expect(price?.usdPerKwh.citations).toEqual(['eia-electric-power-monthly-5-6-a'])
    expect(price?.usdPerKwh.caveat).toBe(RETAIL_PRICE_CAVEAT)
  })

  it('has no price outside the United States', () => {
    expect(retailPriceAt('NOR')).toBeNull()
    expect(retailPriceAt(null)).toBeNull()
  })
})
