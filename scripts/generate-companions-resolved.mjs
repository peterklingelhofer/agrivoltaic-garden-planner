/**
 * Emits the companion rules and the rotation constraints as the app computes with them: the lists
 * `loadCompanionRules` and `loadRotationConstraints` return, with the functional-group table the
 * endpoint matcher reads. The rules keep their authored order
 * and stay unpartitioned, because the Rust crate partitions by grade as `partitionCompanionRules`
 * does. The TypeScript stays upstream and this file is never edited by hand
 *
 *     bun scripts/generate-companions-resolved.mjs
 */
import { writeFileSync } from 'node:fs'
// bun, because the data modules import without file extensions, which plain Node can't resolve
import {
  FUNCTIONAL_GROUPS,
  loadCompanionRules,
  loadRotationConstraints,
} from '../src/data/companions.ts'

const ROOT = new URL('..', import.meta.url)
const OUT = 'data/companions.resolved.json'

const rules = await loadCompanionRules()
const rotation = await loadRotationConstraints()

const document = {
  // a version, so the Rust reader can refuse a shape it wasn't written for
  format: 'agv-companions-resolved/1',
  generatedFrom: 'src/data/companions.ts',
  rules,
  rotation,
  // the table `ruleEndpointMatches` resolves a `group` endpoint against, which a matcher outside
  // this repository needs beside the rules
  functionalGroups: FUNCTIONAL_GROUPS,
}

writeFileSync(new URL(OUT, ROOT), `${JSON.stringify(document, null, 2)}\n`)
console.log(
  `${OUT} written: ${String(rules.length)} rules, ${String(rotation.length)} rotation constraints`,
)
