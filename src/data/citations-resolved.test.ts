import { readFileSync } from 'node:fs'
import { isDeepStrictEqual } from 'node:util'
import { describe, expect, it } from 'bun:test'

/** The fields of a `docs/CITATIONS.csl.json` entry the resolved file is written from */
interface LedgerEntry {
  readonly id: string
  readonly title: string
  readonly author?: readonly { readonly family?: string; readonly literal?: string }[]
  readonly issued?: { readonly 'date-parts'?: readonly (readonly number[])[] }
  readonly 'container-title'?: string
  readonly publisher?: string
  readonly DOI?: string
  readonly URL?: string
  readonly custom: {
    readonly evidenceTier?: string | null
    readonly quotes?: readonly { readonly text: string; readonly locator: string }[]
  }
}

type Entry = Record<string, unknown>

/**
 * That `data/citations.resolved.json` still says what `docs/CITATIONS.csl.json` holds.
 *
 * `bun run generate` writes the file from the ledger and CI diffs it, which catches a ledger edited
 * without regenerating. This holds the file to a fresh reading of the ledger, which also catches
 * the other direction: a generator that stops copying a field. The CI diff would accept a generator
 * that dropped `quotes`, because the committed file and a fresh one would agree with each other and
 * disagree with the ledger.
 *
 * Both are read as text and parsed here, with no import, so `tsc` never walks the 885 kB ledger.
 * Written against the file on disk, because the file is what the game's rules crate compiles in
 */
const read = (path: string): string => readFileSync(`${import.meta.dir}/../../${path}`, 'utf8')

const TEXT = read('data/citations.resolved.json')
const RESOLVED = JSON.parse(TEXT) as {
  format: string
  generatedFrom: string
  citations: readonly Entry[]
}
const LEDGER = JSON.parse(read('docs/CITATIONS.csl.json')) as readonly LedgerEntry[]

/**
 * A ledger entry as the field guide reads it, in the order the file writes its fields: the
 * authors' family names, an organization by its whole name, the year it was issued, where it
 * appeared with the publisher standing in where the ledger names no container, the DOI or else the
 * URL, the tier, and the quotes as the ledger holds them
 */
const fresh = (entry: LedgerEntry): Entry => ({
  id: entry.id,
  authors: (entry.author ?? []).map((author) => author.family ?? author.literal),
  year: entry.issued?.['date-parts']?.[0]?.[0] ?? null,
  title: entry.title,
  container: entry['container-title'] ?? entry.publisher ?? null,
  ...(entry.DOI !== undefined
    ? { doi: entry.DOI }
    : entry.URL !== undefined
      ? { url: entry.URL }
      : {}),
  tier: entry.custom.evidenceTier ?? null,
  quotes: entry.custom.quotes ?? [],
})

/** The ids of the ledger entries whose written form differs from a fresh reading of them */
const staleIds = (written: readonly unknown[]): string[] =>
  LEDGER.filter((entry, index) => !isDeepStrictEqual(fresh(entry), written[index])).map(
    (entry) => entry.id,
  )

describe('the resolved citations', () => {
  it('declares a format and where it came from', () => {
    expect(RESOLVED.format).toBe('agv-citations-resolved/1')
    expect(RESOLVED.generatedFrom).toBe('docs/CITATIONS.csl.json')
  })

  it('has every ledger entry, once, in the ledger order', () => {
    const ids = RESOLVED.citations.map((citation) => citation.id)
    expect(ids).toEqual(LEDGER.map((entry) => entry.id))
    expect(new Set(ids).size).toBe(ids.length)
  })

  /**
   * Every field of every entry. The ledger is 530 works with 677 quotes, and the one that drifts
   * will be the one nobody sampled
   */
  it('matches a fresh reading of the ledger entry for entry', () => {
    expect(staleIds(RESOLVED.citations), 'run `bun run generate`').toEqual([])
  })

  /** The generator's layout too: the file is, byte for byte, what a fresh run writes */
  it('is the text a fresh run writes', () => {
    const document = {
      format: RESOLVED.format,
      generatedFrom: RESOLVED.generatedFrom,
      citations: LEDGER.map(fresh),
    }
    expect(TEXT === `${JSON.stringify(document, null, 2)}\n`, 'run `bun run generate`').toBe(true)
  })

  /**
   * Non-vacuity: the comparison above must be able to fail. An entry compared with itself would
   * pass whatever the generator did with it
   */
  it('would notice a changed or dropped field', () => {
    const first = RESOLVED.citations[0] as Entry
    const rest = RESOLVED.citations.slice(1)
    const changed = { ...first, tier: first.tier === 'A' ? 'B' : 'A' }
    const dropped = Object.fromEntries(
      Object.entries(first).filter(([field]) => field !== 'quotes'),
    )
    expect(staleIds([changed, ...rest])).toEqual([LEDGER[0]?.id])
    expect(staleIds([dropped, ...rest])).toEqual([LEDGER[0]?.id])
  })
})
