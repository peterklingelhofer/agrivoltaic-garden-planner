/**
 * Emits the citation ledger as the game's field guide reads it: for every entry of
 * `docs/CITATIONS.csl.json`, in the ledger's order, its id, its authors' family names (an
 * organization by its whole name), the year it was issued, its title, where it appeared (the
 * container title, or the publisher where the ledger names no container), its DOI or else its
 * URL, its evidence tier, and its quotes as the ledger holds them. Nothing else, so the file stays
 * small. The ledger stays upstream and this file is never edited by hand
 *
 *     bun scripts/generate-citations-resolved.mjs
 */
import { readFileSync, writeFileSync } from 'node:fs'

const ROOT = new URL('..', import.meta.url)
const LEDGER = 'docs/CITATIONS.csl.json'
const OUT = 'data/citations.resolved.json'

const ledger = JSON.parse(readFileSync(new URL(LEDGER, ROOT), 'utf8'))

/** One ledger entry, the fields in the order the file writes them */
const resolve = (entry) => ({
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

const citations = ledger.map(resolve)

const document = {
  // a version, so the Rust reader can refuse a shape it wasn't written for
  format: 'agv-citations-resolved/1',
  generatedFrom: LEDGER,
  citations,
}

const text = `${JSON.stringify(document, null, 2)}\n`
writeFileSync(new URL(OUT, ROOT), text)
console.log(
  `${OUT} written: ${String(citations.length)} citations, ` +
    `${String(citations.reduce((total, citation) => total + citation.quotes.length, 0))} quotes, ` +
    `${String(Buffer.byteLength(text))} bytes`,
)
