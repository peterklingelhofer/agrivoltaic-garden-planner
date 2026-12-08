import { keptPerCore, rustWildlifeMatch, type WildlifePreference } from '../sim/rust-agro'
import type { Crop } from '../types/crop'
import type { Fraction } from '../types/units'

/**
 * How well a crop answers the wildlife questions is `wildlife_match` in
 * `crates/agv-agro/src/recommend/wildlife.rs`, tested in `crates/agv-agro/tests/recommend_spec.rs`
 */
export type { WildlifePreference }

const keptWildlifeMatch = keptPerCore(rustWildlifeMatch)

/**
 * The mean of the terms the grower turned on, or null where neither was asked, including where no
 * preference is given, `wildlife_match`. Kept per crop and preference, because the suggester asks it
 * of every crop of every combination it weighs
 */
export const wildlifeMatch = (
  crop: Crop,
  preference: WildlifePreference | undefined,
): Fraction | null => keptWildlifeMatch(crop, preference)
