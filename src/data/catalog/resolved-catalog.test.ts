import { readFileSync } from 'node:fs'
import { isDeepStrictEqual } from 'node:util'
import { describe, expect, it } from 'bun:test'
import { loadCropCatalog } from '../crops'
import { CATALOG_PROVENANCE } from './provenance'

/**
 * That `data/crops.resolved.json` still says what `expandRow` makes of `rows.ts`.
 *
 * `bun run generate` writes that file and CI diffs it, which catches a catalog edited without
 * regenerating. This catches the other direction: a generator that stops copying a field. The CI
 * check would accept a generator that dropped `light`, because the committed file and a fresh one
 * would agree with each other and disagree with the catalog.
 *
 * Written against the file on disk, because the file is what the Rust crate reads
 */
const RESOLVED = JSON.parse(readFileSync('data/crops.resolved.json', 'utf8')) as {
  format: string
  generatedFrom: string
  provenance: typeof CATALOG_PROVENANCE
  crops: readonly Record<string, unknown>[]
}

const CATALOG = await loadCropCatalog()

/** The ids of the crops whose entry differs from what JSON keeps of the loaded crop */
const staleIds = (entries: readonly unknown[]): string[] =>
  CATALOG.filter(
    (crop, index) => !isDeepStrictEqual(JSON.parse(JSON.stringify(crop)), entries[index]),
  ).map((crop) => crop.id)

describe('the resolved crop catalog', () => {
  it('declares a format and where it came from', () => {
    expect(RESOLVED.format).toBe('agv-crops-resolved/1')
    expect(RESOLVED.generatedFrom).toBe('src/data/catalog/rows.ts via expandRow')
  })

  it('carries the same license the application shows', () => {
    expect(RESOLVED.provenance).toEqual(CATALOG_PROVENANCE)
  })

  it('has every crop, once, in the catalog order', () => {
    const ids = RESOLVED.crops.map((crop) => crop.id)
    expect(ids).toEqual(CATALOG.map((crop) => crop.id))
    expect(new Set(ids).size).toBe(ids.length)
  })

  /**
   * Every field of every crop. A catalog is hundreds of crops with records inside records, and
   * the one that drifts will be the one nobody sampled
   */
  it('matches the loaded catalog crop for crop', () => {
    expect(staleIds(RESOLVED.crops), 'run `bun run generate`').toEqual([])
  })

  /**
   * Non-vacuity: the comparison above must be able to fail. A crop compared with itself would
   * pass whatever the generator did with it
   */
  it('would notice a changed or dropped field', () => {
    const first = RESOLVED.crops[0] as Record<string, unknown>
    const rest = RESOLVED.crops.slice(1)
    const changed = { ...first, nitrogenFixing: !first.nitrogenFixing }
    const dropped = Object.fromEntries(Object.entries(first).filter(([field]) => field !== 'light'))
    expect(staleIds([changed, ...rest])).toEqual([CATALOG[0]?.id])
    expect(staleIds([dropped, ...rest])).toEqual([CATALOG[0]?.id])
  })
})
