import { cropLabel } from '../data/crops'
import { dayLabel } from '../data/util'
import type { BedCalendar, CalendarFeasibility, CropCalendar } from '../types/calendar'
import type { Crop, Spacing, SpacingBasis } from '../types/crop'
import { isSupportRole, type Bed, type Planting } from '../types/garden'
import type { BedId, CropId, CultivarId, PlantingId } from '../types/ids'
import type { PvArray } from '../types/pv'
import type { DayOfYear } from '../types/units'
import { forwardDays, shortDayHarvestLag, wrapDayOfYear } from './calendar'
import { assignCanopyTier } from './stages/space'

/**
 * `feasibilitySummary` in `src/ui/calendar.ts` says the same union in a badge and a longer
 * detail sentence for the calendar bars. This says it in the clause shape a refusal reads best
 * with. Kept in this file: `ui` is the only other reader, and a refusal reason is the one thing
 * `recommend` hands it as finished words
 */
const FEASIBILITY_WORDS: Readonly<Record<CalendarFeasibility['kind'], string>> = {
  fits: 'the season fits it here',
  'needs-indoor-start': 'it only finishes if started indoors',
  'season-too-short': 'the season here is too short for it',
  'light-limited': 'the light here is too weak for it during part of the season',
  'no-thermal-data': 'this site has no frost or soil temperature data to date it from',
}

export const feasibilityWords = (feasibility: CalendarFeasibility): string =>
  feasibility.kind === 'season-too-short' && feasibility.reason === 'day-length'
    ? 'the days here shorten too late for it'
    : FEASIBILITY_WORDS[feasibility.kind]

/**
 * Turning a chosen crop into a Planting.
 *
 * A `PlanSlot` and a picked crop both carry less than a `Planting` needs, and the missing
 * fields are derived from the catalog, the array geometry and the planting calendar:
 * never guessed. A field that can't be derived refuses the whole planting and says which
 * input was missing, because a fabricated tier, harvest date or plant count is worse than
 * no planting at all
 */
export type Derivation<T> =
  | { readonly ok: true; readonly value: T }
  | { readonly ok: false; readonly reason: string; readonly cause?: 'room' }

const refuse = <T>(reason: string, cause?: 'room'): Derivation<T> => ({ ok: false, reason, cause })

export type { SpacingBasis }

export interface PlantingDensity {
  readonly basis: SpacingBasis
  readonly areaPerPlantM2: number
  readonly plantsPerM2: number
  readonly plantCount: number
}

const usable = (value: number): boolean => Number.isFinite(value) && value > 0

/**
 * Area one plant occupies at catalog spacing. A bed is planted on an equidistant grid,
 * so `equidistantCm` squared is the basis. A crop that carries only a row spacing falls
 * back to in-row by between-rows, which is the same rectangle a field would use
 */
export const areaPerPlantM2 = (
  spacing: Spacing,
): { readonly basis: SpacingBasis; readonly areaM2: number } | null => {
  if (usable(spacing.equidistantCm)) {
    return { basis: 'equidistant', areaM2: (spacing.equidistantCm / 100) ** 2 }
  }
  if (usable(spacing.inRowCm) && usable(spacing.betweenRowsCm)) {
    return { basis: 'row', areaM2: (spacing.inRowCm / 100) * (spacing.betweenRowsCm / 100) }
  }
  return null
}

export interface BedOccupancy {
  readonly areaM2: number
  readonly plantedM2: number
  readonly freeM2: number
  /** Plantings whose crop is missing from the catalog, so their area couldn't be counted */
  readonly uncounted: readonly PlantingId[]
}

/**
 * How much of a bed its existing plantings already take, at the same catalog spacing every
 * other placement is measured with.
 *
 * Without it, a bed could be planted to capacity, then planted to capacity again, because
 * `derivePlanting` would size every new planting against the WHOLE bed and only check that the
 * count was at least one. This is the same arithmetic the polyculture path uses in `allocateSpace`,
 * made available to the one-crop-at-a-time path so there's a single space model.
 *
 * `exceptPlantingId` is how an EDIT differs from an ADD: re-deriving a planting must not count
 * that planting's own area against itself
 */
export const bedOccupancy = (
  bed: Bed,
  catalog: readonly Crop[],
  exceptPlantingId?: PlantingId,
): BedOccupancy => {
  const uncounted: PlantingId[] = []
  let plantedM2 = 0
  for (const planting of bed.plantings) {
    if (planting.id === exceptPlantingId) continue
    const crop = catalog.find((entry) => entry.id === planting.cropId)
    const spacing = crop === undefined ? null : areaPerPlantM2(crop.spacing)
    if (spacing === null) {
      uncounted.push(planting.id)
      continue
    }
    plantedM2 += spacing.areaM2 * planting.plantCount
  }
  return {
    areaM2: bed.areaM2,
    plantedM2,
    freeM2: Math.max(bed.areaM2 - plantedM2, 0),
    uncounted,
  }
}

/** The one density model in the product: the UI defaults and `allocateSpace` both use it */
export const plantingDensity = (crop: Crop, areaM2: number): Derivation<PlantingDensity> => {
  const spacing = areaPerPlantM2(crop.spacing)
  if (spacing === null) {
    return refuse(
      `${cropLabel(crop)} carries no usable spacing in the catalog, so a plant count can't be derived from the bed area`,
    )
  }
  if (!usable(areaM2)) return refuse('this bed has no area to divide by the catalog spacing')
  const plantCount = Math.floor(areaM2 / spacing.areaM2)
  if (plantCount < 1) {
    return refuse(
      `one ${cropLabel(crop)} needs ${spacing.areaM2.toFixed(2)} m² at ${spacing.basis} spacing and this bed offers ${areaM2.toFixed(2)} m²`,
    )
  }
  return {
    ok: true,
    value: {
      basis: spacing.basis,
      areaPerPlantM2: spacing.areaM2,
      plantsPerM2: 1 / spacing.areaM2,
      plantCount,
    },
  }
}

export const calendarFor = (
  calendars: readonly BedCalendar[],
  bedId: BedId,
  cropId: CropId,
): CropCalendar | undefined =>
  calendars.find((entry) => entry.bedId === bedId)?.entries.find((crop) => crop.cropId === cropId)

/** The first window is when the grower starts, indoors or in place */
export const calendarSowDay = (calendar: CropCalendar): DayOfYear | null =>
  calendar.plantings[0]?.recommended ?? null

export const plantingIdFor = (bedId: BedId, cropId: CropId, sowDay: DayOfYear): PlantingId =>
  `${bedId as string}:${cropId as string}:${String(sowDay)}` as PlantingId

export interface PlantingDraft {
  readonly id: PlantingId
  readonly bed: Bed
  readonly crop: Crop
  readonly arrays: readonly PvArray[]
  readonly calendar: CropCalendar | undefined
  /** Defaults to the calendar's own recommended day */
  readonly sowDay?: DayOfYear
  /** A plan slot's harvest end, checked against the derived start */
  readonly harvestEndDay?: DayOfYear
  readonly plantCount?: number
  readonly cultivarId?: CultivarId | null
  /**
   * The bed's own catalog, so the space already planted can be measured. Omitting it sizes the
   * planting against the empty bed, so a bed can be filled twice over. Pass it
   */
  readonly catalog?: readonly Crop[]
}

export interface HarvestDays {
  readonly harvestStartDay: DayOfYear
  readonly harvestEndDay: DayOfYear
}

/**
 * A planting's harvest window, counted from its sowing by the calendar's own rule, so a sowing
 * moved after the planting went in is dated the way a new one is. An annual keeps the calendar's
 * lag from its recommended sowing, `calendarSow`. A short-day crop is dated from the sowing by the
 * day-length rule, so a later sowing that still comes before the run of short days keeps the
 * calendar's harvest. A perennial's picking season is the calendar's own, coming round every year
 * on the frost or catalog clock: it doesn't move with the sowing the way an annual's harvest lag
 * does. A plan slot's own harvest end is kept where it's given
 */
export const harvestDaysFrom = (
  crop: Crop,
  calendar: CropCalendar,
  calendarSow: DayOfYear,
  sowDay: DayOfYear,
  harvestEndDay?: DayOfYear,
): HarvestDays => {
  const perennial = crop.thermal === null
  const sowInsideHarvest =
    forwardDays(calendar.harvest.start, sowDay) <=
    forwardDays(calendar.harvest.start, calendar.harvest.end)
  const basis = calendar.harvest.basis
  const shortDays =
    basis.kind === 'day-length'
      ? shortDayHarvestLag(crop, basis.latitudeDeg, sowDay, basis.maturityDays)
      : null
  const harvestStartDay = perennial
    ? sowInsideHarvest
      ? sowDay
      : calendar.harvest.start
    : wrapDayOfYear(
        sowDay + (shortDays?.lagDays ?? forwardDays(calendarSow, calendar.harvest.start)),
      )
  return {
    harvestStartDay,
    harvestEndDay:
      harvestEndDay ??
      (perennial
        ? calendar.harvest.end
        : wrapDayOfYear(
            shortDays === null
              ? sowDay + forwardDays(calendarSow, calendar.harvest.end)
              : harvestStartDay + forwardDays(calendar.harvest.start, calendar.harvest.end),
          )),
  }
}

export const derivePlanting = (draft: PlantingDraft): Derivation<Planting> => {
  const { bed, crop, calendar } = draft
  const name = cropLabel(crop)
  if (calendar === undefined) {
    // a support plant lists no harvest, so its refusal names none
    const invented = isSupportRole(crop.role)
      ? ''
      : ', so its harvest window would have to be invented'
    return refuse(`no planting calendar for ${name} in ${bed.label}${invented}`)
  }
  const calendarSow = calendarSowDay(calendar)
  if (calendarSow === null) {
    return refuse(
      `the calendar gives ${name} no planting window in ${bed.label}: ${feasibilityWords(calendar.feasibility)}`,
    )
  }
  // an edit re-derives a planting that is already in the bed, so its own area isn't an obstacle
  const occupancy = draft.catalog === undefined ? null : bedOccupancy(bed, draft.catalog, draft.id)
  const availableM2 = occupancy?.freeM2 ?? bed.areaM2
  const density = plantingDensity(crop, availableM2)
  if (!density.ok) {
    // the plain fact first: every square meter is already spoken for. `cause: 'room'` is how the
    // panel knows to put its "Put it in place of" select where a reader can reach it without
    // hunting for it
    return occupancy === null || occupancy.plantedM2 === 0
      ? density
      : refuse(
          `${bed.label} is full: what's already planted takes up all ${occupancy.areaM2.toFixed(1)} m². Take a planting out, or put ${name} in place of one`,
          'room',
        )
  }

  const sowDay = draft.sowDay ?? calendarSow
  const perennial = crop.thermal === null
  const { harvestStartDay, harvestEndDay } = harvestDaysFrom(
    crop,
    calendar,
    calendarSow,
    sowDay,
    draft.harvestEndDay,
  )
  // an annual sown too late to reach its own harvest end is refused. A perennial's picking season
  // recurs on its own and is never refused for the day it went into the bed
  if (!perennial && forwardDays(sowDay, harvestStartDay) > forwardDays(sowDay, harvestEndDay)) {
    return refuse(
      `sown on ${dayLabel(sowDay)}, ${name} isn't ready to pick until ${dayLabel(harvestStartDay)}, and the plan ends its harvest on ${dayLabel(harvestEndDay)}`,
    )
  }
  const plantCount = Math.round(draft.plantCount ?? density.value.plantCount)
  if (plantCount < 1) return refuse(`a planting of ${name} needs at least one plant`)
  // refused: the grower asked for a number and is owed the
  // reason it can't be had, the same way `allocateSpace` reports a shortfall
  if (plantCount > density.value.plantCount) {
    return refuse(
      `${bed.label} has room for ${String(density.value.plantCount)} ${name} at ${density.value.areaPerPlantM2.toFixed(2)} m² each, and ${String(plantCount)} was asked for`,
    )
  }

  return {
    ok: true,
    value: {
      id: draft.id,
      bedId: bed.id,
      cropId: crop.id,
      cultivarId: draft.cultivarId ?? null,
      role: crop.role ?? 'target-crop',
      tier: assignCanopyTier(crop, draft.arrays),
      sowDay,
      sowTyped: sowDay !== calendarSow,
      harvestStartDay,
      harvestEndDay,
      plantCount,
    },
  }
}

export interface PlanRefusal {
  readonly bedId: BedId
  readonly cropId: CropId
  readonly reason: string
}
