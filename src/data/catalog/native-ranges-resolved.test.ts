import { readFileSync } from 'node:fs'
import { isDeepStrictEqual } from 'node:util'
import { describe, expect, it } from 'bun:test'
import type { CropId } from '../../types/ids'
import { isNativeIn } from './native-ranges'
import { NATIVE_RANGES } from './native-ranges.generated'

type Ranges = Readonly<Record<string, readonly string[] | null>>
type Case = readonly [cropId: string, area: string | null, answer: boolean | null]

/**
 * That `data/native-ranges.resolved.json` still says what `native-ranges.generated.ts` exports,
 * and that `isNativeIn` can be answered from the file alone.
 *
 * `bun run generate` writes that file and CI diffs it, which catches a table refetched without
 * regenerating. This catches the other direction: a generator that stops copying a crop, or
 * writes an empty list where the table has `null`. The CI check would accept either, because the
 * committed file and a fresh one would agree with each other and disagree with the table.
 *
 * Written against the file on disk, because the file is what the Rust crate reads
 */
const RESOLVED = JSON.parse(readFileSync('data/native-ranges.resolved.json', 'utf8')) as {
  format: string
  generatedFrom: string
  ranges: Ranges
}

/** What JSON keeps of the exported table */
const TABLE = JSON.parse(JSON.stringify(NATIVE_RANGES)) as Ranges

// one crop for each thing the table can say about a plant, named here once so that a refetch
// which changes the checklist's mind is a one-line edit
const NATIVE_SOMEWHERE = 'tomato' // Kew records it growing wild in Peru and nowhere else
const NATIVE_NOWHERE = 'lemon' // matched in the checklist, and wild nowhere
const NO_ACCEPTED_NAME = 'blackberry' // "Rubus spp." has no species epithet to match
const NOT_IN_THE_TABLE = 'not-in-the-catalog'

/** The ids whose range differs between the table and `written`, counting an id only one has */
const staleIds = (written: Readonly<Record<string, unknown>>): string[] =>
  [...new Set([...Object.keys(TABLE), ...Object.keys(written)])].filter(
    (id) => !isDeepStrictEqual(TABLE[id], written[id]),
  )

const without = (ranges: Ranges, id: string): Ranges =>
  Object.fromEntries(Object.entries(ranges).filter(([key]) => key !== id))

/**
 * `isNativeIn` from the file alone, as a reader in another language would write it. No area
 * answers `null` before the crop is looked at. A crop with no key, or with a `null` value, is
 * one the checklist has no name for, and answers `null`. Every other crop has a list, and the
 * answer is whether the list holds the area, so an empty list answers `false` for every area
 */
const readFromFile = (cropId: string, area: string | null): boolean | null => {
  if (area === null) return null
  const areas = RESOLVED.ranges[cropId]
  return areas === undefined || areas === null ? null : areas.includes(area)
}

describe('the resolved native ranges', () => {
  it('declares a format and where it came from', () => {
    expect(RESOLVED.format).toBe('agv-native-ranges-resolved/1')
    expect(RESOLVED.generatedFrom).toBe('src/data/catalog/native-ranges.generated.ts')
  })

  it('has every crop of the table, in the table order', () => {
    expect(Object.keys(RESOLVED.ranges)).toEqual(Object.keys(NATIVE_RANGES))
  })

  /**
   * Every crop's list, compared whole. A list runs to a hundred area codes, and the one that
   * drifts will be the one nobody sampled
   */
  it('matches the exported table crop for crop', () => {
    expect(staleIds(RESOLVED.ranges), 'run `bun run generate`').toEqual([])
  })

  /**
   * Non-vacuity: the comparison above must be able to fail. A table compared with itself would
   * pass whatever the generator did with it. The two swaps between `[]` and `null` matter most,
   * because each turns "native nowhere" into "never checked" or back. Built on the table, so that
   * a stale file fails the comparison above and nothing else
   */
  it('would notice a changed, dropped, swapped or added entry', () => {
    const ranges = TABLE
    const areas = ranges[NATIVE_SOMEWHERE] as readonly string[]
    expect(staleIds(ranges)).toEqual([])
    const dropped = { ...ranges, [NATIVE_SOMEWHERE]: areas.slice(1) }
    const changed = { ...ranges, [NATIVE_SOMEWHERE]: areas.map((area) => area.toLowerCase()) }
    expect(staleIds(dropped)).toEqual([NATIVE_SOMEWHERE])
    expect(staleIds(changed)).toEqual([NATIVE_SOMEWHERE])
    expect(staleIds({ ...ranges, [NATIVE_NOWHERE]: null })).toEqual([NATIVE_NOWHERE])
    expect(staleIds({ ...ranges, [NO_ACCEPTED_NAME]: [] })).toEqual([NO_ACCEPTED_NAME])
    expect(staleIds(without(ranges, NATIVE_SOMEWHERE))).toEqual([NATIVE_SOMEWHERE])
    expect(staleIds({ ...ranges, [NOT_IN_THE_TABLE]: null })).toEqual([NOT_IN_THE_TABLE])
  })

  /**
   * The three answers, one crop for each way to get them. How the file writes the two kinds of
   * "no answer for this plant" is pinned beside the answers, because that is what a reader in
   * another language relies on: an empty list is a plant the checklist matched and records wild
   * nowhere, so it answers `false`, and `null` or a missing key is a plant it has no name for,
   * so it answers `null`
   */
  it("gives isNativeIn's true, false and null from the file alone", () => {
    expect(RESOLVED.ranges[NATIVE_NOWHERE]).toEqual([])
    expect(RESOLVED.ranges[NO_ACCEPTED_NAME]).toBeNull()
    expect(NOT_IN_THE_TABLE in RESOLVED.ranges).toBe(false)

    const answers: readonly Case[] = [
      [NATIVE_SOMEWHERE, 'PER', true],
      [NATIVE_SOMEWHERE, 'NWJ', false],
      [NATIVE_NOWHERE, 'NWJ', false],
      [NO_ACCEPTED_NAME, 'NWJ', null],
      [NOT_IN_THE_TABLE, 'NWJ', null],
      [NATIVE_SOMEWHERE, null, null],
    ]
    for (const [cropId, area, answer] of answers) {
      const label = `${cropId} in ${String(area)}`
      expect(isNativeIn(cropId as CropId, area), label).toBe(answer)
      expect(readFromFile(cropId, area), `${label}, read from the file`).toBe(answer)
    }
  })

  /**
   * All of it, beyond the crops above: every crop against every area code the file holds, a code
   * no crop lists, and no area. A rule added to `isNativeIn` that the file can't express, such as
   * counting one area as inside another, splits the two readings here
   */
  it('reads every crop in every area as isNativeIn does', () => {
    const codes = [...new Set(Object.values(RESOLVED.ranges).flatMap((areas) => areas ?? []))]
    const splits = Object.keys(RESOLVED.ranges).flatMap((cropId) =>
      [null, 'ZZZ', ...codes]
        .filter((area) => isNativeIn(cropId as CropId, area) !== readFromFile(cropId, area))
        .map((area) => `${cropId} in ${String(area)}`),
    )
    expect(splits).toEqual([])
  })
})
