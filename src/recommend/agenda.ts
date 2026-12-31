import { at, DAYS_PER_YEAR, MONTH_LENGTH_DAYS, MONTH_START_DAY, monthOfDay } from '../data/util'
import type {
  Agenda,
  AgendaBlock,
  AgendaBucket,
  AgendaGroup,
  AgendaItem,
  ShoppingList,
  SupplyGroup,
  SupplyKind,
  SupplyLine,
  SupplyRefusal,
  SupplySpacing,
} from '../types/agenda'
import type { BedCalendar, CropCalendar, PlantingWindow } from '../types/calendar'
import type { Crop } from '../types/crop'
import { isSupportRole, type Bed, type Planting } from '../types/garden'
import type { BedId, CropId } from '../types/ids'
import type { ExceedancePercentile } from '../types/site'
import type { DayOfYear, MonthIndex } from '../types/units'
import type { WeatherSourceId } from '../types/weather'
import { citationsFor, forwardDays, successionDays, wrapDayOfYear } from './calendar'
import { calendarFor, calendarSowDay, plantingDensity } from './planting'

/**
 * The whole plot read down the year. Nothing here computes a date: every day comes from a
 * `CropCalendar`, so the frost risk percentile that moved the calendar moves the agenda
 * with it, and a crop the calendar refused to date produces no action at all
 */

/** A day of year through the same month table the calendar's own month bounds use */
export const monthOfDayOfYear = (day: DayOfYear): MonthIndex => monthOfDay(day - 1) as MonthIndex

const lastDayOfMonth = (month: MonthIndex): number =>
  at(MONTH_START_DAY, month - 1) + at(MONTH_LENGTH_DAYS, month - 1)

export const WEEK_DAYS = 7

const PERENNIAL_LIFE_CYCLES: ReadonlySet<Crop['lifeCycle']> = new Set([
  'perennial',
  'woody-perennial',
])

/** The field sowing or transplanting, skipping the raising period that precedes it */
export const fieldWindow = (calendar: CropCalendar): PlantingWindow | undefined =>
  calendar.plantings.find((planting) => planting.method !== 'start-indoors')

/** Whether, walked forward from `from`, today arrives at or before `to` */
const withinForward = (from: DayOfYear, to: DayOfYear, today: DayOfYear): boolean =>
  forwardDays(from, today) <= forwardDays(from, to)

/**
 * The forward distance to this crop's own next chance to go in the ground: the nearest of its
 * field windows (`fieldWindow`, plus any further one, such as a fall sowing), zero where one is
 * already open today
 */
const nextFieldSowingAhead = (calendar: CropCalendar, today: DayOfYear): number => {
  let nearest = Number.POSITIVE_INFINITY
  for (const window of calendar.plantings) {
    if (window.method === 'start-indoors') continue
    const ahead = withinForward(window.recommended, window.latest, today)
      ? 0
      : forwardDays(today, window.recommended)
    nearest = Math.min(nearest, ahead)
  }
  return nearest
}

/**
 * A harvest dated from a sowing that hasn't come round again yet reads as ready before it was
 * ever planted: the shape a garden made mid-season opens with otherwise, a harvest at the top of
 * the list from a sowing that passed before the garden existed. Dropped here, so the same dates
 * return once this crop's own sowing is next. A harvest already under way today came from a
 * passed sowing the same way, which `withinForward` alone wouldn't always catch once both dates
 * wrap into the recent past, so it's asked directly
 */
const harvestIsPremature = (calendar: CropCalendar, today: DayOfYear): boolean => {
  const { start, end } = calendar.harvest
  if (withinForward(start, end, today)) return true
  return forwardDays(today, start) <= nextFieldSowingAhead(calendar, today)
}

/**
 * Bought once as a plant, raised under cover from seed, or sown where it grows. The life
 * cycle settles a perennial before the method is even asked, because a shrub is nursery
 * stock however it reaches the bed
 */
export const supplyKind = (crop: Crop, calendar: CropCalendar): SupplyKind =>
  PERENNIAL_LIFE_CYCLES.has(crop.lifeCycle)
    ? 'perennial-stock'
    : calendar.plantings.some((planting) => planting.method === 'start-indoors')
      ? 'transplant'
      : 'seed'

/** A perennial is bought once. Everything else is bought for every sowing the schedule asks */
const sowingsFor = (calendar: CropCalendar, kind: SupplyKind): number =>
  kind === 'perennial-stock' ? 1 : Math.max(1, calendar.successions.length)

interface Entry {
  readonly bed: Bed
  readonly planting: Planting
  readonly crop: Crop
  readonly calendar: CropCalendar
}

export interface AgendaInput {
  readonly beds: readonly Bed[]
  readonly calendars: readonly BedCalendar[]
  readonly catalog: readonly Crop[]
  readonly frostRiskPercentile: ExceedancePercentile
  /** The service the site's climate normals came from, null while there's no site */
  readonly normalsSource: WeatherSourceId | null
  /** The day the agenda is read from, which the app's own clock supplies */
  readonly today: DayOfYear
}

/**
 * The calendar moved to the day the grower typed for this planting, so every job says the day the
 * bed's own row says. A second sowing, such as a fall one, stays where the calendar put it. A
 * planting nobody typed a day for keeps the calendar as it is, so the frost dial still moves it.
 *
 * Repeats keep the typed day's rhythm and stay inside the calendar's window. A day typed inside the
 * window repeats from there to its end. One typed before it is a sowing of its own, and its repeats
 * begin once the window opens, so none comes ahead of the frost-safe days. One typed after it has
 * nothing left to repeat
 */
const asPlanted = (planting: Planting, crop: Crop, calendar: CropCalendar): CropCalendar => {
  const sow = calendarSowDay(calendar)
  const field = fieldWindow(calendar)
  if (planting.sowTyped !== true || sow === null || field === undefined) return calendar
  // counted forward round the year, so a day typed before the calendar's own is most of a year on
  const shift = forwardDays(sow, planting.sowDay)
  const room = forwardDays(field.recommended, field.latest)
  const inside = shift <= room
  // outside the window, the nearer of its two ends says which side the day is on
  const daysBefore = DAYS_PER_YEAR - shift
  const before = !inside && daysBefore < shift - room
  const planted = wrapDayOfYear(field.recommended + shift)
  const successions =
    inside || before
      ? successionDays(crop, planted, field.latest).filter(
          (day, index) => index === 0 || inside || forwardDays(planted, day) >= daysBefore,
        )
      : []
  const last = calendar.plantings.indexOf(field)
  return {
    ...calendar,
    plantings: calendar.plantings.map((window, index) => {
      if (index > last) return window
      const day = wrapDayOfYear(window.recommended + shift)
      // a day typed outside the window is a single date
      return { ...window, recommended: day, latest: inside ? window.latest : day }
    }),
    harvest: {
      ...calendar.harvest,
      start: planting.harvestStartDay,
      end: planting.harvestEndDay,
    },
    successions,
  }
}

const entriesOf = (input: AgendaInput): readonly Entry[] =>
  input.beds.flatMap((bed) =>
    bed.plantings.flatMap((planting) => {
      const crop = input.catalog.find((candidate) => candidate.id === planting.cropId)
      const calendar = calendarFor(input.calendars, bed.id, planting.cropId)
      return crop === undefined || calendar === undefined
        ? []
        : [{ bed, planting, crop, calendar: asPlanted(planting, crop, calendar) }]
    }),
  )

/** A note every dated crop carries is a note about the method, so it belongs to the plot, once */
const sharedNotes = (entries: readonly Entry[]): ReadonlySet<string> =>
  new Set(
    (entries[0]?.calendar.notes ?? []).filter((note) =>
      entries.every((entry) => entry.calendar.notes.includes(note)),
    ),
  )

const itemsFor = (
  entry: Entry,
  shared: ReadonlySet<string>,
  normalsSource: WeatherSourceId | null,
): readonly AgendaItem[] => {
  const { bed, crop, calendar, planting } = entry
  const notes = calendar.notes.filter((note) => !shared.has(note))
  const base = {
    bedId: bed.id,
    cropId: crop.id,
    feasibility: calendar.feasibility,
    notes,
    plantCount: planting.plantCount,
    repeats: [] as readonly DayOfYear[],
    intervalDays: null,
  }
  // two sowings of one crop in one bed are two rows, told apart by the day typed
  const day = planting.sowTyped === true ? `-${String(planting.sowDay)}` : ''
  const id = (action: string, index: number): string =>
    `${bed.id as string}-${crop.id as string}-${action}-${String(index)}${day}`

  const field = fieldWindow(calendar)
  const typed = (index: number): boolean =>
    planting.sowTyped === true && field !== undefined && index <= calendar.plantings.indexOf(field)
  const windows = calendar.plantings.map((window, index) => ({
    ...base,
    id: id(window.method, index),
    action: window.method,
    day: window.recommended,
    through: window.latest === window.recommended ? null : window.latest,
    basis: window.basis,
    typed: typed(index),
    citations: window.citations,
  }))

  // the first succession IS the first sowing, which the window above already stands for
  const repeats = calendar.successions.slice(1)
  const recurring: readonly AgendaItem[] =
    field === undefined || repeats.length === 0 || repeats[0] === undefined
      ? []
      : [
          {
            ...base,
            id: id('succession-sow', 0),
            action: 'succession-sow',
            day: repeats[0],
            through: repeats[repeats.length - 1] ?? repeats[0],
            repeats,
            intervalDays: crop.successionIntervalDays,
            basis: field.basis,
            typed: planting.sowTyped === true,
            citations: field.citations,
          },
        ]

  const harvestCitations = citationsFor(calendar.harvest.basis, crop, normalsSource)
  const harvest: readonly AgendaItem[] = [
    {
      ...base,
      id: id('first-harvest', 0),
      action: 'first-harvest',
      day: calendar.harvest.start,
      through: calendar.harvest.end,
      basis: calendar.harvest.basis,
      citations: harvestCitations,
    },
    {
      ...base,
      id: id('harvest-ends', 0),
      action: 'harvest-ends',
      day: calendar.harvest.end,
      through: null,
      basis: calendar.harvest.basis,
      citations: harvestCitations,
    },
  ]

  return [...windows, ...recurring, ...harvest]
}

interface Placed {
  readonly item: AgendaItem
  readonly ahead: number
  readonly bucket: AgendaBucket
  readonly month: MonthIndex
  readonly key: string
}

/**
 * Placed by distance forward from today, so a southern-hemisphere season that crosses December 31
 * orders and groups exactly as a northern one does
 */
const place = (item: AgendaItem, today: DayOfYear, daysLeftInMonth: number): Placed => {
  const ahead = forwardDays(today, item.day)
  const month = monthOfDayOfYear(item.day)
  const bucket: AgendaBucket =
    ahead <= WEEK_DAYS
      ? 'this-week'
      : month === monthOfDayOfYear(today) && ahead <= daysLeftInMonth
        ? 'this-month'
        : 'month'
  return { item, ahead, bucket, month, key: bucket === 'month' ? `month-${String(month)}` : bucket }
}

const BUCKET_ORDER: Readonly<Record<AgendaBucket, number>> = {
  'this-week': -2,
  'this-month': -1,
  month: 0,
}

const groupsOf = (items: readonly AgendaItem[], today: DayOfYear): readonly AgendaGroup[] => {
  const daysLeftInMonth = lastDayOfMonth(monthOfDayOfYear(today)) - today
  const placed = items.map((item) => place(item, today, daysLeftInMonth))
  const keys = [...new Set(placed.map((entry) => entry.key))]
  const order = (key: string): number => {
    const members = placed.filter((entry) => entry.key === key)
    const first = members[0]
    if (first === undefined) return Number.MAX_SAFE_INTEGER
    return first.bucket === 'month'
      ? Math.min(...members.map((entry) => entry.ahead))
      : BUCKET_ORDER[first.bucket]
  }
  return keys
    .sort((a, b) => order(a) - order(b))
    .map((key) => {
      const members = placed
        .filter((entry) => entry.key === key)
        .sort((a, b) => a.ahead - b.ahead || a.item.id.localeCompare(b.item.id))
      const first = members[0]
      return {
        key,
        bucket: first?.bucket ?? 'month',
        month: first?.bucket === 'month' ? first.month : null,
        items: members.map((entry) => entry.item),
      }
    })
}

const SUPPLY_ORDER: readonly SupplyKind[] = ['seed', 'transplant', 'perennial-stock']

interface Draft {
  readonly cropId: CropId
  kind: SupplyKind
  lifeCycle: Crop['lifeCycle']
  method: PlantingWindow['method']
  readonly beds: BedId[]
  plantsPerSowing: number
  sowings: number
  quantity: number
  spacing: SupplySpacing | null
}

/**
 * One line per crop, because a supplier order is per crop. The count is
 * what the bed carries, which `plantingDensity` derived when the planting was made, and
 * the same helper supplies the spacing the line quotes: there's no second density model
 * here and no second count. A crop that is sown in succession is bought for every sowing
 */
const shoppingList = (dated: readonly Entry[]): ShoppingList => {
  const drafts = new Map<string, Draft>()
  const refusals: SupplyRefusal[] = []
  for (const { bed, crop, calendar, planting } of dated) {
    const kind = supplyKind(crop, calendar)
    const sowings = sowingsFor(calendar, kind)
    const density = plantingDensity(crop, bed.areaM2)
    if (!density.ok) refusals.push({ bedId: bed.id, cropId: crop.id, reason: density.reason })
    const key = crop.id as string
    const draft = drafts.get(key) ?? {
      cropId: crop.id,
      kind,
      lifeCycle: crop.lifeCycle,
      method: fieldWindow(calendar)?.method ?? 'direct-sow',
      beds: [],
      plantsPerSowing: 0,
      sowings: 0,
      quantity: 0,
      spacing: null,
    }
    draft.beds.push(bed.id)
    draft.plantsPerSowing += planting.plantCount
    draft.sowings = Math.max(draft.sowings, sowings)
    draft.quantity += planting.plantCount * sowings
    draft.spacing =
      draft.spacing ??
      (density.ok
        ? { basis: density.value.basis, areaPerPlantM2: density.value.areaPerPlantM2 }
        : null)
    drafts.set(key, draft)
  }
  const lines: readonly SupplyLine[] = [...drafts.values()].map((draft) => ({ ...draft }))
  const groups: readonly SupplyGroup[] = SUPPLY_ORDER.map((kind) => ({
    kind,
    lines: lines
      .filter((line) => line.kind === kind)
      .sort((a, b) => (a.cropId as string).localeCompare(b.cropId as string)),
  })).filter((group) => group.lines.length > 0)
  return { groups, refusals }
}

const HARVEST_ACTIONS: ReadonlySet<AgendaItem['action']> = new Set([
  'first-harvest',
  'harvest-ends',
])

/**
 * A crop's own harvest items, dropped where they come from a sowing not yet due again, and always
 * for a support plant
 */
const itemsAfterSowing = (
  entry: Entry,
  shared: ReadonlySet<string>,
  today: DayOfYear,
  normalsSource: WeatherSourceId | null,
): readonly AgendaItem[] => {
  const items = itemsFor(entry, shared, normalsSource)
  // a day the grower typed is a sowing made, so from that day to the end of its harvest the crop is
  // in the ground and its harvest is real, whatever the calendar's own window says
  const { planting, calendar } = entry
  const standing =
    planting.sowTyped === true && withinForward(planting.sowDay, calendar.harvest.end, today)
  return isSupportRole(planting.role) || (!standing && harvestIsPremature(calendar, today))
    ? items.filter((item) => !HARVEST_ACTIONS.has(item.action))
    : items
}

export const buildAgenda = (input: AgendaInput): Agenda => {
  const entries = entriesOf(input)
  const shared = sharedNotes(entries)
  const dated = entries.filter((entry) => entry.calendar.plantings.length > 0)
  const blocked: readonly AgendaBlock[] = entries
    .filter((entry) => entry.calendar.plantings.length === 0)
    .map((entry) => ({
      bedId: entry.bed.id,
      cropId: entry.crop.id,
      feasibility: entry.calendar.feasibility,
      notes: entry.calendar.notes.filter((note) => !shared.has(note)),
    }))
  return {
    referenceDay: input.today,
    frostRiskPercentile: input.frostRiskPercentile,
    groups: groupsOf(
      dated.flatMap((entry) => itemsAfterSowing(entry, shared, input.today, input.normalsSource)),
      input.today,
    ),
    blocked,
    notes: [...shared],
    shopping: shoppingList(dated),
  }
}
