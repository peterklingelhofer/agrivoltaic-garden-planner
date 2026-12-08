import { beforeEach, describe, expect, it } from 'bun:test'
import { loadCropCatalog } from '../data/crops'
import { bedFixture, plotFixture } from '../recommend/testkit'
import { ready } from '../state/slices'
import { resetAppStore, useAppStore } from '../state/store'
import type { Planting } from '../types/garden'
import type { BedId, CropId, PlantingId } from '../types/ids'
import { epochMillis, type DayOfYear, type EpochMillis } from '../types/units'
import { SelectedBedPlanting } from './BedPanel'
import { mount, type Harness } from './testkit'
import { TimePanel } from './TimePanel'

/**
 * A planting's days are a year's without February 29, as the weather's are, and these two panels
 * read the clock on that year. So March 1 of 2024, a leap year, reads as March 1 of 2023 does
 */

const catalog = await loadCropCatalog()

const marchFirst = (year: number): EpochMillis => epochMillis(Date.UTC(year, 2, 1, 16))

beforeEach(() => {
  resetAppStore()
})

describe("the bed panel's line for a bed with nothing in the ground today", () => {
  /**
   * A planting sown on day 61, March 2, isn't in the ground on March 1. The calendar's own count
   * makes March 1, 2024 day 61, so in a leap year the panel said nothing
   */
  it('reads March 1 of a leap year as March 1', async () => {
    const lineOn = async (year: number): Promise<string | null> => {
      resetAppStore()
      const sown: Planting = {
        id: 'bed-a-tomato' as PlantingId,
        bedId: 'bed-a' as BedId,
        cropId: 'tomato' as CropId,
        cultivarId: null,
        role: 'target-crop',
        tier: 'herb-ground',
        sowDay: 61 as DayOfYear,
        harvestStartDay: 150 as DayOfYear,
        harvestEndDay: 200 as DayOfYear,
        plantCount: 6,
      }
      useAppStore.setState({
        plot: plotFixture([bedFixture('bed-a', { plantings: [sown] })]),
        selectedBedId: 'bed-a' as BedId,
        catalog: ready(catalog),
        timeUtcMillis: marchFirst(year),
      })
      const harness = await mount(<SelectedBedPlanting />)
      const line = harness.find('status-bed-season')?.textContent ?? null
      await harness.unmount()
      return line
    }
    const common = await lineOn(2023)
    expect(common).toMatch(/^On Mar 1 nothing in this bed is drawn/)
    expect(await lineOn(2024)).toBe(common)
  })
})

describe('the sun scrubber', () => {
  const slider = (harness: Harness): string =>
    (harness.get('control-time-day') as HTMLInputElement).value
  const clock = (): string => new Date(useAppStore.getState().timeUtcMillis).toISOString()

  it('reads March 1 as day 60, in a leap year as in a common one', async () => {
    for (const year of [2023, 2024]) {
      useAppStore.getState().setTime(marchFirst(year))
      const harness = await mount(<TimePanel />)
      expect(slider(harness), String(year)).toBe('60')
      await harness.unmount()
    }
  })

  /** On the calendar's own count, 60 was February 29 in a leap year and 365 was December 30 */
  it('moves the clock to the date of the day it is moved to, and reads that day back', async () => {
    for (const year of [2023, 2024]) {
      useAppStore.getState().setTime(epochMillis(Date.UTC(year, 6, 23, 16, 30)))
      const harness = await mount(<TimePanel />)
      const moves = [
        [60, '03-01'],
        [365, '12-31'],
        [59, '02-28'],
      ] as const
      for (const [day, date] of moves) {
        await harness.type('control-time-day', String(day))
        expect(clock()).toBe(`${String(year)}-${date}T16:30:00.000Z`)
        expect(slider(harness)).toBe(String(day))
      }
      await harness.unmount()
    }
  })
})
