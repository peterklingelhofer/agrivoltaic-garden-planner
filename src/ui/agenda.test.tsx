import { act } from 'react'
import { beforeEach, describe, expect, it } from 'bun:test'
import { cropById, loadCropCatalog } from '../data/crops'
import { bedCalendar } from '../recommend/calendar'
import { calendarFor, derivePlanting } from '../recommend/planting'
import {
  bedFixture,
  bedLightFixture,
  frostFreeSiteFixture,
  hotDesertSiteFixture,
  plotFixture,
  siteFixture,
} from '../recommend/testkit'
import { idle, ready } from '../state/slices'
import { resetAppStore, useAppStore } from '../state/store'
import type { Crop } from '../types/crop'
import type { Bed } from '../types/garden'
import { plantingId } from '../types/ids'
import type { Site } from '../types/site'
import { epochMillis, type DayOfYear, type SquareMeters } from '../types/units'
import { dayOfYearAt } from '../state/sun'
import {
  actionLabel,
  groupLabel,
  NO_THERMAL_AGENDA_NOTE,
  recurrenceLabel,
  supplyUnit,
  windowSpansYear,
} from './agenda'
import { AgendaPanel } from './AgendaPanel'
import { mount } from './testkit'

const catalogPromise = loadCropCatalog()

const need = async (id: string): Promise<Crop> => {
  const crop = cropById(await catalogPromise, id as Crop['id'])
  if (crop === undefined) throw new Error(`missing fixture crop ${id}`)
  return crop
}

/** June 21 2024, the clock the store boots with, so the reference day is the app's own */
const JUNE_21 = Date.UTC(2024, 5, 21, 16, 0, 0)

const seed = async (
  ids: readonly string[],
  site: Site = siteFixture(),
  areaM2 = 200,
): Promise<void> => {
  const crops = await Promise.all(ids.map(need))
  const bed: Bed = bedFixture('bed-a', { areaM2: areaM2 as SquareMeters })
  // matches the site's own light. Not Amherst's: a site override (Pune, say) gets
  // dates computed against its own DLI. Never a mismatched default
  const light = bedLightFixture('bed-a', 0, 36, site.normals.monthlyMeanDliMolM2Day)
  const calendars = [bedCalendar(site, light, crops, 20)]
  const plantings = crops.flatMap((crop) => {
    const derived = derivePlanting({
      id: plantingId(`bed-a:${crop.id as string}`),
      bed,
      crop,
      arrays: [],
      calendar: calendarFor(calendars, bed.id, crop.id),
    })
    return derived.ok ? [derived.value] : []
  })
  useAppStore.setState({
    site: ready(site),
    plot: plotFixture([{ ...bed, plantings }]),
    calendars: ready(calendars),
    catalog: ready(crops),
    frostPercentile: 20,
    timeUtcMillis: epochMillis(JUNE_21),
    // the agenda dates from the real day, wherever the sun slider is parked, so this
    // is the field it reads. Held still here for the same reason every other clock in these
    // tests is: a job list that moves with the calendar can't be asserted against
    todayUtcMillis: epochMillis(JUNE_21),
  })
}

beforeEach(() => {
  resetAppStore()
})

describe('agenda labels', () => {
  it('keeps the calendar wording for a planting method and names the rest', () => {
    expect(actionLabel('start-indoors')).toBe('Start indoors')
    expect(actionLabel('direct-sow')).toBe('Direct sow')
    expect(actionLabel('transplant-out')).toBe('Transplant out')
    expect(actionLabel('succession-sow')).toBe('Sow the next succession')
    expect(actionLabel('first-harvest')).toBe('First harvest')
    expect(actionLabel('harvest-ends')).toBe('Harvest window closes')
  })

  it('names the near groups in words and the rest by month', () => {
    const group = { key: 'x', items: [], month: null, bucket: 'this-week' } as const
    expect(groupLabel(group)).toBe('This week')
    expect(groupLabel({ ...group, bucket: 'this-month' })).toBe('Later this month')
    expect(groupLabel({ ...group, bucket: 'month', month: 5 })).toBe('May')
  })

  it('counts seed in seeds and everything else in plants, and one of either as one', () => {
    expect(supplyUnit('seed', 530)).toBe('seeds')
    expect(supplyUnit('transplant', 12)).toBe('plants')
    expect(supplyUnit('perennial-stock', 3)).toBe('plants')
    expect(supplyUnit('seed', 1)).toBe('seed')
    expect(supplyUnit('transplant', 1)).toBe('plant')
  })

  it('reads the app clock as a day of the 365-day year the jobs are dated on', () => {
    expect(dayOfYearAt(epochMillis(Date.UTC(2024, 0, 1)), null)).toBe(1 as DayOfYear)
    // 2024 is a leap year, so June 21 is day 173 of its calendar and day 172 of the jobs' year
    expect(dayOfYearAt(epochMillis(JUNE_21), null)).toBe(172 as DayOfYear)
  })

  it('reads a window as spanning the year only when it wraps almost all the way round', () => {
    expect(windowSpansYear(1, 365)).toBe(true)
    expect(windowSpansYear(335, 334)).toBe(true)
    expect(windowSpansYear(100, 200)).toBe(false)
    expect(windowSpansYear(1, 364)).toBe(false)
  })
})

describe('agenda panel', () => {
  it('asks for a planted bed, with no empty year shown', async () => {
    const harness = await mount(<AgendaPanel />)
    expect(harness.find('panel-agenda')).not.toBeNull()
    expect(harness.get('status-agenda-empty').textContent).toMatch(/Put plants in a bed/)
    expect(harness.get('status-agenda-empty').getAttribute('data-reason')).toBe('unplanted')
    expect(harness.find('list-agenda')).toBeNull()
    await harness.unmount()
  })

  /**
   * The same empty list for the opposite reason, and the panel has to say which. A planting is part
   * of the saved design and carries its own sow and harvest days, and the calendar those days came
   * off is derived and deliberately not saved. So every reload of a planted garden would show "Put
   * plants in a bed on the crop step" to somebody looking at planted beds, which is worse than
   * unhelpful: the instruction is impossible to act on, because it's already done
   */
  it("says the dates aren't computed yet, and never that the beds are empty, over a planted garden", async () => {
    await seed(['arugula'])
    // exactly the shape a reload leaves behind: the design restored, the calendar not
    useAppStore.setState({ calendars: idle() })
    const harness = await mount(<AgendaPanel />)
    const notice = harness.get('status-agenda-empty')
    expect(notice.getAttribute('data-reason')).toBe('undated')
    expect(notice.textContent).toMatch(/already planted|are planted/)
    expect(notice.textContent).not.toMatch(/Put plants in a bed/)
    await harness.unmount()
  })

  it('groups dated jobs and shows the rule behind every date', async () => {
    await seed(['lettuce-leaf', 'tomato'])
    const harness = await mount(<AgendaPanel />)
    expect(harness.find('list-agenda')).not.toBeNull()
    const groups = harness.container.querySelectorAll('[data-testid^="item-agenda-group-"]')
    expect(groups.length).toBeGreaterThan(0)
    const items = [...harness.container.querySelectorAll('[data-testid^="item-agenda-bed-a-"]')]
    expect(items.length).toBeGreaterThan(3)

    for (const item of items) {
      const basis = item.querySelector('[data-testid^="readout-agenda-basis-"]')
      expect(basis?.getAttribute('data-basis')).toBeTruthy()
      expect(basis?.textContent).toMatch(/^Basis: /)
    }
    // the provenance caveat the calendar wrote reaches the panel
    expect(harness.get('readout-agenda-note-0').textContent).toMatch(/daily climate normals/)
    expect(harness.get('readout-agenda-percentile').textContent).toMatch(
      /In 20% of years, a frost falls outside these dates/,
    )
    // today is a day of the jobs' 365-day year, so June 21 of a leap year is dated June 21
    expect(harness.get('readout-agenda-reference').textContent).toMatch(/Jun 21/)
    await harness.unmount()
  })

  /**
   * 1:06 UTC on September 29 is still the evening of September 28 in Phoenix, seven hours behind.
   * The UTC calendar day would date a job due that evening a year out
   */
  it("dates the reference day on the garden's own clock", async () => {
    useAppStore.setState({
      site: ready(hotDesertSiteFixture()),
      todayUtcMillis: epochMillis(Date.UTC(2026, 8, 29, 1, 6)),
    })
    const harness = await mount(<AgendaPanel />)
    expect(harness.get('readout-agenda-reference').textContent).toMatch(/Sep 28/)
    await harness.unmount()
  })

  /**
   * The calendar's own count makes March 1, 2024 day 61, which on the jobs' 365-day year is
   * March 2. Today is read on the jobs' year, so a leap year's March 1 dates every job as a
   * common year's does
   */
  it('dates the jobs from March 1 of a leap year as from March 1 of a common year', async () => {
    const agendaOn = async (year: number): Promise<string | null> => {
      await seed(['lettuce-leaf', 'tomato'])
      useAppStore.setState({ todayUtcMillis: epochMillis(Date.UTC(year, 2, 1, 16)) })
      const harness = await mount(<AgendaPanel />)
      expect(harness.find('list-agenda')).not.toBeNull()
      const text = harness.get('panel-agenda').textContent
      await harness.unmount()
      return text
    }
    const common = await agendaOn(2023)
    expect(common).toContain('Dated from today, Mar 1, for one year')
    expect(await agendaOn(2024)).toBe(common)
  })

  it("lists what to buy, separated by how it's sold", async () => {
    await seed(['lettuce-leaf', 'tomato', 'apple'])
    const harness = await mount(<AgendaPanel />)
    expect(harness.find('list-agenda-shopping')).not.toBeNull()
    const kinds = [
      ...harness.container.querySelectorAll('[data-testid^="item-agenda-supply-group-"]'),
    ].map((node) => node.getAttribute('data-kind'))
    expect(kinds).toEqual(['seed', 'transplant', 'perennial-stock'])
    const apple = harness.get('item-agenda-supply-apple')
    expect(apple.getAttribute('data-kind')).toBe('perennial-stock')
    expect(Number(apple.getAttribute('data-quantity'))).toBeGreaterThan(0)
    expect(harness.get('readout-agenda-quantity-lettuce-leaf').textContent).toMatch(/seeds$/)
    await harness.unmount()
  })

  it('counts one plant in the singular on the page', async () => {
    await seed(['apple'], siteFixture(), 20)
    const harness = await mount(<AgendaPanel />)
    expect(harness.get('item-agenda-supply-apple').getAttribute('data-quantity')).toBe('1')
    expect(harness.get('readout-agenda-quantity-apple').textContent).toBe('1 plant')
    await harness.unmount()
  })

  it('gives the room each plant takes in square feet once feet are chosen', async () => {
    await seed(['lettuce-leaf', 'tomato'])
    const harness = await mount(<AgendaPanel />)
    const each = (id: string, unitWord: string): number => {
      const line = harness.get(`item-agenda-supply-${id}`).textContent ?? ''
      const figure = new RegExp(`, ([\\d.]+) ${unitWord} each at `).exec(line)?.[1]
      if (figure === undefined) throw new Error(`no ${unitWord} figure in: ${line}`)
      return Number(figure)
    }
    const meters = ['lettuce-leaf', 'tomato'].map((id) => each(id, 'm²'))
    await act(async () => useAppStore.getState().setLengthUnit('ft'))
    const feet = ['lettuce-leaf', 'tomato'].map((id) => each(id, 'sq ft'))
    feet.forEach((figure, index) => {
      // 1 m² is 10.764 sq ft, and the meters figure carries two places
      expect(figure / (meters[index] as number)).toBeCloseTo(10.764, 0)
    })
    await harness.unmount()
  })

  it('says what the dates of a perennial rest on', async () => {
    await seed(['apple'])
    const harness = await mount(<AgendaPanel />)
    const notice = harness.container.querySelector(
      '[data-testid^="status-agenda-feasibility-bed-a-apple-"]',
    )
    expect(notice?.getAttribute('data-feasibility')).toBe('no-thermal-data')
    expect(notice?.textContent).toContain(NO_THERMAL_AGENDA_NOTE)
    await harness.unmount()
  })

  /**
   * Western wild ginger is kept out of anything to eat, and its dates rest on a harvest window it
   * never uses, so nothing in the job list says harvest
   */
  it('says nothing of a harvest over a bed of support plants', async () => {
    await seed(['wild-ginger', 'clover-crimson'])
    const harness = await mount(<AgendaPanel />)
    expect(harness.container.querySelector('[data-crop="wild-ginger"]')).not.toBeNull()
    expect(harness.get('panel-agenda').textContent).not.toMatch(/harvest/i)
    await harness.unmount()
  })

  /**
   * Pune has no frost in the record, so a crop the whole year suits (lettuce, sown at the start
   * of the coolest month) gets a window that runs the full 365 days. Printing that as "(through
   * Nov 30)" reads as a deadline. It means any day at all
   */
  it('prints "any time of year" rather than a date for a window that spans the whole year', async () => {
    await seed(['lettuce-leaf'], frostFreeSiteFixture())
    const harness = await mount(<AgendaPanel />)
    expect(harness.container.textContent).toContain('any time of year')
    await harness.unmount()
  })
})

describe('a repeated sowing in one line', () => {
  it('says one sowing as one', () => {
    const item = { repeats: [140], intervalDays: 14, day: 126 } as unknown as Parameters<
      typeof recurrenceLabel
    >[0]
    expect(recurrenceLabel(item)).toMatch(/^Repeats every 14 days, 1 sowing to /)
    const two = [140 as DayOfYear, 154 as DayOfYear]
    expect(recurrenceLabel({ ...item, repeats: two })).toMatch(/, 2 sowings to /)
  })
})
