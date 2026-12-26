import { DEFAULT_WILDLIFE } from './defaults'
import { describe, expect, it } from 'bun:test'
import { vi } from '../../test/vi'
import { assertBanded, POINT_ESTIMATE_REFUSED } from '../ui/format'
import { banded, interval } from '../types/band'
import type { Bed, GardenPlot, Planting } from '../types/garden'
import { bedId, cropId, plantingId } from '../types/ids'
import { SCHEMA_VERSION } from '../types/persist'
import type { PvArray, SingleAxisTracking } from '../types/pv'
import { dayOfYear, degrees, epochMillis, fraction, meters, type Fraction } from '../types/units'
import { makeArray, makeBed, makeHouse, makePlot, makeTree } from './defaults'
import { DEFAULT_WIZARD_ANSWERS } from './onboarding'
import {
  debounce,
  decodeDesign,
  defaultDesign,
  designBytes,
  detectStorage,
  encodeDesign,
  isQuotaError,
  loadDesign,
  migrateDesign,
  MIGRATIONS,
  PERSISTED_KEYS,
  removeDesign,
  repairedMessage,
  sameDesign,
  snapshotDesign,
  STORAGE_KEY,
  STORAGE_QUOTA,
  STORAGE_UNAVAILABLE,
  writeDesign,
  type PersistedDesign,
  type StorageLike,
} from './persist'

/* ------------------------------- test fixtures -------------------------------- */

const memoryStorage = (): StorageLike & { readonly items: Map<string, string> } => {
  const items = new Map<string, string>()
  return {
    items,
    getItem: (key) => items.get(key) ?? null,
    setItem: (key, value) => {
      items.set(key, value)
    },
    removeItem: (key) => {
      items.delete(key)
    },
  }
}

const throwingStorage = (error: unknown): StorageLike => ({
  getItem: () => null,
  setItem: () => {
    throw error
  },
  removeItem: () => undefined,
})

const planting = (bed: Bed, crop: string, sow: number): Planting => ({
  id: plantingId(`${bed.id}-${crop}`),
  bedId: bed.id,
  cropId: cropId(crop),
  cultivarId: null,
  role: 'target-crop',
  tier: 'herb-ground',
  sowDay: dayOfYear(sow),
  harvestStartDay: dayOfYear(sow + 60),
  harvestEndDay: dayOfYear(sow + 90),
  plantCount: 24,
})

/** A plot a grower would actually have: two arrays, four beds and plantings in each */
const realisticPlot = (): GardenPlot => {
  const base = makePlot()
  const beds = [...base.beds, makeBed(4)].map((bed) => ({
    ...bed,
    plantings: [planting(bed, 'lettuce', 110), planting(bed, 'bush-bean', 140)],
  }))
  return { ...base, beds, arrays: [...base.arrays, makeArray(2)] }
}

const realisticDesign = (): PersistedDesign => ({
  ...defaultDesign(),
  plot: realisticPlot(),
  selectedBedId: bedId('bed-2'),
  preferences: {
    entries: [{ cropId: cropId('lettuce'), kind: 'prefer', weight: 0.8 as Fraction }],
    influence: 0.3 as Fraction,
  },
  overlay: { visible: false, slice: 7, channel: 'rsr', opacity: 0.4 },
  imageryEnabled: true,
  // not both defaults, so the round trip is asked to carry an answer
  wildlife: { favorNative: false, favorPollinators: true },
  // and the same for the answers and the open step: what was said, and where they were reading
  answers: {
    ...DEFAULT_WIZARD_ANSWERS,
    ambition: 'fruiting-and-berries',
    surroundingsShadePercent: 45,
    mounting: 'ground-rows',
    maxHeightM: meters(2.4),
    irrigationAvailable: false,
    experience: 'experienced',
  },
  sidebarStep: 'plants',
})

const AT = epochMillis(1_720_000_000_000)

const roundTrip = (design: PersistedDesign): PersistedDesign => {
  const storage = memoryStorage()
  writeDesign(storage, design, AT)
  const loaded = loadDesign(storage)
  expect(loaded.status.outcome).toBe('restored')
  expect(loaded.design).not.toBeNull()
  return loaded.design as PersistedDesign
}

/* ---------------------------------- the tests ---------------------------------- */

describe('what is persisted', () => {
  it('writes every persisted slice and not one derived one', () => {
    const storage = memoryStorage()
    writeDesign(storage, realisticDesign(), AT)
    const payload = JSON.parse(storage.items.get(STORAGE_KEY) ?? '') as {
      version: number
      design: Record<string, unknown>
    }
    expect(payload.version).toBe(SCHEMA_VERSION)
    expect(Object.keys(payload.design).sort()).toEqual([...PERSISTED_KEYS].sort())
    for (const derived of [
      'raster',
      'weather',
      'site',
      'energy',
      'sets',
      'calendars',
      'suggestions',
      'surface',
      'bedLight',
      'compliance',
      'catalog',
      'progress',
      'draft',
      'dragging',
      'mode',
    ]) {
      expect(payload.design[derived], `${derived} must not be persisted`).toBeUndefined()
    }
  })

  it('restores the plot, its beds, its arrays and their plantings unchanged', () => {
    const design = realisticDesign()
    const back = roundTrip(design)
    expect(back.plot?.beds.length).toBe(4)
    expect(back.plot?.arrays.length).toBe(2)
    expect(back.plot?.beds.map((bed) => bed.plantings.length)).toEqual([2, 2, 2, 2])
    expect(back.plot).toEqual(design.plot)
  })

  it('restores a soil depth the gardener typed', () => {
    const design = realisticDesign()
    const plot = design.plot as GardenPlot
    const beds = plot.beds.map((bed) => ({
      ...bed,
      soil: { ...bed.soil, effectiveDepthM: meters(1.4) },
    }))
    const back = roundTrip({ ...design, plot: { ...plot, beds } })
    expect(back.plot?.beds.map((bed) => bed.soil.effectiveDepthM)).toEqual([1.4, 1.4, 1.4, 1.4])
  })

  it('restores a house drawn on the ground unchanged', () => {
    const design = realisticDesign()
    const plot = design.plot as GardenPlot
    const house = makeHouse(1, plot.boundary, 'south')
    const withHouse = { ...design, plot: { ...plot, obstructions: [house] } }
    const back = roundTrip(withHouse)
    expect(back.plot?.obstructions).toEqual([house])
  })

  it('restores a tree drawn on the ground unchanged', () => {
    const design = realisticDesign()
    const plot = design.plot as GardenPlot
    const tree = makeTree(1, plot.boundary, 'south')
    const withTree = { ...design, plot: { ...plot, obstructions: [tree] } }
    const back = roundTrip(withTree)
    expect(back.plot?.obstructions).toEqual([tree])
  })

  it('restores the location, preferences, weights and durable UI choices', () => {
    const design = realisticDesign()
    const back = roundTrip(design)
    for (const key of PERSISTED_KEYS) expect(back[key], key).toEqual(design[key])
  })

  /**
   * A reload that remembered the plot but forgot that its grower had said "mostly food" and was
   * reading the plants step would look like the app forgetting, so both are written with the design
   */
  it('restores the answers and the open step, so a reload lands where the grower was', () => {
    const design = realisticDesign()
    const back = roundTrip(design)
    expect(back.answers).toEqual(design.answers)
    expect(back.answers.ambition).toBe('fruiting-and-berries')
    expect(back.answers.maxHeightM).toBe(2.4)
    expect(back.sidebarStep).toBe('plants')
  })

  /**
   * A plot sized in feet should read its feet back on the visit that follows, and every other
   * length field in the sidebar follows the same stored choice
   */
  it('restores the length unit exactly as chosen', () => {
    expect(roundTrip(realisticDesign()).lengthUnit).toBe('m')
    expect(roundTrip({ ...realisticDesign(), lengthUnit: 'ft' }).lengthUnit).toBe('ft')
  })

  it('drops a half-read set of answers, or a step this build has no such step for', () => {
    const design = realisticDesign()
    const storage = memoryStorage()
    writeDesign(
      storage,
      {
        ...design,
        answers: { ...design.answers, mounting: 'on-the-roof' } as unknown as typeof design.answers,
        sidebarStep: 'pairs' as unknown as typeof design.sidebarStep,
      },
      AT,
    )
    const loaded = loadDesign(storage)
    expect(loaded.status.outcome).toBe('repaired')
    expect(loaded.design?.answers).toEqual(DEFAULT_WIZARD_ANSWERS)
    expect(loaded.design?.sidebarStep).toBe('place')
  })

  /** The step holds a typed figure to 0 to 100, so a stored one past either end didn't come from it */
  it('drops a set of answers whose shade figure is out of range or not a number', () => {
    for (const figure of [150, -5, '45']) {
      const design = realisticDesign()
      const storage = memoryStorage()
      writeDesign(
        storage,
        {
          ...design,
          answers: {
            ...design.answers,
            surroundingsShadePercent: figure,
          } as unknown as typeof design.answers,
        },
        AT,
      )
      const loaded = loadDesign(storage)
      expect(loaded.status.outcome, String(figure)).toBe('repaired')
      expect(loaded.design?.answers, String(figure)).toEqual(DEFAULT_WIZARD_ANSWERS)
    }
  })

  it('opens a row as long as its panels, whatever length was stored', () => {
    const design = realisticDesign()
    const plot = design.plot as GardenPlot
    const storage = memoryStorage()
    // a garden saved when the length was a number of its own: 20 panels beside 13.6 m of row
    writeDesign(
      storage,
      {
        ...design,
        plot: {
          ...plot,
          arrays: plot.arrays.map((array) => ({
            ...array,
            geometry: { ...array.geometry, modulesPerRow: 20, rowLengthM: meters(13.6) },
          })),
        },
      },
      AT,
    )
    const back = (loadDesign(storage).design as PersistedDesign).plot?.arrays[0]
    expect(back?.geometry.rowLengthM).toBeCloseTo(20 * (back?.module.widthM ?? 0), 9)
  })

  it('recomputes bed area and array metrics, whatever the stored ones say', () => {
    const design = realisticDesign()
    const plot = design.plot as GardenPlot
    const storage = memoryStorage()
    // a payload whose derived numbers disagree with its geometry, as a changed derivation
    // would leave behind
    writeDesign(
      storage,
      {
        ...design,
        plot: {
          ...plot,
          beds: plot.beds.map((bed) => ({ ...bed, areaM2: 9999 as Bed['areaM2'] })),
          arrays: plot.arrays.map((array) => ({
            ...array,
            derived: { ...array.derived, groundCoverRatio: 9999 as never },
          })),
        },
      },
      AT,
    )
    const back = loadDesign(storage).design as PersistedDesign
    expect(back.plot?.beds[0]?.areaM2).toBeCloseTo(plot.beds[0]?.areaM2 ?? 0, 6)
    expect(back.plot?.arrays[0]?.derived.groundCoverRatio).toBeCloseTo(
      plot.arrays[0]?.derived.groundCoverRatio ?? 0,
      6,
    )
  })

  it('reads a bed saved as None but still flagged watered as unwatered', () => {
    const design = realisticDesign()
    const plot = design.plot as GardenPlot
    const storage = memoryStorage()
    // what the bed panel wrote before the flag and the depth followed the method
    writeDesign(
      storage,
      {
        ...design,
        plot: {
          ...plot,
          beds: plot.beds.map((bed) => ({
            ...bed,
            irrigation: {
              method: 'none',
              available: true,
              appliedMmPerYear: 180 as Bed['irrigation']['appliedMmPerYear'],
            },
          })),
        },
      },
      AT,
    )
    const back = loadDesign(storage).design as PersistedDesign
    expect(back.plot?.beds[0]?.irrigation).toEqual({
      method: 'none',
      available: false,
      appliedMmPerYear: 0,
    })
  })

  it('lifts a saved tracker to its floor, whatever height and spacing were stored', () => {
    const design = realisticDesign()
    const plot = design.plot as GardenPlot
    const base = makeArray(1)
    // a payload with the axis near the ground and the rows closer together than they are wide
    const stored: PvArray = {
      ...base,
      geometry: { ...base.geometry, clearanceHeightM: meters(0.5), pitchM: meters(1) },
      tracker: {
        mode: 'single-axis-horizontal-ns',
        axisTiltDeg: degrees(0),
        axisAzimuthDeg: degrees(180),
        maxRotationDeg: degrees(55),
        backtracking: true,
        // the plane stands on the axis here. The panels above it have tests of their own below
        panelsAboveAxisM: meters(0),
      },
    }
    const back = roundTrip({ ...design, plot: { ...plot, arrays: [stored] } })
    const geometry = back.plot?.arrays[0]?.geometry
    expect(geometry?.clearanceHeightM).toBeCloseTo(
      (base.geometry.collectorWidthM / 2) * Math.sin((55 * Math.PI) / 180),
      9,
    )
    expect(geometry?.pitchM).toBe(base.geometry.collectorWidthM)
  })

  it('reads a tracker saved before the backtracking flag as backtracking, and keeps an off one off', () => {
    const design = realisticDesign()
    const plot = design.plot as GardenPlot
    const tracker: SingleAxisTracking = {
      mode: 'single-axis-horizontal-ns',
      axisTiltDeg: degrees(0),
      axisAzimuthDeg: degrees(180),
      maxRotationDeg: degrees(55),
      backtracking: true,
    }
    // what an older build wrote: the same tracker with no backtracking key at all
    const { backtracking: _flag, ...older } = tracker
    const arrays = [
      makeArray(1, { tracker: older as PvArray['tracker'] }),
      makeArray(2, { tracker: { ...tracker, backtracking: false } }),
    ]
    const back = roundTrip({ ...design, plot: { ...plot, arrays } })
    const flags = (back.plot?.arrays ?? []).map((array) =>
      array.tracker.mode === 'single-axis-horizontal-ns' ? array.tracker.backtracking : null,
    )
    expect(flags).toEqual([true, false])
  })

  it('leaves brands intact, because a brand is a phantom type with no runtime key', () => {
    const design = realisticDesign()
    const back = roundTrip(design)
    const bed = back.plot?.beds[0]
    expect(typeof bed?.raisedHeightM).toBe('number')
    expect(bed?.raisedHeightM).toBe(design.plot?.beds[0]?.raisedHeightM)
    expect(typeof bed?.id).toBe('string')
    // nothing but the primitive is serialized, so nothing about the brand can be lost
    expect(JSON.parse(JSON.stringify({ m: meters(1.5), f: fraction(0.25) }))).toEqual({
      m: 1.5,
      f: 0.25,
    })
  })
})

/**
 * Decision Record 7 territory. `assertBanded` throws for a value that crossed a JSON
 * boundary and lost its shape, so the rule here is: persist no `Banded<T>` at all. The
 * scan proves the payload holds none, and the control proves the scan can see one
 */
describe('bands never enter the payload', () => {
  const bandLike = (value: unknown): boolean => {
    if (Array.isArray(value)) return value.some(bandLike)
    if (typeof value !== 'object' || value === null) return false
    const record = value as Record<string, unknown>
    const bounds = record.interval as Record<string, unknown> | undefined
    if (typeof bounds?.lower === 'number' && typeof bounds.upper === 'number') return true
    return Object.values(record).some(bandLike)
  }

  const sampleBand = banded(
    interval(0.1 as Fraction, 0.4 as Fraction),
    0.9,
    'confidence',
    'crop-response',
    [],
  )

  it('finds no band anywhere in a realistic payload', () => {
    const payload = JSON.parse(encodeDesign(realisticDesign(), AT)) as unknown
    expect(bandLike(payload)).toBe(false)
  })

  it('would find one if a band were ever added, and such a band does survive JSON', () => {
    expect(bandLike({ design: { deep: [{ band: sampleBand }] } })).toBe(true)
    // so the exclusion is a decision about size and staleness alone: a band that
    // was persisted would rehydrate as a real band
    const crossed = JSON.parse(JSON.stringify(sampleBand)) as typeof sampleBand
    expect(() => assertBanded(crossed)).not.toThrow()
    expect(assertBanded(crossed).interval.upper).toBeCloseTo(0.4, 12)
    // and the thing it refuses is exactly what a point estimate looks like after JSON
    expect(() => assertBanded(0.25 as never)).toThrow(POINT_ESTIMATE_REFUSED)
  })
})

describe('the notice for stored fields that could not be read', () => {
  it('counts one in the singular and more in the plural', () => {
    const [first, second] = PERSISTED_KEYS
    expect(repairedMessage([first])).toBe(
      `Restored the design saved in this browser, but 1 stored field couldn't be read and was reset to its default: ${first}`,
    )
    expect(repairedMessage([first, second])).toBe(
      `Restored the design saved in this browser, but 2 stored fields couldn't be read and were reset to their defaults: ${first}, ${second}`,
    )
  })
})

describe('schema version', () => {
  const envelope = (version: unknown): string =>
    JSON.stringify({ version, savedAtUtcMillis: AT, design: realisticDesign() })

  const loadedFrom = (raw: string): ReturnType<typeof loadDesign> => {
    const storage = memoryStorage()
    storage.items.set(STORAGE_KEY, raw)
    return loadDesign(storage)
  }

  it('walks a payload of the current version through untouched', () => {
    expect(migrateDesign(SCHEMA_VERSION, { a: 1 })).toEqual({ ok: true, design: { a: 1 } })
  })

  it('refuses a version newer than this build', () => {
    const result = migrateDesign(SCHEMA_VERSION + 1, {})
    expect(result.ok).toBe(false)
    if (!result.ok) expect(result.reason).toContain('newer version')
  })

  it('refuses an older version it has no migration for', () => {
    // version 0, because `SCHEMA_VERSION - 1` has a migration of its own: the assertion is about a
    // gap in the chain
    const result = migrateDesign(0, {})
    expect(result.ok).toBe(false)
    if (!result.ok) expect(result.reason).toContain('no migration')
  })

  /**
   * A field that didn't exist when a design was written isn't a corrupt field, and telling a
   * returning visitor otherwise is what this step exists to stop
   */
  it('carries a design written before the wildlife answers onto their defaults', () => {
    const result = migrateDesign(1, { plot: null })
    expect(result.ok).toBe(true)
    if (result.ok) {
      expect((result.design as { wildlife?: unknown }).wildlife).toEqual(DEFAULT_WILDLIFE)
    }
  })

  it('leaves a wildlife answer the visitor actually made alone', () => {
    const chosen = { favorNative: true, favorPollinators: false }
    const result = migrateDesign(1, { wildlife: chosen })
    expect(result.ok).toBe(true)
    if (result.ok) expect((result.design as { wildlife?: unknown }).wildlife).toEqual(chosen)
  })

  it('carries a design written before the simulation existed onto no seasons run', () => {
    const result = migrateDesign(2, { plot: null })
    expect(result.ok).toBe(true)
    if (result.ok) {
      const design = result.design as { simulation?: { season?: number; history?: unknown } }
      expect(design.simulation?.season).toBe(0)
      expect(design.simulation?.history).toEqual([])
    }
  })

  /** A design saved before the questions became steps answered nothing and opens on step one */
  it('carries a design written before the answers and the step were saved onto their defaults', () => {
    const result = migrateDesign(3, { plot: null })
    expect(result.ok).toBe(true)
    if (!result.ok) return
    const design = result.design as { answers?: unknown; sidebarStep?: unknown }
    expect(design.answers).toEqual(DEFAULT_WIZARD_ANSWERS)
    expect(design.sidebarStep).toBe('place')
  })

  it('restores a whole design saved at schema 3 with the defaults for both', () => {
    const { answers: _answers, sidebarStep: _step, ...older } = realisticDesign()
    const storage = memoryStorage()
    storage.setItem(
      STORAGE_KEY,
      JSON.stringify({ version: 3, savedAtUtcMillis: AT, design: older }),
    )
    const loaded = loadDesign(storage)
    expect(loaded.status.outcome).toBe('restored')
    expect(loaded.design?.answers).toEqual(DEFAULT_WIZARD_ANSWERS)
    expect(loaded.design?.sidebarStep).toBe('place')
    expect(loaded.design?.plot).toEqual(older.plot)
  })

  /** A design saved before a house could be drawn had nothing drawn, which is an empty list */
  it('restores a whole design saved at schema 4 with an empty obstruction list', () => {
    const design = realisticDesign()
    const plot = design.plot as GardenPlot
    const { obstructions: _obstructions, ...olderPlot } = plot
    const storage = memoryStorage()
    storage.setItem(
      STORAGE_KEY,
      JSON.stringify({
        version: 4,
        savedAtUtcMillis: AT,
        design: { ...design, plot: olderPlot },
      }),
    )
    const loaded = loadDesign(storage)
    expect(loaded.status.outcome).toBe('restored')
    expect(loaded.design?.plot?.obstructions).toEqual([])
    expect(loaded.design?.plot?.beds.length).toBe(plot.beds.length)
  })

  /** A design saved before a shade figure could be typed holds none, so its card still stands */
  it('restores a whole design saved at schema 5 with no shade figure typed', () => {
    const design = realisticDesign()
    const { surroundingsShadePercent: _figure, ...olderAnswers } = design.answers
    const storage = memoryStorage()
    storage.setItem(
      STORAGE_KEY,
      JSON.stringify({
        version: 5,
        savedAtUtcMillis: AT,
        design: { ...design, answers: { ...olderAnswers, exposure: 'partly-sheltered' } },
      }),
    )
    const loaded = loadDesign(storage)
    expect(loaded.status.outcome).toBe('restored')
    expect(loaded.design?.answers).toEqual({
      ...olderAnswers,
      exposure: 'partly-sheltered',
      surroundingsShadePercent: null,
    })
  })

  it('leaves a shade figure the visitor actually typed alone', () => {
    const result = migrateDesign(5, { answers: { surroundingsShadePercent: 45 } })
    expect(result.ok).toBe(true)
    if (result.ok) {
      expect((result.design as { answers?: unknown }).answers).toEqual({
        surroundingsShadePercent: 45,
      })
    }
  })

  /** A payload as a schema 6 build wrote it, holding the arrays given in the fixture's plot */
  const savedAtSchema6 = (arrays: readonly unknown[]): string => {
    const design = realisticDesign()
    return JSON.stringify({
      version: 6,
      savedAtUtcMillis: AT,
      design: { ...design, plot: { ...design.plot, arrays } },
    })
  }

  /**
   * The agro-optimized mode stored a stop and a ground light target, and nothing read the target.
   * Its array comes out on the crop-favoring mode at the same stop, on an axis along its rows,
   * with the 11 to 3 schedule Valle et al. 2017 tracked. The old mode never backtracked, so
   * backtracking comes out off
   */
  it('carries an agro-optimized array onto the crop-favoring mode at its stop, along its rows', () => {
    const base = makeArray(1)
    const agro = {
      ...base,
      geometry: { ...base.geometry, rowAzimuthDeg: degrees(160) },
      tracker: { mode: 'agro-optimized', maxRotationDeg: 50, targetGroundDliMolM2Day: 12 },
    }
    const other = makeArray(2)
    const loaded = loadedFrom(savedAtSchema6([agro, other]))
    expect(loaded.status.outcome).toBe('restored')
    const [carried, untouched] = loaded.design?.plot?.arrays ?? []
    expect(carried?.tracker).toEqual({
      mode: 'single-axis-crop-favoring',
      axisTiltDeg: 0,
      axisAzimuthDeg: 160,
      maxRotationDeg: 50,
      backtracking: false,
      trackFromSolarHour: 11,
      trackUntilSolarHour: 15,
    })
    expect('targetGroundDliMolM2Day' in (carried?.tracker ?? {})).toBe(false)
    expect(carried?.geometry.rowAzimuthDeg).toBe(160)
    // an array on any other mode is read exactly as it was stored
    expect(untouched?.tracker).toEqual(other.tracker)
  })

  /** The rows, the stop and the axis of the RAREC 2024 trial, which no step may move */
  it('restores a RAREC trial design saved at schema 6 with its geometry and tracker unchanged', () => {
    const base = makeArray(1)
    const stored = makeArray(1, {
      geometry: {
        ...base.geometry,
        rowAzimuthDeg: degrees(180),
        pitchM: meters(10.36),
        collectorWidthM: meters(2.09),
        clearanceHeightM: meters(2.44),
      },
      tracker: {
        mode: 'single-axis-horizontal-ns',
        axisTiltDeg: degrees(0),
        axisAzimuthDeg: degrees(180),
        maxRotationDeg: degrees(60),
        backtracking: true,
      },
    })
    const loaded = loadedFrom(savedAtSchema6([stored]))
    expect(loaded.status.outcome).toBe('restored')
    const restored = loaded.design?.plot?.arrays[0]
    expect(restored?.geometry).toEqual(stored.geometry)
    expect(restored?.tracker).toEqual(stored.tracker)
  })

  it('leaves a design with no plot, no arrays or no agro-optimized array as it was', () => {
    const looseArrays = [null, 'x', {}, { tracker: null }, { tracker: { mode: 'fixed' } }]
    for (const design of [
      {},
      { plot: null },
      { plot: {} },
      { plot: { arrays: [] } },
      { plot: { arrays: looseArrays } },
      // an array on the old mode with no geometry to take an axis from is left for the decoder
      { plot: { arrays: [{ tracker: { mode: 'agro-optimized', maxRotationDeg: 50 } }] } },
    ]) {
      expect(migrateDesign(6, design)).toEqual({ ok: true, design })
    }
  })

  it('leaves the seasons a visitor actually ran alone', () => {
    const ran = {
      seed: 9,
      season: 2,
      yearChoice: 'typical',
      history: [],
      reports: [],
      trials: [],
      revealed: [],
    }
    const result = migrateDesign(2, { simulation: ran })
    expect(result.ok).toBe(true)
    if (result.ok) expect((result.design as { simulation?: unknown }).simulation).toEqual(ran)
  })

  it('refuses a payload carrying no version at all', () => {
    const result = migrateDesign(undefined, {})
    expect(result.ok).toBe(false)
    if (!result.ok) expect(result.reason).toContain('no schema version')
  })

  it('discards a mismatched payload whole', () => {
    const loaded = loadedFrom(envelope(SCHEMA_VERSION + 1))
    expect(loaded.design).toBeNull()
    expect(loaded.status.outcome).toBe('discarded')
    expect(loaded.status.message).toContain('newer version')
  })

  // it fails the day SCHEMA_VERSION is bumped without a matching migration added below, so
  // loadDesign never quietly turns a saved garden into null
  it('has a migration registered for every version below the current schema', () => {
    for (let version = 1; version < SCHEMA_VERSION; version += 1) {
      expect(MIGRATIONS[version], `no migration from schema ${String(version)}`).toBeDefined()
    }
  })
})

describe('corrupt and partial payloads', () => {
  const loadedFrom = (raw: string): ReturnType<typeof loadDesign> => {
    const storage = memoryStorage()
    storage.items.set(STORAGE_KEY, raw)
    return loadDesign(storage)
  }

  const loadedWith = (stored: Record<string, unknown>): ReturnType<typeof loadDesign> => {
    const raw = JSON.parse(encodeDesign(realisticDesign(), AT)) as {
      design: { plot: { arrays: { tracker: unknown }[] } }
    }
    for (const array of raw.design.plot.arrays) array.tracker = stored
    return loadedFrom(JSON.stringify(raw))
  }

  it("falls back to defaults with a notice when the payload isn't JSON", () => {
    const loaded = loadedFrom('{not json at all')
    expect(loaded.design).toBeNull()
    expect(loaded.status.outcome).toBe('discarded')
    expect(loaded.status.message.length).toBeGreaterThan(0)
  })

  it('falls back when the payload is JSON but not a saved design', () => {
    expect(loadedFrom('[1,2,3]').status.outcome).toBe('discarded')
    expect(loadedFrom('"a string"').status.outcome).toBe('discarded')
    expect(loadedFrom(JSON.stringify({ version: SCHEMA_VERSION })).status.outcome).toBe('discarded')
  })

  it("keeps what it can read and resets only the fields it can't", () => {
    const design = realisticDesign()
    const raw = JSON.parse(encodeDesign(design, AT)) as { design: Record<string, unknown> }
    raw.design.frostPercentile = 77
    raw.design.overlay = { visible: 'yes' }
    const loaded = loadedFrom(JSON.stringify(raw))
    expect(loaded.status.outcome).toBe('repaired')
    expect(loaded.status.message).toContain('frostPercentile')
    expect(loaded.status.message).toContain('overlay')
    expect(loaded.design?.frostPercentile).toBe(defaultDesign().frostPercentile)
    expect(loaded.design?.overlay).toEqual(defaultDesign().overlay)
    // and the rest of the design is still the grower's
    expect(loaded.design?.plot?.beds.length).toBe(4)
    // a field the fixture deliberately sets AWAY from its default, so surviving means kept
    expect(defaultDesign().imageryEnabled).toBe(false)
    expect(loaded.design?.imageryEnabled).toBe(true)
  })

  it.each(['pitchM', 'collectorWidthM'] as const)(
    'drops a plot whose geometry would divide by a %s of zero',
    (field) => {
      const design = realisticDesign()
      const raw = JSON.parse(encodeDesign(design, AT)) as {
        design: { plot: { arrays: { geometry: Record<typeof field, number> }[] } }
      }
      const array = raw.design.plot.arrays[0]
      if (array) array.geometry[field] = 0
      const loaded = loadedFrom(JSON.stringify(raw))
      expect(loaded.status.outcome).toBe('repaired')
      expect(loaded.design?.plot).toEqual(defaultDesign().plot)
    },
  )

  /**
   * The schedule poses from its axis and both hours, and the crop-science core reads the axis tilt
   * with them, so a tracker missing one of them can't be used
   */
  it('drops a plot whose crop-favoring tracker lacks its axis, its tilt or one of its hours', () => {
    const tracker = {
      mode: 'single-axis-crop-favoring',
      axisTiltDeg: 0,
      axisAzimuthDeg: 180,
      maxRotationDeg: 55,
      backtracking: true,
      trackFromSolarHour: 11,
      trackUntilSolarHour: 15,
    }
    expect(loadedWith(tracker).status.outcome).toBe('restored')
    for (const missing of [
      'axisTiltDeg',
      'axisAzimuthDeg',
      'trackFromSolarHour',
      'trackUntilSolarHour',
    ]) {
      const loaded = loadedWith(
        Object.fromEntries(Object.entries(tracker).filter(([name]) => name !== missing)),
      )
      expect(loaded.status.outcome, missing).toBe('repaired')
      expect(loaded.design?.plot, missing).toEqual(defaultDesign().plot)
    }
  })

  /**
   * The height of the module plane above a single-axis tracker's axis is optional, and absent means
   * the default for the module stack. A design saved before it existed is read as it was, with
   * nothing written into it, and a stored height has to be a height
   */
  it('reads a tracker with no module plane height as it stands, and keeps a stored one', () => {
    const tracker = {
      mode: 'single-axis-horizontal-ns',
      axisTiltDeg: 0,
      axisAzimuthDeg: 180,
      maxRotationDeg: 55,
      backtracking: true,
    }
    const heldBy = (loaded: ReturnType<typeof loadDesign>): readonly unknown[] =>
      (loaded.design?.plot?.arrays ?? []).map((array) =>
        'panelsAboveAxisM' in array.tracker ? array.tracker.panelsAboveAxisM : 'absent',
      )
    for (const mode of [
      'single-axis-horizontal-ns',
      'single-axis-tilted',
      'single-axis-crop-favoring',
    ]) {
      const base = {
        ...tracker,
        mode,
        ...(mode === 'single-axis-crop-favoring'
          ? { trackFromSolarHour: 11, trackUntilSolarHour: 15 }
          : {}),
      }
      const loaded = loadedWith(base)
      expect(loaded.status.outcome, mode).toBe('restored')
      expect(heldBy(loaded), mode).toEqual(['absent', 'absent'])
      for (const height of [0, 0.15, 0.4]) {
        const kept = loadedWith({ ...base, panelsAboveAxisM: height })
        expect(kept.status.outcome, `${mode} at ${height}`).toBe('restored')
        expect(heldBy(kept), `${mode} at ${height}`).toEqual([height, height])
      }
      for (const stored of [-0.1, '0.2', null, true]) {
        const loaded = loadedWith({ ...base, panelsAboveAxisM: stored })
        expect(loaded.status.outcome, `${mode} at ${String(stored)}`).toBe('repaired')
        expect(loaded.design?.plot, `${mode} at ${String(stored)}`).toEqual(defaultDesign().plot)
      }
    }
  })

  /**
   * A single-axis pose reads the axis tilt and direction, and a dual-axis pose reads the lowest
   * elevation it tracks from, so a tracker missing what its pose reads can't be used
   */
  it('drops a plot whose tracker lacks the axis or the lowest elevation its pose reads', () => {
    const without = (stored: Record<string, unknown>, missing: string): Record<string, unknown> =>
      Object.fromEntries(Object.entries(stored).filter(([name]) => name !== missing))
    for (const mode of ['single-axis-horizontal-ns', 'single-axis-tilted']) {
      const tracker = {
        mode,
        axisTiltDeg: mode === 'single-axis-tilted' ? 20 : 0,
        axisAzimuthDeg: 180,
        maxRotationDeg: 55,
        backtracking: true,
      }
      expect(loadedWith(tracker).status.outcome, mode).toBe('restored')
      for (const missing of ['axisTiltDeg', 'axisAzimuthDeg']) {
        const loaded = loadedWith(without(tracker, missing))
        expect(loaded.status.outcome, `${mode} without ${missing}`).toBe('repaired')
        expect(loaded.design?.plot, `${mode} without ${missing}`).toEqual(defaultDesign().plot)
      }
    }
    const dual = { mode: 'dual-axis', maxRotationDeg: 60, minElevationDeg: 5 }
    expect(loadedWith(dual).status.outcome).toBe('restored')
    const loaded = loadedWith(without(dual, 'minElevationDeg'))
    expect(loaded.status.outcome).toBe('repaired')
    expect(loaded.design?.plot).toEqual(defaultDesign().plot)
  })

  /** Four corners or it isn't the box the bake would shade with, so the whole plot is unreadable */
  it('drops a plot whose house has three corners', () => {
    const design = realisticDesign()
    const plot = design.plot as GardenPlot
    const house = makeHouse(1, plot.boundary, 'south')
    const withHouse = { ...design, plot: { ...plot, obstructions: [house] } }
    const raw = JSON.parse(encodeDesign(withHouse, AT)) as {
      design: { plot: { obstructions: { footprint: { exterior: unknown[] } }[] } }
    }
    raw.design.plot.obstructions[0]?.footprint.exterior.pop()
    const loaded = loadedFrom(JSON.stringify(raw))
    expect(loaded.status.outcome).toBe('repaired')
    expect(loaded.design?.plot).toEqual(defaultDesign().plot)
  })

  /** A crown whose top sits below its own base isn't a box the bake could shade with */
  it('drops a plot whose tree top is below its crown base', () => {
    const design = realisticDesign()
    const plot = design.plot as GardenPlot
    const tree = makeTree(1, plot.boundary, 'south')
    const withTree = { ...design, plot: { ...plot, obstructions: [tree] } }
    const raw = JSON.parse(encodeDesign(withTree, AT)) as {
      design: { plot: { obstructions: { heightM: number; crownBaseM: number }[] } }
    }
    const obstruction = raw.design.plot.obstructions[0]
    if (obstruction) obstruction.heightM = obstruction.crownBaseM - 1
    const loaded = loadedFrom(JSON.stringify(raw))
    expect(loaded.status.outcome).toBe('repaired')
    expect(loaded.design?.plot).toEqual(defaultDesign().plot)
  })

  /**
   * A render preference has a meaningful default, so a design written before one existed is an
   * intact design that predates it. Upstream data gets the opposite treatment:
   * absent stays absent there, because there's no default for what a site measured
   */
  it('restores a design written before an effect existed without calling it damaged', () => {
    const design = realisticDesign()
    const raw = JSON.parse(encodeDesign(design, AT)) as { design: Record<string, unknown> }
    delete raw.design.effects
    const loaded = loadedFrom(JSON.stringify(raw))
    expect(loaded.status.outcome).toBe('restored')
    expect(loaded.design?.effects).toEqual(defaultDesign().effects)
  })

  /**
   * A design saved before the unit could be chosen was always meters, the only unit there was:
   * absent is earlier, the same rule `effects` follows above
   */
  it('restores a design written before the length unit could be chosen onto meters', () => {
    const design = realisticDesign()
    const raw = JSON.parse(encodeDesign(design, AT)) as { design: Record<string, unknown> }
    delete raw.design.lengthUnit
    const loaded = loadedFrom(JSON.stringify(raw))
    expect(loaded.status.outcome).toBe('restored')
    expect(loaded.design?.lengthUnit).toBe('m')
  })

  it('drops a length unit that is neither meters nor feet', () => {
    const design = realisticDesign()
    const raw = JSON.parse(encodeDesign(design, AT)) as { design: Record<string, unknown> }
    raw.design.lengthUnit = 'furlongs'
    const loaded = loadedFrom(JSON.stringify(raw))
    expect(loaded.status.outcome).toBe('repaired')
    expect(loaded.status.message).toContain('lengthUnit')
    expect(loaded.design?.lengthUnit).toBe('m')
  })

  /** Money typed in is the grower's, like a typed pH: absent is earlier, malformed is dropped whole */
  it('restores a design written before money could be typed with nothing typed', () => {
    const design = realisticDesign()
    const raw = JSON.parse(encodeDesign(design, AT)) as { design: Record<string, unknown> }
    delete raw.design.economyInputs
    const loaded = loadedFrom(JSON.stringify(raw))
    expect(loaded.status.outcome).toBe('restored')
    expect(loaded.design?.economyInputs).toEqual({
      perKwh: null,
      currency: 'USD',
      installedCost: null,
    })
  })

  it("round-trips a typed tariff and drops one whose currency isn't a three-letter code", () => {
    const typed = { perKwh: 0.4, currency: 'EUR', installedCost: 8000 }
    expect(roundTrip({ ...realisticDesign(), economyInputs: typed }).economyInputs).toEqual(typed)
    const design = realisticDesign()
    const raw = JSON.parse(encodeDesign(design, AT)) as { design: Record<string, unknown> }
    raw.design.economyInputs = { perKwh: 0.4, currency: 'euros', installedCost: null }
    const loaded = loadedFrom(JSON.stringify(raw))
    expect(loaded.status.outcome).toBe('repaired')
    expect(loaded.status.message).toContain('economyInputs')
    expect(loaded.design?.economyInputs).toEqual(defaultDesign().economyInputs)
  })

  /**
   * A report saved before a tariff could be typed valued its year under `electricityValueUsd` and
   * carried no typed cost. It's read into the shape a season writes today, so the block on an
   * older report renders the same way as a new one, without losing its value line
   */
  it('reads an older report’s economy into the shape a season writes today', () => {
    const design = realisticDesign()
    const raw = JSON.parse(encodeDesign(design, AT)) as {
      design: { simulation: { reports: Record<string, unknown>[] } }
    }
    raw.design.simulation.reports = [
      {
        season: 1,
        year: { year: null, label: 'typical year' },
        outcomes: [],
        harvestIndex: null,
        energyKwh: 4120,
        energyShare: 0.8,
        advice: { id: 'status', text: 'nothing', bedId: null },
        economy: {
          buildCostUsd: null,
          electricityValueUsd: 1255.78,
          price: null,
          paybackYears: null,
          managementTasks: [],
        },
      },
    ]
    const loaded = loadedFrom(JSON.stringify(raw))
    expect(loaded.status.outcome).toBe('restored')
    const economy = loaded.design?.simulation.reports[0]?.economy as unknown as Record<
      string,
      unknown
    >
    expect(economy.electricityValue).toBe(1255.78)
    expect(economy.installedCost).toBeNull()
    expect('electricityValueUsd' in economy).toBe(false)
    expect(economy.managementTasks).toEqual([])
  })

  it('drops an effect setting that is not a set of switches', () => {
    const design = realisticDesign()
    const raw = JSON.parse(encodeDesign(design, AT)) as { design: Record<string, unknown> }
    raw.design.effects = { ambientOcclusion: 'yes' }
    const loaded = loadedFrom(JSON.stringify(raw))
    expect(loaded.status.outcome).toBe('repaired')
    expect(loaded.status.message).toContain('effects')
    expect(loaded.design?.effects).toEqual(defaultDesign().effects)
  })

  /**
   * Half a pair of switches is worse than none of it: the ranking can't tell an answer of "no"
   * from an answer that failed to load, so a stored wildlife record that is not two booleans
   * falls back to both off, discarding whichever half survived
   */
  it('drops a wildlife answer that is not a pair of switches', () => {
    const design = realisticDesign()
    const raw = JSON.parse(encodeDesign(design, AT)) as { design: Record<string, unknown> }
    raw.design.wildlife = { favorNative: true }
    const loaded = loadedFrom(JSON.stringify(raw))
    expect(loaded.status.outcome).toBe('repaired')
    expect(loaded.status.message).toContain('wildlife')
    expect(loaded.design?.wildlife).toEqual(defaultDesign().wildlife)
    // both defaults, so a half-written pair is repaired to a pair, dropping the half it held
    expect(defaultDesign().wildlife).toEqual({ favorNative: false, favorPollinators: false })
  })

  it('decodes an outright hostile value into the full default design', () => {
    const decoded = decodeDesign('not an object')
    expect(decoded.dropped).toEqual([...PERSISTED_KEYS])
    expect(decoded.design).toEqual(defaultDesign())
  })
})

describe('quota and availability', () => {
  it('names a quota failure', () => {
    const error = new DOMException('exceeded the quota', 'QuotaExceededError')
    const written = writeDesign(throwingStorage(error), realisticDesign(), AT)
    expect(written.outcome).toBe('quota-exceeded')
    expect(written.message).toBe(STORAGE_QUOTA)
    expect(isQuotaError(error)).toBe(true)
  })

  it('reports any other write failure as itself', () => {
    const written = writeDesign(throwingStorage(new Error('disk on fire')), realisticDesign(), AT)
    expect(written.outcome).toBe('failed')
    expect(written.message).toContain('disk on fire')
  })

  it("says so, and doesn't throw, when the browser allows no storage at all", () => {
    expect(loadDesign(null)).toEqual({
      design: null,
      status: {
        outcome: 'unavailable',
        message: STORAGE_UNAVAILABLE,
        bytes: 0,
        savedAtUtcMillis: null,
      },
    })
    expect(writeDesign(null, realisticDesign(), AT).outcome).toBe('unavailable')
    expect(removeDesign(null).outcome).toBe('unavailable')
  })

  it('feature-detects by writing, so a private mode that throws is detected', () => {
    /*
      Every test file carries a DOM, so the absence a server render has is made here directly.
      `detectStorage` reads `globalThis.localStorage`, so taking that away IS the absence
    */
    vi.stubGlobal('localStorage', undefined)
    expect(detectStorage()).toBeNull()
    const probe = {
      setItem: () => {
        throw new Error('private mode')
      },
    }
    vi.stubGlobal('localStorage', probe)
    expect(detectStorage()).toBeNull()
    vi.unstubAllGlobals()
  })

  it('removes the payload on an explicit reset', () => {
    const storage = memoryStorage()
    writeDesign(storage, realisticDesign(), AT)
    expect(storage.items.has(STORAGE_KEY)).toBe(true)
    expect(removeDesign(storage).outcome).toBe('cleared')
    expect(storage.items.has(STORAGE_KEY)).toBe(false)
    expect(loadDesign(storage).status.outcome).toBe('idle')
  })
})

describe('payload size', () => {
  it('keeps a realistic design far inside the origin quota', () => {
    const bytes = designBytes(encodeDesign(realisticDesign(), AT))
    // ~5 MB is the whole-origin budget in every engine that ships localStorage
    expect(bytes).toBeLessThan(64 * 1024)
    console.log(`realistic design (1 plot, 2 arrays, 4 beds, 8 plantings): ${bytes} bytes`)
  })

  /** The number behind the decision not to persist `raster`, measured directly */
  it("shows why the light raster can't go in the same store", () => {
    const cells = 85_000
    const slice = Float32Array.from({ length: cells }, (_, index) =>
      Number((12 + Math.sin(index) * 6).toFixed(4)),
    )
    const sliceBytes = designBytes(JSON.stringify([...slice]))
    // skyViewFactor, two annual fields and twelve monthly pairs, before any time window
    const rasterBytes = sliceBytes * 27
    console.log(
      `one ${cells}-cell raster slice: ${sliceBytes} bytes, a 27-slice raster: ${(rasterBytes / 1_048_576).toFixed(1)} MB`,
    )
    expect(rasterBytes).toBeGreaterThan(5 * 1_048_576)
  })

  it('reports the stored size on the status it hands the UI', () => {
    const storage = memoryStorage()
    const written = writeDesign(storage, realisticDesign(), AT)
    expect(written.bytes).toBe(designBytes(storage.items.get(STORAGE_KEY) ?? ''))
    expect(written.savedAtUtcMillis).toBe(AT)
  })
})

describe('change detection and debouncing', () => {
  it('sees a design as unchanged only while every slice keeps its identity', () => {
    const design = realisticDesign()
    expect(sameDesign(design, snapshotDesign(design))).toBe(true)
    expect(sameDesign(design, { ...design, plantYear: 2 })).toBe(false)
  })

  it('runs once after the edits stop', () => {
    vi.useFakeTimers()
    const run = vi.fn()
    const write = debounce(run, 600)
    for (let edit = 0; edit < 40; edit += 1) {
      write()
      vi.advanceTimersByTime(10)
    }
    expect(run).not.toHaveBeenCalled()
    vi.advanceTimersByTime(600)
    expect(run).toHaveBeenCalledTimes(1)
    vi.useRealTimers()
  })

  it('can be canceled and can be flushed early', () => {
    vi.useFakeTimers()
    const canceled = vi.fn()
    const flushed = vi.fn()
    const a = debounce(canceled, 600)
    const b = debounce(flushed, 600)
    a()
    a.cancel()
    b()
    b.flush()
    vi.advanceTimersByTime(2000)
    expect(canceled).not.toHaveBeenCalled()
    expect(flushed).toHaveBeenCalledTimes(1)
    // flushing with nothing pending is a no-op
    b.flush()
    expect(flushed).toHaveBeenCalledTimes(1)
    vi.useRealTimers()
  })
})

/**
 * Ground cover replaced the plot's bare `groundAlbedo` number. Every design saved before that
 * carries the number and no cover, and a decoder that simply rejected them would have thrown
 * away real gardens over one field whose answer is recoverable
 */
describe('a design saved before ground cover existed', () => {
  const loadLegacy = (groundAlbedo: number): ReturnType<typeof loadDesign> => {
    const design = realisticDesign()
    const raw = JSON.parse(encodeDesign(design, AT)) as {
      design: { plot: Record<string, unknown> }
    }
    const { groundCover: _dropped, ...plot } = raw.design.plot
    raw.design.plot = { ...plot, groundAlbedo }
    const storage = memoryStorage()
    storage.items.set(STORAGE_KEY, JSON.stringify(raw))
    return loadDesign(storage)
  }

  it('is kept, and its beds come back', () => {
    const loaded = loadLegacy(0.2)
    expect(loaded.design?.plot).not.toBeNull()
    expect(loaded.design?.plot?.beds.length).toBe(4)
  })

  it('comes back on the cover its albedo was nearest to', () => {
    expect(loadLegacy(0.2).design?.plot?.groundCover).toBe('grass')
    expect(loadLegacy(0.35).design?.plot?.groundCover).toBe('straw-mulch')
    expect(loadLegacy(0.02).design?.plot?.groundCover).toBe('bare-soil')
  })

  it('leaves a design that already names a cover exactly as it was', () => {
    const base = realisticDesign()
    const design: PersistedDesign = {
      ...base,
      plot: base.plot === null ? null : { ...base.plot, groundCover: 'straw-mulch' },
    }
    const storage = memoryStorage()
    storage.items.set(STORAGE_KEY, encodeDesign(design, AT))
    expect(loadDesign(storage).design?.plot?.groundCover).toBe('straw-mulch')
  })
})
