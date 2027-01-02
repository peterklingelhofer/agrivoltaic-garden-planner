import {
  type GateOutcome,
  rustClimateGate,
  rustPhotoperiodGate,
  rustSeasonGddAvailable,
  rustShortDaysFrom,
} from '../../sim/rust-agro'
import type { Crop, PhotoperiodTrigger } from '../../types/crop'
import type { ExceedancePercentile, Site } from '../../types/site'
import type { DayOfYear } from '../../types/units'

/**
 * The hard climate gate and the pieces of it the crop calendar reads are
 * `crates/agv-agro/src/stages/climate.rs` (`climate_gate`, `photoperiod_gate`,
 * `season_gdd_available`, `short_days_from`), tested in `crates/agv-agro/tests/gates_spec.rs`. A
 * crop crosses by id where it's the installed catalog's own record
 */
export type { GateOutcome }

/**
 * Hardiness, chill, day length, a cold winter, the season's heat units and the ECOCROP envelope,
 * `climate_gate`
 */
export const climateGate = (
  crop: Crop,
  site: Site,
  frostPercentile: ExceedancePercentile,
): GateOutcome => rustClimateGate(crop, site, frostPercentile)

/**
 * A short-day crop must reach a run of short days that lasts its days to a first harvest, and that
 * harvest before the first fall freeze (Decision Record 29), `photoperiod_gate`
 */
export const photoperiodGate = (
  crop: Crop,
  site: Site,
  frostPercentile: ExceedancePercentile,
): GateOutcome => rustPhotoperiodGate(crop, site, frostPercentile)

/**
 * The degree-days of the season at this frost risk, at the base nearer the crop's own, 10 or 4.4 C,
 * `season_gdd_available`
 */
export const seasonGddAvailable = (
  crop: Crop,
  site: Site,
  frostPercentile: ExceedancePercentile,
): number => rustSeasonGddAvailable(crop, site, frostPercentile)

/**
 * The first day at or after `from` that starts a run of days shorter than the crop's critical
 * length lasting its days to a harvest, or null where no day of the next year starts one,
 * `short_days_from`
 */
export const shortDaysFrom = (
  trigger: PhotoperiodTrigger,
  latitudeDeg: number,
  from: number,
): DayOfYear | null => rustShortDaysFrom(trigger, latitudeDeg, from) as DayOfYear | null
