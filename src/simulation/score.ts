import {
  keptPerCore,
  rustLerWords,
  rustSeasonConstants,
  rustStandingOf,
  type Standing,
} from '../sim/rust-agro'
import type { Banded } from '../types/band'
import type { SeasonReport } from '../types/simulation'

/**
 * Where the garden stands after the seasons it has run is `standing_of` in
 * `crates/agv-agro/src/simulation/score.rs`, tested in `crates/agv-agro/tests/season_spec.rs`: a crop
 * partial against the same crops unshaded, an electricity partial against a sole-use solar plant on
 * the same land, their sum, and the food floor that keeps a solar farm from winning by covering
 * every bed
 */
export type { Standing }

/** Seasons before a standing is read, a rule of the mode (`SEASONS_TO_STAND`) */
export const seasonsToStand = (): number => rustSeasonConstants().seasonsToStand

/** "1.1 to 1.4", one decimal, and one figure where the two bounds round the same (`ler_words`) */
export const lerWords = (ler: Banded<number>): string => rustLerWords(ler)

const keptStandingOf = keptPerCore(rustStandingOf)

/**
 * The standing after the seasons in `reports`, `standing_of`. Kept per reports list, which the
 * panel and the print sheet read on every render
 */
export const standingOf = (reports: readonly SeasonReport[]): Standing => keptStandingOf(reports)
