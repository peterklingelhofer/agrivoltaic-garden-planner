import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'bun:test'
import { Glob } from 'bun'
import cslEntries from '../../docs/CITATIONS.csl.json'
import { PV_CHAIN_PROVENANCE } from '../sim/pv/provenance'
import { citationsFor as calendarCitationsFor } from '../recommend/calendar'
import { CITATION_IDS } from '../types/citation-ids.generated'
import type { CitationId } from '../types/citation-ids.generated'
import type { CalendarBasis } from '../types/calendar'
import type { Crop } from '../types/crop'
import { loadCropCatalog } from './crops'
import { loadTekRules } from './tek'

const CORPUS = new Set((cslEntries as readonly { readonly id: string }[]).map((entry) => entry.id))

// reads the sources off disk because the runner is bun
const MODULES: Record<string, string> = {}
for (const path of new Glob('src/**/*.{ts,tsx}').scanSync('.')) {
  MODULES[`/${path}`] = readFileSync(path, 'utf8')
}

const ALL: readonly (readonly [string, string])[] = Object.entries(MODULES)
  .map(([path, text]) => [path.replace(/^\/src\//, ''), text] as const)
  // a test file may name a deliberately absent key to prove the type rejects it, and the generated
  // file is where the union is defined, so its keys cite nothing
  .filter(([file]) => !/\.test\.tsx?$/.test(file) && file !== 'types/citation-ids.generated.ts')

/**
 * Fields whose contents are citekeys. `docs/CITATIONS.csl.json` is the single source of
 * truth and `CitationId` is generated from it, so the compiler already rejects a typo,
 * but only where the value is typed: a cast, a `never`, a JSON import or a string built
 * at runtime slips past. This reads the literals back out of the tree and checks them
 * against the corpus itself, which is the thing the compiler can't be asked about
 */
const CITEKEY_FIELDS = /\b(citations|contradictedBy|dliCitations|backsClaims)\s*:\s*\[([^\]]*)\]/g
const CITEKEY_ARRAYS = /(?:NonEmpty<CitationId>|CitationId\[\])\s*=\s*\[([^\]]*)\]/g
const LITERAL = /'([^']+)'/g

interface Reference {
  readonly id: string
  readonly file: string
}

const referencedInSource = (): readonly Reference[] => {
  const out: Reference[] = []
  for (const [file, text] of ALL) {
    for (const pattern of [CITEKEY_FIELDS, CITEKEY_ARRAYS]) {
      pattern.lastIndex = 0
      for (const match of text.matchAll(pattern)) {
        const body = match[2] ?? match[1] ?? ''
        for (const literal of body.matchAll(LITERAL)) {
          const id = literal[1] ?? ''
          if (id.length > 0) out.push({ id, file })
        }
      }
    }
  }
  return out
}

describe('every citekey the code names exists in the corpus', () => {
  it('scans a meaningful share of the tree', () => {
    const found = referencedInSource()
    expect(found.length).toBeGreaterThan(60)
    expect(new Set(found.map((reference) => reference.file)).size).toBeGreaterThanOrEqual(4)
  })

  it('leaves no dangling citekey literal anywhere in src', () => {
    const dangling = referencedInSource().filter((reference) => !CORPUS.has(reference.id))
    expect(dangling).toEqual([])
  })

  it('keeps the generated union and the corpus the same set', () => {
    expect([...CITATION_IDS].sort()).toEqual([...CORPUS].sort())
  })
})

describe('every citekey the runtime hands to a renderer resolves', () => {
  const resolve = (ids: readonly CitationId[], where: string): void => {
    expect(ids.length, `${where} cites nothing`).toBeGreaterThan(0)
    for (const id of ids) expect(CORPUS.has(id), `${where} cites ${id}`).toBe(true)
  }

  it('covers the modules that hold citekeys in code', () => {
    // the compliance regime table is module-private, so it's only reachable through the scan. This
    // proves the scan saw the files that hold keys as literals
    const files = new Set(referencedInSource().map((reference) => reference.file))
    for (const file of ['sim/compliance.ts', 'data/companions.ts']) {
      expect(files, file).toContain(file)
    }
  })

  // provenance.ts and tek.ts pass their keys positionally, where no field name can be
  // matched, so those two are reached at runtime instead
  it('resolves the PV chain provenance', () => {
    expect(PV_CHAIN_PROVENANCE.length).toBeGreaterThan(0)
    for (const cited of PV_CHAIN_PROVENANCE) resolve(cited.citations, cited.value)
  })

  it('resolves every TEK attribution', async () => {
    const rules = await loadTekRules()
    expect(rules.length).toBeGreaterThan(0)
    for (const rule of rules) resolve(rule.attribution.citations, rule.key)
  })

  it('resolves every calendar basis a crop can be dated by', async () => {
    const catalog = await loadCropCatalog()
    const crop = catalog[0] as Crop
    const bases: readonly CalendarBasis[] = [
      {
        kind: 'frost-offset',
        anchor: 'last-spring-freeze',
        offsetDays: 0 as never,
        percentile: 50,
      },
      { kind: 'soil-temperature', minSoilTempC: 5 as never },
      { kind: 'days-to-maturity', backedOffDays: 10 as never },
      { kind: 'light-window', firstAdequateMonth: 4 },
      { kind: 'catalog-window' },
    ]
    // a frost date's credit follows the weather service that answered, so each is asked for
    for (const basis of bases) {
      for (const source of ['nasa-power', 'open-meteo'] as const) {
        for (const id of calendarCitationsFor(basis, crop, source)) {
          expect(CORPUS.has(id), `${basis.kind} cites ${id}`).toBe(true)
        }
      }
    }

    // these two cite the crop's own sources, so against the first crop they resolve nothing and
    // each has to be checked against a crop that carries some
    const bean = catalog.find((entry) => entry.id === 'winged-bean')
    const perennial = catalog.find((entry) => entry.perennialHarvest !== null)
    if (bean === undefined || perennial === undefined) throw new Error('missing fixture crop')
    const ownSources: readonly (readonly [Crop, CalendarBasis])[] = [
      [
        bean,
        {
          kind: 'day-length',
          criticalHours: 12.75,
          shortFrom: 245 as never,
          toHarvestDays: 70.5,
          maturityDays: 77 as never,
          latitudeDeg: 33.45,
          datedBy: 'short-days',
        },
      ],
      [
        perennial,
        { kind: 'harvest-calendar', afterFreezeDays: 53, sourceSeasonDays: 178, percentile: 50 },
      ],
    ]
    for (const [owner, basis] of ownSources) {
      const cited = calendarCitationsFor(basis, owner, 'nasa-power')
      expect(cited.length, `${basis.kind} cites nothing for ${owner.id}`).toBeGreaterThan(0)
      for (const id of cited) {
        expect(CORPUS.has(id), `${basis.kind} cites ${id}`).toBe(true)
      }
    }
  })
})
