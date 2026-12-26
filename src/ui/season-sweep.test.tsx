import { act, type ReactElement } from 'react'
import { afterEach, beforeEach, describe, expect, it } from 'bun:test'
import { vi } from '../../test/vi'
import {
  loadCompanionRules,
  loadRotationConstraints,
  partitionCompanionRules,
} from '../data/companions'
import { loadCropCatalog } from '../data/crops'
import { measuredYearFixture } from '../data/testkit'
import {
  bedFixture,
  bedLightFixture,
  plotFixture,
  siteFixture,
  tmyFixture,
} from '../recommend/testkit'
import { lightGeometryKey } from '../state/light-freshness'
import { ready } from '../state/slices'
import { resetAppStore, useAppStore } from '../state/store'
import { weatherDayOfYear } from '../state/sun'
import type { Planting } from '../types/garden'
import type { BedId, CropId, PlantingId } from '../types/ids'
import type { YearSummary } from '../types/simulation'
import type { DayOfYear, EpochMillis, Fraction } from '../types/units'
import { mount } from './testkit'
import {
  harvestEventLine,
  SWEEP_MS,
  SWEEP_STEP_MS,
  sweepEndDay,
  useSeasonEvent,
  useSeasonSweep,
} from './useSeasonSweep'

const catalog = await loadCropCatalog()
const rules = partitionCompanionRules(await loadCompanionRules())
const rotation = await loadRotationConstraints()

const planting = (bedId: string, cropId: string): Planting => ({
  id: `${bedId}-${cropId}` as PlantingId,
  bedId: bedId as BedId,
  cropId: cropId as CropId,
  cultivarId: null,
  role: 'target-crop',
  tier: 'herb-ground',
  sowDay: 140 as DayOfYear,
  harvestStartDay: 220 as DayOfYear,
  harvestEndDay: 260 as DayOfYear,
  plantCount: 6,
})

/** The clock on July 23 of `year`. The season runs on the typical year, so the clock stays in it */
const seedGarden = (year = 2026): void => {
  const plot = plotFixture([bedFixture('bed-a', { plantings: [planting('bed-a', 'tomato')] })])
  useAppStore.setState({
    site: ready(siteFixture()),
    weather: ready(tmyFixture()),
    years: [measuredYearFixture({ year: 2018, meanC: 12, rainMmPerHour: 0 })],
    plot,
    bedLight: [bedLightFixture('bed-a', 0.1)],
    lightGeometry: lightGeometryKey(plot),
    catalog: ready(catalog),
    companionRules: ready(rules),
    folklore: rules.folklore,
    rotationConstraints: rotation,
    simulation: { ...useAppStore.getState().simulation, seed: 4 },
    // July 23, the day the app opens on
    timeUtcMillis: Date.UTC(year, 6, 23, 15) as EpochMillis,
  })
}

const summary = (last: number, first: number): YearSummary => ({
  year: 2018,
  label: '2018',
  rainfallMm: 800,
  rainMeasured: true,
  referenceEtMm: 700,
  waterIndex: 0.2 as Fraction,
  waterLimited: false,
  gddBase10C: 1600,
  frostFreeDays: first - last,
  lastSpringFreeze: last as DayOfYear,
  firstFallFreeze: first as DayOfYear,
  heatDaysAbove30C: 12,
})

/** The hook on a button, because the project's harness mounts components and nothing else */
const Host = (): ReactElement => {
  const { run, playing } = useSeasonSweep()
  return (
    <button type="button" data-testid="go" onClick={run}>
      {playing ? 'playing' : 'idle'}
    </button>
  )
}

const tick = (ms: number): void => {
  act(() => {
    vi.advanceTimersByTime(ms)
  })
}

beforeEach(() => {
  resetAppStore()
  /**
   * Every timer is faked, React's own scheduling included: under Bun, `act` still flushes with all
   * of them faked
   */
  vi.useFakeTimers()
})

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe('where a season sweep ends', () => {
  it('ends on the day the grower had when the season was growing then', () => {
    expect(sweepEndDay(summary(120, 290), 205)).toBe(205)
  })

  it('ends mid-window when the grower was looking at winter', () => {
    expect(sweepEndDay(summary(120, 290), 20)).toBe(205)
  })
})

describe('the line to show when a crop is harvested mid-playback', () => {
  const watch = [
    { bedLabel: 'Bed 3', cropLabel: 'cucumber', harvestEndDay: 260 },
    { bedLabel: 'Bed 1', cropLabel: 'basil', harvestEndDay: 200 },
  ]

  it('names the bed and the crop the step the day reaches its last harvest day', () => {
    expect(harvestEventLine(260, 259, watch)).toBe('Bed 3: cucumber harvested')
  })

  it('says nothing short of that day, or once the day is already past it', () => {
    expect(harvestEventLine(259, 258, watch)).toBeNull()
    expect(harvestEventLine(261, 260, watch)).toBeNull()
  })

  it("says nothing when the clock didn't move forward", () => {
    expect(harvestEventLine(260, 260, watch)).toBeNull()
    expect(harvestEventLine(200, 260, watch)).toBeNull()
  })

  it('names whichever watched planting is first in the list, where two windows end on the same step', () => {
    expect(harvestEventLine(260, 195, watch)).toBe('Bed 3: cucumber harvested')
  })

  it('says nothing when nothing is being watched', () => {
    expect(harvestEventLine(260, 259, [])).toBeNull()
  })
})

describe('pressing Run plays the season', () => {
  it('sweeps the clock from the last spring frost to the day the grower had, then lands', async () => {
    seedGarden()
    const today = weatherDayOfYear(useAppStore.getState().timeUtcMillis)
    const harness = await mount(<Host />)
    await harness.click('go')
    const state = useAppStore.getState()
    expect(state.simulation.season).toBe(1)
    expect(state.sweeping).toBe(true)
    expect(harness.get('go').textContent).toBe('playing')
    const report = state.simulation.reports[0]
    expect(weatherDayOfYear(state.timeUtcMillis)).toBe(report?.year.lastSpringFreeze)
    // and the grower's own hour is kept while the day moves
    expect(new Date(state.timeUtcMillis).getUTCHours()).toBe(15)

    tick(SWEEP_MS / 2)
    const midway = weatherDayOfYear(useAppStore.getState().timeUtcMillis)
    expect(midway).toBeGreaterThan(report?.year.lastSpringFreeze ?? 0)
    expect(midway).toBeLessThan(today)

    tick(SWEEP_MS + SWEEP_STEP_MS)
    expect(useAppStore.getState().sweeping).toBe(false)
    // back on the day the grower had, with the outcome now allowed to land
    expect(weatherDayOfYear(useAppStore.getState().timeUtcMillis)).toBe(today)
    expect(harness.get('go').textContent).toBe('idle')
    await harness.unmount()
  })

  /**
   * The app opens in 2024, a leap year. A season's days are a year's without February 29, as its
   * weather is, so each day the sweep plays lands on the date it has in a common year. On the
   * calendar's own count every one of them from March 1 on landed a day early
   */
  it("plays a leap year's season on the dates a common year's plays on", async () => {
    const played = async (year: number): Promise<readonly string[]> => {
      resetAppStore()
      seedGarden(year)
      const dates: string[] = []
      const unsubscribe = useAppStore.subscribe((state, previous) => {
        // the month, the date and the hour, without the year
        if (state.timeUtcMillis !== previous.timeUtcMillis) {
          dates.push(new Date(state.timeUtcMillis).toISOString().slice(5, 13))
        }
      })
      const harness = await mount(<Host />)
      await harness.click('go')
      const report = useAppStore.getState().simulation.reports[0]
      expect(weatherDayOfYear(useAppStore.getState().timeUtcMillis)).toBe(
        report?.year.lastSpringFreeze,
      )
      tick(SWEEP_MS + SWEEP_STEP_MS)
      unsubscribe()
      await harness.unmount()
      return dates
    }
    const common = await played(2023)
    expect(common.at(-1)).toBe('07-23T15')
    expect(await played(2024)).toEqual(common)
  })

  it("doesn't sweep when nothing ran, or when the visitor asked for less motion", async () => {
    const harness = await mount(<Host />)
    await harness.click('go')
    expect(useAppStore.getState().simulation.season).toBe(0)
    expect(useAppStore.getState().sweeping).toBe(false)

    seedGarden()
    const before = useAppStore.getState().timeUtcMillis
    vi.stubGlobal('matchMedia', () => ({ matches: true }))
    await harness.click('go')
    expect(useAppStore.getState().simulation.season).toBe(1)
    expect(useAppStore.getState().sweeping).toBe(false)
    // the year moved with the season, and nothing else did
    expect(weatherDayOfYear(useAppStore.getState().timeUtcMillis)).toBe(weatherDayOfYear(before))
    await harness.unmount()
  })

  it('stops playing when the panel goes away', async () => {
    seedGarden()
    const harness = await mount(<Host />)
    await harness.click('go')
    expect(useAppStore.getState().sweeping).toBe(true)
    await harness.unmount()
    expect(useAppStore.getState().sweeping).toBe(false)
  })
})

describe('the harvest cue in a leap year', () => {
  const Cue = (): ReactElement => <p data-testid="cue">{useSeasonEvent()}</p>

  /**
   * A harvest window that closes on day 61, March 2, is named on March 2. The calendar's own
   * count makes March 1, 2024 day 61, so in a leap year the cue came a day early
   */
  it('names a harvest on its last day, in a leap year as in a common one', async () => {
    const cues = async (year: number): Promise<readonly (string | null)[]> => {
      resetAppStore()
      const closing = { ...planting('bed-a', 'tomato'), harvestEndDay: 61 as DayOfYear }
      useAppStore.setState({
        plot: plotFixture([bedFixture('bed-a', { plantings: [closing] })]),
        catalog: ready(catalog),
        sweeping: true,
        timeUtcMillis: Date.UTC(year, 1, 28, 15) as EpochMillis,
      })
      const harness = await mount(<Cue />)
      const seen: (string | null)[] = []
      for (const date of [1, 2]) {
        act(() => {
          useAppStore.getState().setTime(Date.UTC(year, 2, date, 15) as EpochMillis)
        })
        seen.push(harness.get('cue').textContent)
      }
      await harness.unmount()
      return seen
    }
    const common = await cues(2023)
    expect(common).toEqual(['', 'bed-a: tomato harvested'])
    expect(await cues(2024)).toEqual(common)
  })

  it('names no harvest of a support plant, and still names a food crop closing with it', async () => {
    const closing = (cropId: string, role: Planting['role']): Planting => ({
      ...planting('bed-a', cropId),
      role,
      harvestEndDay: 61 as DayOfYear,
    })
    useAppStore.setState({
      plot: plotFixture([
        bedFixture('bed-a', {
          // the support plant first, which is the one a shared last day would name
          plantings: [closing('wild-ginger', 'cover'), closing('tomato', 'target-crop')],
        }),
      ]),
      catalog: ready(catalog),
      sweeping: true,
      timeUtcMillis: Date.UTC(2023, 2, 1, 15) as EpochMillis,
    })
    const harness = await mount(<Cue />)
    act(() => {
      useAppStore.getState().setTime(Date.UTC(2023, 2, 2, 15) as EpochMillis)
    })
    expect(harness.get('cue').textContent).toBe('bed-a: tomato harvested')
    await harness.unmount()
  })
})
