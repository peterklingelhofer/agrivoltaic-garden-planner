/**
 * Emits the crop catalog as the app computes with it: the `Crop` objects after `expandRow`. The
 * Rust crate reads this form because it's what the rules read, and `crop-catalog.json` stays the
 * flat projection of the rows. The TypeScript stays upstream and this file is never edited by hand
 *
 *     bun scripts/generate-crops-resolved.mjs
 */
import { writeFileSync } from 'node:fs'
// bun, because the catalog's modules import without file extensions, which plain Node can't resolve
import { CATALOG_PROVENANCE, loadCropCatalog } from '../src/data/crops.ts'

const ROOT = new URL('..', import.meta.url)
const OUT = 'data/crops.resolved.json'

const crops = await loadCropCatalog()

const document = {
  // a version, so the Rust reader can refuse a shape it wasn't written for
  format: 'agv-crops-resolved/1',
  generatedFrom: 'src/data/catalog/rows.ts via expandRow',
  provenance: CATALOG_PROVENANCE,
  crops,
}

writeFileSync(new URL(OUT, ROOT), `${JSON.stringify(document, null, 2)}\n`)
console.log(`${OUT} written: ${String(crops.length)} crops`)
