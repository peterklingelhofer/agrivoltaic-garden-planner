import type { StaticTables } from '../sim/rust-agro'
import { NATIVE_RANGES } from './catalog/native-ranges.generated'
import { FUNCTIONAL_GROUPS, loadCompanionRules, loadRotationConstraints } from './companions'
import { loadCropCatalog } from './crops'

/**
 * The tables the crop-science core's plan, season and ranking calls read, from the data layer's own
 * loaders: what `ensureAgroCore` installs into the core right after it. One loader for every module
 * graph that installs them, the planner's page, the crop finder's and the test preload, since
 * `src/sim` may not import `src/data` to build its own
 */
export const loadStaticTables = async (): Promise<StaticTables> => {
  const [crops, rules, rotation] = await Promise.all([
    loadCropCatalog(),
    loadCompanionRules(),
    loadRotationConstraints(),
  ])
  return {
    crops,
    rules,
    rotation,
    functionalGroups: FUNCTIONAL_GROUPS,
    nativeRanges: NATIVE_RANGES,
  }
}
