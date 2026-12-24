import { citedDerived, citedVerbatim } from '../types/cited'
import type { DerivedCited } from '../types/cited'
import type { RetailPrice } from '../types/economy'
import { WGSRPD_ATTRIBUTION } from './static-layers'

/**
 * `RetailPrice` is declared in `src/types/economy.ts`, because a season report carries the price
 * it was valued at and `src/types` is the only layer a report may name. Re-exported here so the
 * prices and their shape are found together
 */
export type { RetailPrice }

export const EIA_ATTRIBUTION =
  'U.S. Energy Information Administration, Electricity Data Browser, average retail price of electricity, residential, annual'

/** The half of the caveat that holds for any retail price, a typed tariff included */
export const EXPORT_CAVEAT =
  'A retail price is what a kilowatt-hour costs to buy. An exported kilowatt-hour earns less under net metering caps, time-of-use rates and export tariffs. None of those three is modeled in this app, so a year’s electricity value assumes every kilowatt-hour generated displaces one that would have been bought'

export const RETAIL_PRICE_CAVEAT = `${EXPORT_CAVEAT}. The figure is a state-wide, year-long average, and no household is billed at exactly that rate`

/**
 * The site’s botanical region to the state EIA prices, and the two places that is not one to one.
 *
 * `botanicalArea` is a TDWG level 3 code sampled from the shipped WGSRPD grid, which is the only
 * region this app knows a site by. EIA keys its series by USPS state code. Every entry below was
 * checked line by line against the WGSRPD edition 2 level 3 table (`tblLevel3.txt` in the
 * tdwg/wgsrpd repository), which is where the codes and their area names come from.
 *
 * Four entries are worth naming because they're not simply "the state of the same name":
 * `ASK` and `ALU` are Alaska and the Aleutian Is., two botanical regions inside one state.
 * `WDC` is the District of Columbia, which EIA prices as `DC` alongside the fifty states.
 * `HAW` is the whole Hawaiian chain, whose level 4 rows are Hawaiian Is. (US-HI) plus Johnston
 * and Midway, so mapping it to `HI` prices the inhabited part and quietly ignores two
 * uninhabited outlying islands. Every code outside this table, US territories included,
 * resolves to null: no price is better than a neighboring state’s
 */
export const TDWG_LEVEL3_TO_USPS: DerivedCited<Readonly<Record<string, string>>> = citedDerived(
  {
    ALA: 'AL',
    ALU: 'AK',
    ARI: 'AZ',
    ARK: 'AR',
    ASK: 'AK',
    CAL: 'CA',
    CNT: 'CT',
    COL: 'CO',
    DEL: 'DE',
    FLA: 'FL',
    GEO: 'GA',
    HAW: 'HI',
    IDA: 'ID',
    ILL: 'IL',
    INI: 'IN',
    IOW: 'IA',
    KAN: 'KS',
    KTY: 'KY',
    LOU: 'LA',
    MAI: 'ME',
    MAS: 'MA',
    MIC: 'MI',
    MIN: 'MN',
    MNT: 'MT',
    MRY: 'MD',
    MSI: 'MS',
    MSO: 'MO',
    NCA: 'NC',
    NDA: 'ND',
    NEB: 'NE',
    NEV: 'NV',
    NWH: 'NH',
    NWJ: 'NJ',
    NWM: 'NM',
    NWY: 'NY',
    OHI: 'OH',
    OKL: 'OK',
    ORE: 'OR',
    PEN: 'PA',
    RHO: 'RI',
    SCA: 'SC',
    SDA: 'SD',
    TEN: 'TN',
    TEX: 'TX',
    UTA: 'UT',
    VER: 'VT',
    VRG: 'VA',
    WAS: 'WA',
    WDC: 'DC',
    WIS: 'WI',
    WVA: 'WV',
    WYO: 'WY',
  },
  'B',
  ['govaerts2021-wcvp'],
  `Each TDWG level 3 area name in ${WGSRPD_ATTRIBUTION} was read off the published level 3 table and paired with the USPS code of the state it names, the codes themselves are published nowhere in that table`,
  'A geographical crosswalk between two code systems. It covers the fifty states and the District of Columbia only, and it says nothing about whether a botanical region and a state share a boundary: ASK and ALU are two regions of one state, and HAW is a chain whose outlying islands lie outside Hawaii',
)

/** null for everywhere the crosswalk doesn't reach, which is every country except the US */
export const usStateOf = (botanicalArea: string | null): string | null =>
  botanicalArea === null ? null : (TDWG_LEVEL3_TO_USPS.value[botanicalArea] ?? null)

/** The year every price below is the average of */
export const RETAIL_PRICE_YEAR = 2025

/**
 * What a residential kilowatt-hour cost on average over that year, in US cents, by USPS state code.
 *
 * Read on 2026-12-23 off the EIA's Electricity Data Browser, series `ELEC.PRICE.<state>-RES.A`:
 * https://www.eia.gov/electricity/data/browser/#/topic/7?agg=0,1&geo=vvvvvvvvvvvvo&endsec=8&freq=A
 * The final figures for a year come out in October of the next one, so this table is read again
 * once a year. The app carries it so that no service has to answer before a year can be valued
 */
export const RETAIL_PRICE_CENTS: Readonly<Record<string, number>> = {
  AK: 26.11,
  AL: 16.09,
  AR: 12.87,
  AZ: 15.26,
  CA: 31.35,
  CO: 15.69,
  CT: 29.31,
  DC: 21.92,
  DE: 17.15,
  FL: 15.21,
  GA: 14.74,
  HI: 40.4,
  IA: 13.62,
  ID: 11.83,
  IL: 17.67,
  IN: 15.96,
  KS: 14.44,
  KY: 13.13,
  LA: 12.52,
  MA: 30.41,
  MD: 19.53,
  ME: 27.69,
  MI: 20.03,
  MN: 15.83,
  MO: 13.3,
  MS: 14.03,
  MT: 12.99,
  NC: 14,
  ND: 11.82,
  NE: 12.05,
  NH: 24.53,
  NJ: 22.48,
  NM: 14.85,
  NV: 13.26,
  NY: 26.39,
  OH: 16.9,
  OK: 13.21,
  OR: 15.46,
  PA: 19.29,
  RI: 29.48,
  SC: 15.12,
  SD: 13.32,
  TN: 13.22,
  TX: 15.4,
  UT: 13.02,
  VA: 15.28,
  VT: 22.79,
  WA: 13.17,
  WI: 18.08,
  WV: 15.39,
  WY: 13.37,
}

const CENTS_PER_DOLLAR = 100

/**
 * The residential retail price at a site's botanical region, or null outside the United States.
 *
 * Null is a supported answer everywhere. There's no free per-country series with this coverage, so
 * the honest answer off the US grid is no price, and never a borrowed one
 */
export const retailPriceAt = (botanicalArea: string | null): RetailPrice | null => {
  const stateCode = usStateOf(botanicalArea)
  const cents = stateCode === null ? undefined : RETAIL_PRICE_CENTS[stateCode]
  if (stateCode === null || cents === undefined) return null
  return {
    usdPerKwh: citedVerbatim(
      cents / CENTS_PER_DOLLAR,
      'B',
      ['eia-electric-power-monthly-5-6-a'],
      RETAIL_PRICE_CAVEAT,
    ),
    stateCode,
    year: RETAIL_PRICE_YEAR,
    sourceLabel: EIA_ATTRIBUTION,
  }
}
