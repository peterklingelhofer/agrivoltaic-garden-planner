import { mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterAll, describe, expect, it } from 'bun:test'
import type { CitationId } from '../../types/citation-ids.generated'
import { citationMarker, loadCitations } from '../citations'
import { CROP_ROWS } from './rows'
import { expandRow, fullSunYieldOf } from './schema'
import { FULL_SUN_YIELD, type FullSunYieldRow } from './yields.generated'

/**
 * The full-sun yield table against the record it's generated from, the generator against a
 * fixture record of its own, and the catalog that reads the table. The record is read as text and
 * parsed here, as the ECOCROP suite reads its record, so `tsc` never has to walk the JSON
 */
interface YieldRecord {
  readonly crops: Readonly<Record<string, unknown>>
}

const RECORD = JSON.parse(
  readFileSync(`${import.meta.dir}/../../../docs/crop-yields.json`, 'utf8'),
) as YieldRecord

const GENERATOR = `${import.meta.dir}/../../../scripts/generate-yields.mjs`

const CROP_IDS = new Set(CROP_ROWS.map((row) => row[0]))

describe('the full-sun yield table', () => {
  it('names only crops the catalog has', () => {
    expect(Object.keys(FULL_SUN_YIELD).filter((id) => !CROP_IDS.has(id))).toEqual([])
  })

  it('carries every crop docs/crop-yields.json records, and no other', () => {
    expect(Object.keys(FULL_SUN_YIELD).sort()).toEqual(Object.keys(RECORD.crops).sort())
  })

  it('holds every band above zero and in order, Tier A or B, with a citation', () => {
    const outOfShape = Object.entries(FULL_SUN_YIELD)
      .filter(
        ([, row]) =>
          !(
            row.lowerKgPerM2 > 0 &&
            row.lowerKgPerM2 <= row.upperKgPerM2 &&
            (row.tier === 'A' || row.tier === 'B') &&
            row.citations.length > 0 &&
            row.derivation.length > 0
          ),
      )
      .map(([id]) => id)
    expect(outOfShape).toEqual([])
  })
})

/*
  The generator run on records written here, each to its own file, as `bun run generate` runs it
  on the real one. The citekeys are real works in the ledger, so the generator can name them, and
  every printed text says it's a fixture, so no number below reads as one a work prints
*/
const scratch = realpathSync(mkdtempSync(join(tmpdir(), 'agv-yields-')))
afterAll(() => {
  rmSync(scratch, { recursive: true, force: true })
})

interface Run {
  readonly exitCode: number
  readonly stderr: string
  readonly text: string
  readonly path: string
}

/**
 * Each run in a folder of its own: Bun's resolver keeps a folder's listing from the first import
 * out of it, so a file written there after that import can't be imported
 */
const generate = (record: object): Run => {
  const folder = mkdtempSync(join(scratch, 'run-'))
  const recordPath = join(folder, 'record.json')
  const path = join(folder, 'yields.ts')
  writeFileSync(recordPath, JSON.stringify(record))
  const run = Bun.spawnSync([process.execPath, GENERATOR, '--record', recordPath, '--out', path])
  const text = run.exitCode === 0 ? readFileSync(path, 'utf8') : ''
  return { exitCode: run.exitCode, stderr: run.stderr.toString(), text, path }
}

/** The output's doc comments as running prose, the line breaks the print width puts in taken out */
const prose = (run: Run): string => run.text.replaceAll('\n * ', ' ')

const tableOf = async (run: Run): Promise<Readonly<Record<string, FullSunYieldRow>>> => {
  expect(run.stderr).toBe('')
  expect(run.exitCode).toBe(0)
  const module = (await import(run.path)) as {
    readonly FULL_SUN_YIELD: Readonly<Record<string, FullSunYieldRow>>
  }
  return module.FULL_SUN_YIELD
}

const rowOf = (table: Readonly<Record<string, FullSunYieldRow>>, id: string): FullSunYieldRow => {
  const row = table[id]
  if (row === undefined) throw new Error(`the fixture table has no ${id}`)
  return row
}

const B_TABLE = 'uga-b577-planting-chart'
const B_GUIDE = 'andrews2021-osu-em9305-gdd'
const A_SURVEY = 'torres-lopez-purdue-dli'

const SOURCES = {
  [B_TABLE]: { kind: 'fixture guidance table', tier: 'B', basis: 'fixture' },
  [B_GUIDE]: { kind: 'fixture guidance table', tier: 'B', basis: 'fixture' },
  [A_SURVEY]: { kind: 'fixture survey', tier: 'A', basis: 'fixture' },
}

const figure = (citation: string, value: number, unit: string, extra: object = {}): object => ({
  citation,
  locator: 'fixture',
  printed: `fixture ${String(value)}`,
  value,
  unit,
  ...extra,
})

const tenFeet = (citation: string, value: number, rowSpacingIn: number): object =>
  figure(citation, value, 'lb per 10 ft row', { rowSpacingIn, rowSpacingBasis: 'table' })

const recordOf = (crops: Readonly<Record<string, readonly object[]>>): object => ({
  format: 'agv-crop-yields/1',
  readme: 'fixture',
  units: [],
  sources: SOURCES,
  crops: Object.fromEntries(Object.entries(crops).map(([id, figures]) => [id, { figures }])),
})

// the conversions written out once more from the unit definitions, apart from the generator's own
const POUND = 0.45359237
const FOOT = 0.3048
const ACRE = 4046.8564224
const perTenFeet = (pounds: number, inches: number): number =>
  (pounds * POUND) / (10 * FOOT * ((inches / 12) * FOOT))

/** Four significant figures, as the generator stores a bound */
const stored = (value: number): number => Number(value.toPrecision(4))

describe('the yield generator', () => {
  it('converts each unit by the spacing or density printed beside it', async () => {
    const table = await tableOf(
      generate(
        recordOf({
          tomato: [
            tenFeet(B_TABLE, 20, 36),
            figure(A_SURVEY, 350, 'cwt per acre'),
            figure(B_GUIDE, 2.2, 'kg per m2'),
          ],
          'bean-bush': [
            figure(B_GUIDE, 60, 'lb per 100 ft row', {
              rowSpacingIn: 30,
              rowSpacingBasis: 'catalog',
            }),
            figure(A_SURVEY, 4, 'tons per acre'),
          ],
          'pepper-sweet': [
            figure(B_GUIDE, 2, 'lb per plant', { plantsPerM2: 2.5 }),
            figure(A_SURVEY, 25000, 'kg per ha'),
          ],
        }),
      ),
    )
    const tomato = rowOf(table, 'tomato')
    expect(tomato.lowerKgPerM2).toBe(2.2)
    expect(tomato.upperKgPerM2).toBe(stored((350 * 100 * POUND) / ACRE))
    expect(perTenFeet(20, 36)).toBeCloseTo(3.255, 3)
    expect(tomato.derivation).toContain(`at 36 in between rows, ${String(3.3)} kg/m²`)

    const bean = rowOf(table, 'bean-bush')
    expect(bean.lowerKgPerM2).toBe(stored((4 * 2000 * POUND) / ACRE))
    expect(bean.upperKgPerM2).toBe(stored((60 * POUND) / (100 * FOOT * 2.5 * FOOT)))
    expect(bean.derivation).toContain('per 100 ft of row, read at the catalog’s 30 in between rows')

    const pepper = rowOf(table, 'pepper-sweet')
    expect(pepper.lowerKgPerM2).toBe(stored(2 * POUND * 2.5))
    expect(pepper.upperKgPerM2).toBe(2.5)
    expect(pepper.derivation).toContain('per plant, read at 2.5 plants per m²')
  })

  it('converts pounds per acre, metric tons per hectare and pounds per foot of row', async () => {
    const table = await tableOf(
      generate(
        recordOf({
          tomato: [figure(A_SURVEY, 30000, 'lb per acre'), figure(B_GUIDE, 40, 't per ha')],
          'bean-bush': [
            figure(B_TABLE, 0.5, 'lb per 1 ft row', { rowSpacingIn: 18, rowSpacingBasis: 'table' }),
            figure(B_GUIDE, 1500, 'lb per acre'),
          ],
        }),
      ),
    )
    const tomato = rowOf(table, 'tomato')
    expect(tomato.lowerKgPerM2).toBe(stored((30000 * POUND) / ACRE))
    expect(tomato.upperKgPerM2).toBe(4)
    expect(tomato.derivation).toContain('in pounds per acre, 3.4 kg/m²')
    expect(tomato.derivation).toContain('in metric tons per hectare, 4 kg/m²')

    const bean = rowOf(table, 'bean-bush')
    expect(bean.lowerKgPerM2).toBe(stored((1500 * POUND) / ACRE))
    expect(bean.upperKgPerM2).toBe(stored((0.5 * POUND) / (FOOT * 1.5 * FOOT)))
    expect(bean.derivation).toContain('per 1 ft of row at 18 in between rows')
  })

  it('takes the lowest tier among the sources and each citekey once, in order', async () => {
    const table = await tableOf(
      generate(
        recordOf({
          tomato: [
            tenFeet(B_TABLE, 20, 36),
            figure(A_SURVEY, 350, 'cwt per acre'),
            tenFeet(B_TABLE, 30, 48),
          ],
          'bean-bush': [figure(A_SURVEY, 4, 'tons per acre'), figure(A_SURVEY, 5, 'tons per acre')],
        }),
      ),
    )
    expect(rowOf(table, 'tomato').tier).toBe('B')
    expect(rowOf(table, 'tomato').citations).toEqual([B_TABLE, A_SURVEY])
    expect(rowOf(table, 'bean-bush').tier).toBe('A')
    expect(rowOf(table, 'bean-bush').citations).toEqual([A_SURVEY])
  })

  it('widens a one-figure crop by the median spread of the crops with two or more', async () => {
    // spreads (high - low) / (high + low) of 0.1, 0.2 and 0.5, so the median is 20%
    const run = generate(
      recordOf({
        tomato: [figure(B_GUIDE, 9, 'kg per m2'), figure(B_GUIDE, 11, 'kg per m2')],
        'bean-bush': [figure(B_GUIDE, 2, 'kg per m2'), figure(B_GUIDE, 3, 'kg per m2')],
        'pepper-sweet': [figure(B_GUIDE, 1, 'kg per m2'), figure(B_GUIDE, 3, 'kg per m2')],
        okra: [figure(B_GUIDE, 1.5, 'kg per m2')],
      }),
    )
    const okra = rowOf(await tableOf(run), 'okra')
    expect(okra.lowerKgPerM2).toBe(1.2)
    expect(okra.upperKgPerM2).toBe(1.8)
    expect(okra.derivation).toContain('plus or minus 20%')
    expect(okra.derivation).toContain('of the 3 crops with two or more figures, 1.2 to 1.8 kg/m²')
    expect(prose(run)).toContain('the median half-width over the midpoint among them is 20%')
  })

  it('names each work as its inline marker does, with the words the work prints', async () => {
    const registry = await loadCitations()
    const tomato = rowOf(
      await tableOf(
        generate(recordOf({ tomato: [tenFeet(B_TABLE, 20, 36), tenFeet(B_GUIDE, 25, 36)] })),
      ),
      'tomato',
    )
    for (const id of tomato.citations) {
      const record = registry.get(id)
      if (record === undefined) throw new Error(`${id} isn't in the ledger`)
      expect(tomato.derivation).toContain(`${citationMarker(record)} prints ‘fixture`)
    }
    expect(tomato.derivation).toContain('The band runs from the lowest of the 2 figures')
  })

  it("carries a figure's basis to its crop's row, and none where the crop is weighed as picked", async () => {
    const table = await tableOf(
      generate(
        recordOf({
          tomato: [tenFeet(B_TABLE, 20, 36), tenFeet(B_GUIDE, 25, 36)],
          okra: [
            figure(B_GUIDE, 1, 'kg per m2', { basis: 'seed' }),
            figure(B_GUIDE, 2, 'kg per m2', { basis: 'seed' }),
          ],
        }),
      ),
    )
    expect(rowOf(table, 'okra').basis).toBe('seed')
    expect(rowOf(table, 'tomato').basis).toBeUndefined()
  })

  it('writes an empty table for a record with no crops', async () => {
    const run = generate(recordOf({}))
    expect(await tableOf(run)).toEqual({})
    expect(prose(run)).toContain('The record holds no figure yet')
  })

  const refusals: readonly (readonly [string, object, RegExp])[] = [
    [
      'an unknown unit',
      recordOf({ tomato: [figure(B_TABLE, 20, 'lb per row')] }),
      /unit "lb per row", which isn't one of/,
    ],
    [
      'a per-row figure without its spacing',
      recordOf({ tomato: [figure(B_TABLE, 20, 'lb per 10 ft row')] }),
      /a per-row figure needs rowSpacingIn/,
    ],
    [
      'a per-plant figure without its density',
      recordOf({ tomato: [figure(B_TABLE, 2, 'lb per plant')] }),
      /a per-plant figure needs plantsPerM2/,
    ],
    [
      'a crop id the catalog lacks',
      recordOf({ 'not-a-crop': [figure(B_TABLE, 2, 'kg per m2')] }),
      /not-a-crop isn't a crop id in data\/crop-catalog.json/,
    ],
    [
      'a citekey the sources lack',
      recordOf({ tomato: [figure('allen1998-fao56', 2, 'kg per m2')] }),
      /cites "allen1998-fao56", which the sources don't list/,
    ],
    [
      'a basis it does not know',
      recordOf({ tomato: [figure(B_TABLE, 2, 'kg per m2', { basis: 'cured' })] }),
      /has basis "cured", which isn't one of dried leaf, seed/,
    ],
    [
      'figures on two bases',
      recordOf({
        tomato: [
          figure(B_TABLE, 2, 'kg per m2', { basis: 'seed' }),
          figure(B_TABLE, 3, 'kg per m2'),
        ],
      }),
      /tomato has figures on more than one basis/,
    ],
    [
      'one-figure crops with no crop of two or more',
      recordOf({ tomato: [figure(B_TABLE, 2, 'kg per m2')] }),
      /tomato has one figure and no crop has two or more/,
    ],
  ]

  for (const [what, record, message] of refusals) {
    it(`refuses ${what}`, () => {
      const run = generate(record)
      expect(run.exitCode).not.toBe(0)
      expect(run.stderr).toMatch(message)
    })
  }
})

describe('expandRow on the full-sun yield', () => {
  it('gives a crop the table has no row for no full-sun yield', () => {
    const without = CROP_ROWS.filter((row) => FULL_SUN_YIELD[row[0]] === undefined)
    expect(without.length).toBeGreaterThan(0)
    for (const row of without) expect(expandRow(row).fullSunYield, row[0]).toBeNull()
  })

  it('carries each row of the table as a derived record', () => {
    for (const row of CROP_ROWS.filter((one) => FULL_SUN_YIELD[one[0]] !== undefined)) {
      expect(expandRow(row).fullSunYield, row[0]).toEqual(fullSunYieldOf(FULL_SUN_YIELD[row[0]]))
    }
  })

  it('reads a row as the interval, tier, citations and derivation it holds', () => {
    const citations: readonly [CitationId, ...CitationId[]] = [B_TABLE, A_SURVEY]
    expect(
      fullSunYieldOf({
        lowerKgPerM2: 3.255,
        upperKgPerM2: 3.923,
        tier: 'B',
        citations,
        derivation: 'fixture',
      }),
    ).toEqual({
      provenance: 'derived',
      value: { lower: 3.255, upper: 3.923 },
      tier: 'B',
      citations,
      derivation: 'fixture',
      caveat:
        'A full-sun yield from published figures, guidance tables and surveys, each converted to kilograms per square meter by the spacing or the area its source gives',
    } as unknown as ReturnType<typeof fullSunYieldOf>)
    expect(fullSunYieldOf(undefined)).toBeNull()
  })
})
