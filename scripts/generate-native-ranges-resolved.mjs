/**
 * Emits the native-range table as the app reads it: the `NATIVE_RANGES` map behind `isNativeIn`,
 * from crop id to the TDWG level 3 area codes where Kew's checklist records the crop growing
 * wild. The table keeps its own shape. A list holds the areas, and is empty when the checklist
 * records the crop native nowhere. A `null` marks a binomial the checklist has no name for. A
 * reader in another language answers `isNativeIn` straight from it. The TypeScript stays
 * upstream and this file is never edited by hand
 *
 *     bun scripts/generate-native-ranges-resolved.mjs
 */
import { writeFileSync } from 'node:fs'
// bun, because the table is a TypeScript module and `engines` allows a Node that can't read one
import { NATIVE_RANGES } from '../src/data/catalog/native-ranges.generated.ts'

const ROOT = new URL('..', import.meta.url)
const OUT = 'data/native-ranges.resolved.json'

const document = {
  // a version, so the Rust reader can refuse a shape it wasn't written for
  format: 'agv-native-ranges-resolved/1',
  generatedFrom: 'src/data/catalog/native-ranges.generated.ts',
  // no `provenance` key, because the table's module exports no source or license record. The
  // CC BY 4.0 credit for Kew's checklist is `WCVP_ATTRIBUTION` in src/data/static-layers.ts
  ranges: NATIVE_RANGES,
}

writeFileSync(new URL(OUT, ROOT), `${JSON.stringify(document, null, 2)}\n`)

const crops = Object.values(NATIVE_RANGES)
const withRange = crops.filter((areas) => areas !== null && areas.length > 0)
console.log(
  `${OUT} written: ${String(crops.length)} crops, ${String(withRange.length)} with a range, ` +
    `${String(withRange.reduce((total, areas) => total + areas.length, 0))} areas`,
)
