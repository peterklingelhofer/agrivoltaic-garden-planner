import type { AgendaAction, AgendaGroup, AgendaItem, SupplyKind } from '../types/agenda'
import type { CalendarFeasibility } from '../types/calendar'
import { dayLabel, feasibilitySummary, methodLabel, type FeasibilitySummary } from './calendar'
import { monthLabel, plural } from './format'

/** The three planting methods keep the calendar's own words. Only the rest are new */
export const actionLabel = (action: AgendaAction): string =>
  action === 'succession-sow'
    ? 'Sow the next succession'
    : action === 'first-harvest'
      ? 'First harvest'
      : action === 'harvest-ends'
        ? 'Harvest window closes'
        : methodLabel(action)

/** The calendar's bar colors, so one job means the same thing on both surfaces */
export const ACTION_SWATCH: Readonly<Record<AgendaAction, string>> = {
  'start-indoors': 'cal-bar-start-indoors',
  'transplant-out': 'cal-bar-transplant-out',
  'direct-sow': 'cal-bar-direct-sow',
  'succession-sow': 'cal-bar-direct-sow',
  'first-harvest': 'cal-bar-harvest',
  'harvest-ends': 'cal-bar-harvest',
}

export const PLANTING_ACTIONS: ReadonlySet<AgendaAction> = new Set([
  'start-indoors',
  'direct-sow',
  'transplant-out',
  'succession-sow',
])

/**
 * `feasibilitySummary` reads "no date can be derived", which is true of a crop with no
 * normals and false of the perennial that reaches this branch carrying dates. The agenda
 * and the calendar put the two side by side, so the perennial gets the sentence that is true
 * of it: its harvest is the catalog's growing window, or an extension harvest calendar's where
 * the catalog carries one, and the line of its basis says which. That sentence is about its
 * harvest dates alone, so a support plant, which lists none, gets no detail
 */
export const NO_THERMAL_AGENDA_NOTE =
  'No days-to-maturity figure is published for this crop, so the harvest dates come from the crop catalog'

export const agendaFeasibility = (
  feasibility: CalendarFeasibility,
  support = false,
): FeasibilitySummary =>
  feasibility.kind === 'no-thermal-data'
    ? { ...feasibilitySummary(feasibility), detail: support ? '' : NO_THERMAL_AGENDA_NOTE }
    : feasibilitySummary(feasibility)

export const groupLabel = (group: AgendaGroup): string =>
  group.bucket === 'this-week'
    ? 'This week'
    : group.bucket === 'this-month'
      ? 'Later this month'
      : group.month === null
        ? 'Later'
        : monthLabel(group.month)

export const SUPPLY_LABEL: Readonly<Record<SupplyKind, string>> = {
  seed: 'Seed, sown where it grows',
  transplant: 'Transplants, raised under cover or bought as starts',
  'perennial-stock': 'Perennial stock, bought once',
}

export const supplyUnit = (kind: SupplyKind, count: number): string =>
  kind === 'seed' ? (count === 1 ? 'seed' : 'seeds') : count === 1 ? 'plant' : 'plants'

/** True when a planting or harvest window covers the whole year in full */
export const windowSpansYear = (day: number, through: number): boolean =>
  (through - day + 365) % 365 >= 364

/** "Repeats every 14 days, 5 sowings to Aug 12", one line for five near-identical rows */
export const recurrenceLabel = (item: AgendaItem): string | null => {
  if (item.repeats.length === 0 || item.intervalDays === null) return null
  const last = item.repeats[item.repeats.length - 1]
  return `Repeats every ${String(item.intervalDays)} days, ${plural(item.repeats.length, 'sowing', 'sowings')} to ${dayLabel(last ?? item.day)}`
}

export const AGENDA_MODEL_NOTE =
  'These dates are modeled. They also move with anything that changes the light in a bed'

export const AGENDA_EMPTY =
  'Nothing is dated yet. Put plants in a bed on the crop step, or apply an optimized layout, and every job they need lands here'

/**
 * The same empty list, for the opposite reason, and telling them apart matters because the
 * sentence above is FALSE in this case: it tells a visitor to go and plant something in beds
 * that are already planted.
 *
 * A planting carries its own sow and harvest days and is part of the saved design, so it comes
 * back on a reload. The calendar those days were read off is derived, deliberately
 * unpersisted, and rebuilt by the ranking. So a returning visitor opens a fully planted garden
 * whose agenda has nothing in it, because the job list hasn't been computed, though the garden
 * itself is full of jobs
 */
export const AGENDA_UNDATED =
  "These beds are planted, and their dates haven't been computed for this visit. The plants are saved with the garden. The calendar behind them is computed again from the light and the season"
