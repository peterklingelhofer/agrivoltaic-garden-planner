import { beforeAll, describe, expect, it } from 'bun:test'
import { CROP_ROWS } from '../data/catalog/rows'
import { expandRow } from '../data/catalog/schema'
import { cropLightTable } from '../data/crop-light-table'
import { loadStaticTables } from '../data/static-tables'
import { siteFixture } from '../recommend/testkit'
import { rustInstallStatic } from '../sim/rust-agro'
import { cropsForConditions, type SiteFit } from '../state/site-fit'
import { fraction } from '../types/units'
import { type Harness, mount } from '../ui/testkit'
import { CropFitTable } from './CropFitTable'
import { type FitRow, fitRows, shownRows, type VerdictFilter } from './fit-rows'

/**
 * The first eight rows of the catalog are the fruiting crops, every one with a 20 percent shade
 * ceiling, so open ground suits all eight and 60 percent shade suits none
 */
const ROWS = CROP_ROWS.slice(0, 8)
const catalog = ROWS.map(expandRow)
const lightRows = new Map(cropLightTable(ROWS).rows.map((row) => [row.id, row]))

// the finder ranks the catalog the crop-science core holds, so this file hands it the eight
beforeAll(async () => {
  rustInstallStatic({ ...(await loadStaticTables()), crops: catalog })
})

const fitAt = (shade: number): SiteFit =>
  cropsForConditions({
    site: siteFixture(),
    shade: fraction(shade),
    soil: { kind: 'own', phUnits: 6.5 },
    irrigation: 'drip',
  })

const table = (fit: SiteFit, verdict: VerdictFilter = 'all', query = ''): Promise<Harness> =>
  mount(
    <CropFitTable
      rows={fitRows(fit, catalog, lightRows)}
      placeLabel="Test site"
      query={query}
      verdict={verdict}
    />,
  )

const rows = (harness: Harness): readonly HTMLElement[] => [
  ...harness.container.querySelectorAll<HTMLElement>('tbody tr'),
]

const ids = (harness: Harness): readonly string[] =>
  rows(harness).map((row) => row.getAttribute('data-crop') ?? '')

const cells = (harness: Harness, selector: string): readonly string[] =>
  rows(harness).map((row) => row.querySelector(selector)?.textContent ?? '')

describe('the crop finder table', () => {
  it("has a row per crop, in the plan's order", async () => {
    const fit = fitAt(0)
    const harness = await table(fit)
    expect(ids(harness)).toHaveLength(8)
    expect(ids(harness)).toEqual(fit.ranked.map((plan) => plan.recommendation.cropId as string))
    for (const plan of fit.ranked) {
      expect(harness.find(`row-crops-${plan.recommendation.cropId}`)).not.toBeNull()
    }
  })

  it("says each verdict and its reason in the planner's words", async () => {
    const open = await table(fitAt(0))
    expect(new Set(cells(open, '.crops-verdict'))).toEqual(new Set(['Recommended']))
    expect(new Set(cells(open, 'td:nth-of-type(2)'))).toEqual(new Set(['Fits']))
    await open.unmount()

    const shaded = await table(fitAt(0.6))
    expect(new Set(cells(shaded, '.crops-verdict'))).toEqual(new Set(['Not suited']))
    for (const why of cells(shaded, 'td:nth-of-type(2)')) {
      expect(why).toMatch(/^(Not enough light in [A-Z][a-z]{2}|More shade here than it can take)$/)
    }
    // the typed shade beside the ceiling it was held to
    for (const shade of cells(shaded, 'td:nth-of-type(4)')) {
      expect(shade).toMatch(/^60%\sof 20%\sallowed$/)
    }
  })

  it('hides the rows the verdict filter leaves out', async () => {
    const fit = fitAt(0)
    const suited = await table(fit, 'recommended')
    expect(ids(suited)).toHaveLength(8)
    await suited.unmount()

    const unsuited = await table(fit, 'excluded')
    expect(ids(unsuited)).toEqual([])
    expect(unsuited.get('status-crops-empty').textContent).toContain('No crop matches')
    await unsuited.unmount()

    const named = await table(fit, 'all', 'PEPPER')
    expect([...ids(named)].sort()).toEqual(['pepper-hot', 'pepper-sweet'])
  })

  it('sorts by a column on a press and reverses on the second', async () => {
    const harness = await table(fitAt(0))
    const header = (): HTMLElement =>
      harness.get('action-crops-sort-crop').closest('th') as HTMLElement
    const names = (): readonly string[] =>
      rows(harness).map((row) => row.querySelector('th')?.firstChild?.textContent ?? '')
    const planFirst = ids(harness)[0]
    expect(header().hasAttribute('aria-sort')).toBe(false)

    await harness.click('action-crops-sort-crop')
    const ascending = [...names()].sort((a, b) => a.localeCompare(b, 'en'))
    expect(names()).toEqual(ascending)
    expect(header().getAttribute('aria-sort')).toBe('ascending')

    await harness.click('action-crops-sort-crop')
    expect(names()).toEqual([...ascending].reverse())
    expect(header().getAttribute('aria-sort')).toBe('descending')
    expect(ids(harness)[0]).not.toBe(planFirst)
  })
})

describe('the crop finder search', () => {
  it('reads the apostrophe a phone keyboard curls as a straight one', () => {
    const row = { searchText: "claytonia\nminer's lettuce" } as FitRow
    expect(shownRows([row], 'Miner\u2019s lettuce', 'all')).toEqual([row])
  })

  it('tries a plural that finds nothing in the singular, among the rows the verdict leaves', () => {
    const row = (searchText: string, verdict: FitRow['verdict']): FitRow =>
      ({ searchText, verdict }) as FitRow
    const tomato = row('tomato\nsolanum lycopersicum', 'recommended')
    const bush = row('bush bean\nphaseolus vulgaris', 'recommended')
    const pole = row('pole bean\nphaseolus vulgaris', 'excluded')
    const broad = row('broad beans\nvicia faba', 'excluded')
    const rows = [tomato, bush, pole, broad]
    expect(shownRows(rows, 'Tomatoes', 'all')).toEqual([tomato])
    // no crop is named "green bean", so the plural word on its own is what finds them
    expect(shownRows(rows, 'green beans', 'all')).toEqual([bush, pole, broad])
    // the whole phrase in the singular comes before its last word alone
    expect(shownRows(rows, 'pole beans', 'all')).toEqual([pole])
    // the verdict narrows the rows first: "beans" as typed is only on a row it has left out
    expect(shownRows(rows, 'beans', 'recommended')).toEqual([bush])
    // what was typed is tried first, so a name that matches as typed stays as narrow as it was
    expect(shownRows(rows, 'beans', 'all')).toEqual([broad])
    expect(shownRows(rows, 'bush bean', 'all')).toEqual([bush])
    expect(shownRows(rows, 'kales', 'all')).toEqual([])
    expect(shownRows(rows, '', 'all')).toEqual(rows)
  })
})
