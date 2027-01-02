import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'bun:test'
import { banded, interval } from '../../types/band'
import { arrayId, siteId } from '../../types/ids'
import type { PvArray } from '../../types/pv'
import type { Site } from '../../types/site'
import type {
  Celsius,
  Degrees,
  DegreesLatitude,
  DegreesLongitude,
  EpochMillis,
  Fraction,
  KilowattsAc,
  KilowattsDc,
  Meters,
  Millimeters,
  MillimetersPerYear,
  WattsPeak,
} from '../../types/units'
import type { TmySeries } from '../../types/weather'
import { resolveWeather } from '../decomposition'
import { irradianceInstants, observerFor, solarPositionSeries } from '../solar'
import { recordCoreCalls, sameInstants } from '../testkit'
import { DEFAULT_PV_CHAIN_OPTIONS, runAnnualChain } from './chain'
import { DEFAULT_DC_AC_RATIO, nameplateAcKw, pvwattsAc } from './inverter'
import {
  energyRatio,
  energyRatioMidpoint,
  REFERENCE_DC_AC_RATIO,
  REFERENCE_DEFINITION,
  REFERENCE_GROUND_COVER_RATIO,
  referenceArray,
  referenceTiltDeg,
  ROW_SHADING_CONTRIBUTION,
  rowShadingContribution,
} from './ler'
import { combinedLossFraction, PVWATTS_DEFAULT_LOSSES } from './losses'
import { pvEnergyReport } from './report'
import { PV_CHAIN_PROVENANCE } from './provenance'

const HOURS = 8760

const UTC_OFFSET_HOURS = -5

// synthetic clear-sky-ish TMY, its daylight window aligned to local solar time so the
// hours the SPA calls night aren't the hours this fixture calls noon
const weather = (): TmySeries => {
  const utcMillis = new Float64Array(HOURS)
  const ghiWM2 = new Float32Array(HOURS)
  const dniWM2 = new Float32Array(HOURS)
  const dhiWM2 = new Float32Array(HOURS)
  const start = Date.UTC(2021, 0, 1)
  for (let i = 0; i < HOURS; i += 1) {
    utcMillis[i] = start + i * 3_600_000
    const seasonal = 0.6 + 0.4 * Math.cos((2 * Math.PI * (Math.floor(i / 24) - 172)) / 365)
    const localHour = ((i % 24) + UTC_OFFSET_HOURS + 24) % 24
    const daylight = Math.max(0, Math.sin((Math.PI * (localHour - 6)) / 12))
    ghiWM2[i] = 950 * daylight * seasonal
    dniWM2[i] = 800 * daylight * seasonal
    dhiWM2[i] = 150 * daylight * seasonal
  }
  return {
    source: 'open-meteo',
    decomposition: 'passthrough',
    utcOffsetHours: UTC_OFFSET_HOURS,
    startUtcMillis: start as EpochMillis,
    utcMillis,
    irradianceOffsetMs: 0,
    ghiWM2,
    dniWM2,
    dhiWM2,
    dryBulbC: new Float32Array(HOURS).fill(12),
    dewPointC: new Float32Array(HOURS).fill(6),
    windSpeedMS: new Float32Array(HOURS).fill(2),
    pressureMb: new Float32Array(HOURS).fill(1013.25),
    provenance: {
      datasetLabel: 'synthetic-tmy',
      yearsCovered: [2021],
      license: 'CC0',
      attribution: 'test',
      retrievedUtcMillis: start as EpochMillis,
      isTypicalMeteorologicalYear: true,
    },
  }
}

const monthly = <T>(value: T): T[] => Array.from({ length: 12 }, () => value)

// every frost risk the same, since nothing here reads a season
const season = { base4C: 2600 as never, base10C: 1400 as never }

const site: Site = {
  id: siteId('site-1'),
  label: 'Amherst MA',
  location: { latitudeDeg: 42.37 as DegreesLatitude, longitudeDeg: -72.52 as DegreesLongitude },
  elevationM: 90 as Meters,
  timezone: 'America/New_York',
  timezoneBasis: 'upstream',
  utcOffsetHours: -5,
  koppenCode: 'Dfb',
  botanicalArea: null,
  hardiness: [],
  heatDaysAbove30C: 12,
  normals: {
    monthlyMeanTempC: monthly(12 as Celsius),
    monthlyMinTempC: monthly(4 as Celsius),
    monthlyMaxTempC: monthly(20 as Celsius),
    monthlyPrecipMm: monthly(90 as Millimeters),
    monthlyMeanDliMolM2Day: monthly(28),
    heatDaysAbove30C: 12,
    normalsPeriod: '1991-2020',
    source: 'open-meteo',
  },
  chill: {
    chillingHours: 1200 as never,
    utahChillUnits: 1000 as never,
    dynamicChillPortions: 60 as never,
    seasonStart: 305 as never,
    seasonEnd: 60 as never,
  },
  frost: [],
  seasonGdd: { 10: season, 20: season, 30: season, 40: season, 50: season },
  soil: {
    phUnits: 6.4,
    textureClass: 'loam',
    drainage: 'well',
    effectiveDepthM: 0.7 as Meters,
    organicMatterFraction: 0.05 as Fraction,
    sourceId: 'user',
  },
  waterLimitation: {
    index: 0.2 as Fraction,
    band: banded(interval(0.15 as Fraction, 0.25 as Fraction), 0.8, 'confidence', 'soil-water', []),
    aridityIndex: 1.4,
    referenceEtMm: 700 as MillimetersPerYear,
    rainfallMm: 985 as MillimetersPerYear,
    method: 'fao56-penman-monteith',
    fallbackReason: null,
    limited: false,
  },
}

// the shipped default array: 3 rows of 12 modules, 3.524 m collector on a 9 m pitch
const array: PvArray = {
  id: arrayId('array-1'),
  label: 'Array 1',
  geometry: {
    collectorWidthM: 3.524 as Meters,
    pitchM: 9 as Meters,
    rowLengthM: 13.6 as Meters,
    rowCount: 3,
    modulesPerRow: 12,
    clearanceHeightM: 2.5 as Meters,
    rowAzimuthDeg: 90 as Degrees,
    originM: { xM: 0 as Meters, yM: 0 as Meters },
  },
  tracker: { mode: 'fixed', tiltDeg: 25 as Degrees, surfaceAzimuthDeg: 180 as Degrees },
  module: {
    widthM: 1.134 as Meters,
    heightM: 1.762 as Meters,
    nameplateWp: 430 as WattsPeak,
    bifacialityFactor: 0.7 as Fraction,
    transmittanceFraction: 0 as Fraction,
    rearReflectance: 0.05 as Fraction,
    backsheet: 'glass-glass',
  },
  derived: {
    groundCoverRatio: 0.3916 as Fraction,
    projectedGroundCoverRatio: 0.3549 as Fraction,
    maxHeightM: 3.99 as Meters,
    nameplateDcKw: 30.96 as KilowattsDc,
    nameplateAcKw: 25.8 as KilowattsAc,
  },
}

const tmy = weather()
const position = solarPositionSeries(tmy.utcMillis, observerFor(site), 'nrel-spa')

describe('PVWatts v5 loss stack', () => {
  it('combines multiplicatively to the published 14.08%', () => {
    expect(combinedLossFraction(PVWATTS_DEFAULT_LOSSES)).toBeCloseTo(0.1408, 4)
  })

  it("labels the modeled shading line as the Rust core's default options do", () => {
    const shading = DEFAULT_PV_CHAIN_OPTIONS.losses.find((loss) => loss.component === 'shading')
    if (shading === undefined) throw new Error('no shading line')
    // the Rust twin holds the label as a whole literal, so neither side drifts alone
    const rust = readFileSync(
      `${import.meta.dir}/../../../crates/agv-agro/src/energy/options.rs`,
      'utf8',
    )
    expect(rust).toContain(`const SHADING_MODELED_LABEL: &str = "${shading.label}";`)
  })
})

describe('inverter', () => {
  it("clips at the AC rating and reports what it couldn't pass", () => {
    const rating = 10
    const { acKw, clippedKw } = pvwattsAc(rating * 2, rating)
    expect(acKw).toBeCloseTo(0.96 * rating, 6)
    expect(clippedKw).toBeGreaterThan(0)
  })

  it('derives an AC nameplate from the DC nameplate and the DC:AC ratio', () => {
    expect(nameplateAcKw(120 as KilowattsDc, DEFAULT_DC_AC_RATIO)).toBeCloseTo(100, 6)
  })
})

describe('annual chain', () => {
  const energy = runAnnualChain(
    array,
    tmy,
    position,
    DEFAULT_PV_CHAIN_OPTIONS,
    site.location.latitudeDeg,
  )

  it('produces a plausible specific yield and a self-consistent energy balance', () => {
    expect(energy.annualAcKwh).toBeGreaterThan(0)
    expect(energy.annualAcKwh).toBeLessThan(energy.annualDcKwh)
    expect(energy.specificYieldKwhPerKwp).toBeGreaterThan(600)
    expect(energy.specificYieldKwhPerKwp).toBeLessThan(2200)
    expect(energy.performanceRatio).toBeGreaterThan(0.5)
    expect(energy.performanceRatio).toBeLessThan(1)
  })

  it('rates AC below DC by the DC:AC ratio', () => {
    expect(energy.nameplateAcKw).toBeCloseTo(energy.nameplateDcKw / energy.dcAcRatio, 6)
  })

  /**
   * Perez is fitted against the sea-level air mass and DIRINT against the pressure-corrected one.
   * The chain recomputes the air mass from the zenith, so the pressure-corrected series can't
   * reach the transposition at all, and halving it must leave annual AC unchanged. For a site at
   * 1,800 m, handing Perez the pressure-corrected series reads sky diffuse about 1% high.
   * `docs/VALIDATION.md` section 1 has the measurement
   */
  it('ignores the pressure-corrected air mass, which belongs to the decomposition', () => {
    const thinAir = {
      ...position,
      absoluteAirMass: Float32Array.from(position.absoluteAirMass, (m) => m / 2),
    }
    const thin = runAnnualChain(
      array,
      tmy,
      thinAir,
      DEFAULT_PV_CHAIN_OPTIONS,
      site.location.latitudeDeg,
    )
    expect(thin.annualAcKwh).toBe(energy.annualAcKwh)
  })

  it('responds to tilt, pitch and tracking', () => {
    const flat = runAnnualChain(
      {
        ...array,
        tracker: { mode: 'fixed', tiltDeg: 0 as Degrees, surfaceAzimuthDeg: 180 as Degrees },
      },
      tmy,
      position,
      DEFAULT_PV_CHAIN_OPTIONS,
      site.location.latitudeDeg,
    )
    const tight = runAnnualChain(
      { ...array, geometry: { ...array.geometry, pitchM: 4.5 as Meters } },
      tmy,
      position,
      DEFAULT_PV_CHAIN_OPTIONS,
      site.location.latitudeDeg,
    )
    expect(flat.annualAcKwh).not.toBeCloseTo(energy.annualAcKwh, 0)
    expect(tight.rowShadingLossFraction).toBeGreaterThan(energy.rowShadingLossFraction)
  })

  it('clips only once the array is oversized against the inverter', () => {
    const oversized = runAnnualChain(
      array,
      tmy,
      position,
      {
        ...DEFAULT_PV_CHAIN_OPTIONS,
        dcAcRatio: 2 as typeof DEFAULT_PV_CHAIN_OPTIONS.dcAcRatio,
      },
      site.location.latitudeDeg,
    )
    expect(energy.clippingLossFraction).toBe(0)
    expect(oversized.clippingLossFraction).toBeGreaterThan(0)
    expect(oversized.annualAcKwh).toBeLessThan(energy.annualAcKwh)
  })

  it('gains from the rear side only when bifacial is on', () => {
    const mono = runAnnualChain(
      array,
      tmy,
      position,
      { ...DEFAULT_PV_CHAIN_OPTIONS, bifacial: false },
      site.location.latitudeDeg,
    )
    expect(energy.bifacialGainFraction).toBeGreaterThan(0)
    expect(mono.bifacialGainFraction).toBe(0)
  })

  /**
   * The module's own bifaciality, which `ArrayPanel` puts a slider on so a researcher with a
   * bifacial plot has somewhere to state it. Zero is a one-sided panel and the rear-side term
   * disappears. A higher factor is a bigger gain, monotonically
   */
  it('scales the rear-side gain with the module bifaciality the array carries', () => {
    const withFactor = (bifacialityFactor: number): number =>
      runAnnualChain(
        { ...array, module: { ...array.module, bifacialityFactor: bifacialityFactor as Fraction } },
        tmy,
        position,
        DEFAULT_PV_CHAIN_OPTIONS,
        site.location.latitudeDeg,
      ).bifacialGainFraction
    expect(withFactor(0)).toBe(0)
    expect(withFactor(0.9)).toBeGreaterThan(withFactor(0.5))
    expect(withFactor(0.5)).toBeGreaterThan(withFactor(0.2))
  })
})

describe('land equivalent ratio, electricity term', () => {
  const energies = [
    runAnnualChain(array, tmy, position, DEFAULT_PV_CHAIN_OPTIONS, site.location.latitudeDeg),
  ]
  const result = energyRatio(
    [array],
    energies,
    site.location.latitudeDeg,
    tmy,
    position,
    DEFAULT_PV_CHAIN_OPTIONS,
  )

  it('states its denominator', () => {
    expect(result.reference.definition).toBe(REFERENCE_DEFINITION)
    expect(result.reference.definition).toContain('Dupraz')
    expect(result.reference.groundCoverRatio).toBe(REFERENCE_GROUND_COVER_RATIO)
    expect(result.reference.annualAcKwhPerM2Land).toBeGreaterThan(0)
  })

  it('builds the sole-use reference on the same land with the same modules', () => {
    const reference = referenceArray(array, site.location.latitudeDeg)
    expect(reference.module).toBe(array.module)
    expect(reference.geometry.collectorWidthM / reference.geometry.pitchM).toBeCloseTo(
      REFERENCE_GROUND_COVER_RATIO,
      6,
    )
    expect(reference.tracker.mode).toBe('fixed')
    expect(referenceTiltDeg(site.location.latitudeDeg)).toBeCloseTo(35, 6)
  })

  it('sits near 1 for a default array whose GCR is close to the reference, and falls as it thins', () => {
    expect(result.ratio.interval.lower).toBeGreaterThan(0.7)
    expect(result.ratio.interval.upper).toBeLessThan(1.3)
    const wide = { ...array, geometry: { ...array.geometry, pitchM: 18 as Meters } }
    const sparse = energyRatio(
      [wide],
      [runAnnualChain(wide, tmy, position, DEFAULT_PV_CHAIN_OPTIONS, site.location.latitudeDeg)],
      site.location.latitudeDeg,
      tmy,
      position,
      DEFAULT_PV_CHAIN_OPTIONS,
    )
    expect(sparse.ratio.interval.upper).toBeLessThan(result.ratio.interval.lower)
  })

  const sapm = { ...DEFAULT_PV_CHAIN_OPTIONS, cellTemperatureModel: 'sapm' as const }

  it("carries each year's AC through the other cell-temperature model", () => {
    const [faiman] = energies
    const sandia = runAnnualChain(array, tmy, position, sapm, site.location.latitudeDeg)
    expect(faiman?.alternateAcKwh).toBe(sandia.annualAcKwh)
    expect(sandia.alternateAcKwh).toBe(faiman?.annualAcKwh)
    expect(sandia.annualAcKwh).not.toBe(faiman?.annualAcKwh)
  })

  it('measures the spread between the two models on the arrays and their references', () => {
    const midpoint = (options: typeof DEFAULT_PV_CHAIN_OPTIONS): number =>
      energyRatioMidpoint(
        [runAnnualChain(array, tmy, position, options, site.location.latitudeDeg)],
        [
          runAnnualChain(
            referenceArray(array, site.location.latitudeDeg),
            tmy,
            position,
            { ...options, dcAcRatio: REFERENCE_DC_AC_RATIO },
            site.location.latitudeDeg,
          ),
        ],
      )
    const faiman = midpoint(DEFAULT_PV_CHAIN_OPTIONS)
    expect(result.ratio.contributions[2]?.halfWidthFraction).toBe(
      (Math.abs(midpoint(sapm) - faiman) / (2 * faiman)) as Fraction,
    )
  })

  // each year brings its own other model, so the ratio runs the reference arrays alone
  it('runs the chain once, for the reference array', async () => {
    const calls = await recordCoreCalls(() =>
      energyRatio(
        [array],
        energies,
        site.location.latitudeDeg,
        tmy,
        position,
        DEFAULT_PV_CHAIN_OPTIONS,
      ),
    )
    expect(calls.chainHoursAt).toHaveLength(1)
  })

  it('explains its own width with named contributions', () => {
    expect(result.ratio.contributions.length).toBeGreaterThanOrEqual(3)
    for (const contribution of result.ratio.contributions) {
      expect(contribution.note.length).toBeGreaterThan(20)
      expect(contribution.halfWidthFraction).toBeGreaterThanOrEqual(0)
    }
    expect(result.ratio.interval.upper).toBeGreaterThan(result.ratio.interval.lower)
  })

  // pure: the note reads the trackers and runs no year
  it('adds the bypass-diode sentence to the row shading note for a dual-axis array only', () => {
    const dual: PvArray = {
      ...array,
      tracker: { mode: 'dual-axis', maxRotationDeg: 60 as Degrees, minElevationDeg: 5 as Degrees },
    }
    // the fixed array's ratio carries the constant itself
    expect(result.ratio.contributions).toContain(ROW_SHADING_CONTRIBUTION)
    expect(rowShadingContribution([array])).toBe(ROW_SHADING_CONTRIBUTION)
    // one dual-axis array in the plot is enough, and the band and its source stay the same
    for (const arrays of [[dual], [array, dual]]) {
      const longer = rowShadingContribution(arrays)
      expect(longer.note).toBe(
        `${ROW_SHADING_CONTRIBUTION.note}. For a dual-axis array the bypass-diode rule moves the year by far more than this band, which carries the rows' error only`,
      )
      expect(longer.note.endsWith('.')).toBe(false)
      expect(longer.halfWidthFraction).toBe(ROW_SHADING_CONTRIBUTION.halfWidthFraction)
      expect(longer.source).toBe(ROW_SHADING_CONTRIBUTION.source)
    }
    // the Rust twin holds the same two strings as whole literals, so neither side drifts alone
    const rust = readFileSync(
      `${import.meta.dir}/../../../crates/agv-agro/src/energy/ler.rs`,
      'utf8',
    )
    expect(rust).toContain(`"${ROW_SHADING_CONTRIBUTION.note}"`)
    expect(rust).toContain(
      `"{note}. For a dual-axis array the bypass-diode rule moves the year by far more than this band, which carries the rows' error only"`,
    )
  })
})

describe('energy report', () => {
  const report = pvEnergyReport(site, [array], tmy)

  it('reads the sun, and carries each hour, at the moment its irradiance stands for', async () => {
    const halfAnHourIn: TmySeries = { ...tmy, irradianceOffsetMs: 1_800_000 }
    const instants = irradianceInstants(halfAnHourIn)
    const calls = await recordCoreCalls(() => pvEnergyReport(site, [array], halfAnHourIn))

    expect(calls.sunAt.some((asked) => sameInstants(asked, instants))).toBe(true)
    expect(calls.sunAt.some((asked) => sameInstants(asked, tmy.utcMillis))).toBe(false)
    // the array's chain and the reference array's, each hour at the same instant its sun was read at
    expect(calls.chainHoursAt.length).toBeGreaterThanOrEqual(2)
    for (const hours of calls.chainHoursAt) expect(sameInstants(hours, instants)).toBe(true)
  })

  it('reads the series the light bake reads, closed at the sun of the moment each row stands for', async () => {
    // a PVGIS year: its beam was derived at another sun than the one its irradiance stands at
    const pvgis: TmySeries = {
      ...tmy,
      source: 'pvgis-sarah3',
      irradianceOffsetMs: 1_800_000,
      closureComponent: 'beam',
    }
    const sun = solarPositionSeries(irradianceInstants(pvgis), observerFor(site), 'nrel-spa')
    const closed = resolveWeather(pvgis, sun)
    const annualAc = (series: TmySeries): number =>
      runAnnualChain(array, series, sun, DEFAULT_PV_CHAIN_OPTIONS, site.location.latitudeDeg)
        .annualAcKwh

    const calls = await recordCoreCalls(() => pvEnergyReport(site, [array], pvgis))
    // the split is read at the instants, once, and the chain reads what it returned
    expect(calls.decomposedAt).toHaveLength(1)
    expect(sameInstants(calls.decomposedAt[0] ?? [], irradianceInstants(pvgis))).toBe(true)
    const energy = pvEnergyReport(site, [array], pvgis).arrays[0]?.annualAcKwh
    expect(energy).toBe(annualAc(closed))
    // and the series as its source gave it comes to another figure, as does the diffuse closure
    expect(energy).not.toBe(annualAc(pvgis))
    expect(
      pvEnergyReport(site, [array], { ...pvgis, closureComponent: undefined }).annualAcKwh,
    ).not.toBe(energy)
  })

  it('rolls the plot up with an AC nameplate and a loss stack', () => {
    expect(report.nameplateAcKw).toBeCloseTo(report.nameplateDcKw / report.dcAcRatio, 6)
    expect(report.losses).toBe(DEFAULT_PV_CHAIN_OPTIONS.losses)
    expect(report.systemLossFraction).toBeGreaterThan(0)
    expect(report.annualAcKwhPerM2Land).toBeGreaterThan(0)
  })

  it('carries the provenance of every model stage', () => {
    expect(report.provenance).toBe(PV_CHAIN_PROVENANCE)
    for (const entry of report.provenance) expect(entry.citations.length).toBeGreaterThan(0)
  })
})

/**
 * The energy panel prints every line of `PV_CHAIN_PROVENANCE` to a grower, so a stale sentence in
 * it is a stale sentence on screen. So no entry may say its primary reference is "not yet in
 * docs/CITATIONS.csl.json", and every one has to name a real citekey
 */
describe('what the chain says about its own sources', () => {
  it('names a real citekey for every stage, with no surrogate standing in for a missing one', () => {
    for (const entry of PV_CHAIN_PROVENANCE) {
      expect(entry.citations.length, entry.value).toBeGreaterThan(0)
      expect(`${entry.value} ${entry.caveat ?? ''}`, entry.value).not.toMatch(
        /not yet in|no citekey|missing primary/i,
      )
    }
  })

  it('covers every stage the chain actually runs, the ground included', () => {
    // every stage of this chain is a model that computes its own figure, which is the whole
    // reason each one names what it computed as well as what it read
    const models = PV_CHAIN_PROVENANCE.map((entry) =>
      entry.provenance === 'computed' ? entry.model : null,
    )
    for (const stage of [
      'faiman-2008',
      'pvwatts-v5-dc',
      'pvwatts-v5-inverter',
      'pvwatts-v5-losses',
      'infinite-sheds-both-faces',
      'pvwatts-v5-module-cover',
      'martinez-shaded-blocks',
      'ground-cover-albedo-with-seasonal-snow',
    ]) {
      expect(models, stage).toContain(stage)
    }
  })
})
