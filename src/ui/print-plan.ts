import { buildAgenda } from '../recommend/agenda'
import { seasonAnchors } from '../recommend/calendar'
import { calendarFor } from '../recommend/planting'
import { standingOf } from '../simulation/score'
import type { LengthUnit } from '../state/slices'
import { extentOf, polygonAreaM2 } from '../state/geom'
import type { BedCalendar } from '../types/calendar'
import type { Crop } from '../types/crop'
import { isSupportRole, type Bed, type GardenPlot } from '../types/garden'
import type { IrrigationMethod } from '../types/garden'
import type { FixedTilt, PvArray, TrackerConfig } from '../types/pv'
import type { SeasonReport } from '../types/simulation'
import type { ExceedancePercentile, Site } from '../types/site'
import { actionLabel, groupLabel, recurrenceLabel } from './agenda'
import { dayLabel, methodLabel, noFrostSentence } from './calendar'
import { cropHoursOf } from './crop-hours'
import {
  approxPlural,
  bedName,
  cropName,
  formatAreaTo,
  formatLengthTo,
  plural,
  rowsOfPanels,
  SOURCE_NAME,
} from './format'
import { showLength } from './length-units'

/**
 * The design as one sheet of paper.
 *
 * Export to PDF reads like the full guide: what seeds to buy, when to sow, when to harvest,
 * what to watch out for, the dimensions of every bed and the panel angle, a design spec on one
 * sheet. The browser's own print dialog saves a PDF on every platform, so what this builds is
 * the sheet it prints: every line is read off the same store the panels read, in the words the
 * panels use, so the paper and the screen can never disagree. Pure, and tested as text
 */

export interface PrintBedPlanting {
  readonly crop: string
  readonly line: string
}

export interface PrintBed {
  readonly label: string
  readonly size: string
  readonly plantings: readonly PrintBedPlanting[]
}

export interface PrintJobs {
  readonly heading: string
  readonly lines: readonly string[]
}

export interface PrintSheet {
  readonly title: string
  readonly season: string | null
  readonly plot: string
  readonly panels: readonly string[]
  readonly beds: readonly PrintBed[]
  readonly jobs: readonly PrintJobs[]
  readonly standing: string | null
}

export interface PrintInputs {
  readonly locationLabel: string
  readonly site: Site | null
  readonly frostPercentile: ExceedancePercentile
  readonly plot: GardenPlot | null
  readonly catalog: readonly Crop[]
  readonly calendars: readonly BedCalendar[]
  readonly reports: readonly SeasonReport[]
  readonly today: number
  /** The unit every length and area on the sheet prints in, the one the design is kept in */
  readonly unit?: LengthUnit
}

const IRRIGATION_WORDS: Readonly<Record<IrrigationMethod, string>> = {
  none: 'no watering laid on',
  hand: 'watered by hand',
  sprinkler: 'sprinkler',
  drip: 'drip irrigation',
  'subsurface-drip': 'subsurface drip',
  flood: 'flood irrigation',
}

/** Eight points of the compass, the way a gardener says which way a panel faces */
export const compassLabel = (azimuthDeg: number): string => {
  const points = [
    'north',
    'north-east',
    'east',
    'south-east',
    'south',
    'south-west',
    'west',
    'north-west',
  ]
  const index = Math.round((((azimuthDeg % 360) + 360) % 360) / 45) % 8
  return points[index] ?? 'south'
}

const rowsRun = (rowAzimuthDeg: number): string =>
  Math.abs(Math.sin((rowAzimuthDeg * Math.PI) / 180)) >
  Math.abs(Math.cos((rowAzimuthDeg * Math.PI) / 180))
    ? 'east to west'
    : 'north to south'

/**
 * How a tracker moves, in words. The crop-favoring one names its hours as the menu does, and its
 * stop, which keeps the panels short of edge-on while the sun stands high across the rows
 */
const trackerWords = (tracker: Exclude<TrackerConfig, FixedTilt>): string =>
  tracker.mode === 'single-axis-crop-favoring'
    ? `on a tracker that turns edge-on to the sun, up to its stop, ${cropHoursOf(tracker.trackFromSolarHour, tracker.trackUntilSolarHour).printed}`
    : 'on a tracker that follows the sun'

export const panelLine = (array: PvArray, unit: LengthUnit = 'm'): string => {
  const { geometry, tracker } = array
  const mounting =
    tracker.mode === 'fixed'
      ? `fixed at ${String(Math.round(tracker.tiltDeg))} degrees facing ${compassLabel(tracker.surfaceAzimuthDeg)}`
      : trackerWords(tracker)
  const clearance = tracker.mode === 'fixed' ? 'of headroom' : 'to the axis'
  const { rows, stack } = rowsOfPanels(array)
  return [
    `${rows} running ${rowsRun(geometry.rowAzimuthDeg)}`,
    stack,
    // a single row has no spacing to give
    geometry.rowCount > 1 ? `${formatLengthTo(geometry.pitchM, unit, 1)} apart` : null,
    `${formatLengthTo(geometry.clearanceHeightM, unit, 1)} ${clearance}`,
    mounting,
  ]
    .filter((part) => part !== null)
    .join(', ')
}

/** Two sides as "8.0 x 1.4 m", or as "26.2 x 4.6 ft" */
const sidesLine = (widthM: number, depthM: number, unit: LengthUnit): string => {
  const figure = (valueM: number): string => showLength(valueM, unit, (value) => value).toFixed(1)
  return `${figure(widthM)} x ${figure(depthM)} ${unit}`
}

const bedSize = (bed: Bed, unit: LengthUnit): string => {
  const extent = extentOf([bed.footprint.exterior])
  const widthM = extent.maxXM - extent.minXM
  const depthM = extent.maxYM - extent.minYM
  // the sides of a raised bed print in centimeters, and in feet as its own field shows them
  const height =
    unit === 'm'
      ? `${(bed.raisedHeightM * 100).toFixed(0)} cm`
      : `${String(showLength(bed.raisedHeightM, unit, (value) => value))} ft`
  return `${sidesLine(widthM, depthM, unit)} (${formatAreaTo(bed.areaM2, unit, 1)}), ${height} high, pH ${bed.soil.phUnits.toFixed(1)}, ${IRRIGATION_WORDS[bed.irrigation.method]}`
}

const plantingLine = (
  bed: Bed,
  planting: Bed['plantings'][number],
  catalog: readonly Crop[],
  calendars: readonly BedCalendar[],
): PrintBedPlanting => {
  const calendar = calendarFor(calendars, bed.id, planting.cropId)
  const method = calendar?.plantings[0]?.method
  const verb = method === undefined ? 'Sow' : methodLabel(method)
  // a support plant prints its sowing and no harvest
  const harvest = isSupportRole(planting.role)
    ? ''
    : `, harvest ${dayLabel(planting.harvestStartDay)} to ${dayLabel(planting.harvestEndDay)}`
  return {
    crop: cropName(catalog, planting.cropId),
    line: `${verb} ${dayLabel(planting.sowDay)}${harvest}, ${approxPlural(planting.plantCount, 'plant', 'plants')}`,
  }
}

const seasonLine = (site: Site | null, percentile: ExceedancePercentile): string | null => {
  if (site === null || (site.frost?.length ?? 0) === 0) return null
  const anchors = seasonAnchors(site, percentile)
  if (anchors.frostFree) {
    return `${noFrostSentence(anchors.frostYears, percentile)}. The records come from ${SOURCE_NAME[site.normals.source]}`
  }
  return `Frost usually ends around ${dayLabel(anchors.lastSpringFreeze)} and returns around ${dayLabel(anchors.firstFallFreeze)}: about ${String(anchors.frostFreeDays)} growing days, with one year in ${String(Math.max(2, Math.round(100 / percentile)))} seeing frost outside those dates`
}

export const buildPrintSheet = (input: PrintInputs): PrintSheet => {
  const { plot, unit = 'm' } = input
  const beds = plot?.beds ?? []
  const extent = plot === null ? null : extentOf([plot.boundary.exterior])
  const plotLine =
    plot === null || extent === null
      ? 'No plot drawn yet'
      : `${sidesLine(extent.maxXM - extent.minXM, extent.maxYM - extent.minYM, unit)} (${formatAreaTo(polygonAreaM2(plot.boundary), unit, 0)}), ${plural(beds.length, 'bed', 'beds')}`
  const agenda = buildAgenda({
    beds,
    calendars: input.calendars,
    catalog: input.catalog,
    frostRiskPercentile: input.frostPercentile,
    normalsSource: input.site?.normals.source ?? null,
    today: input.today as never,
  })
  const jobs = agenda.groups.map((group) => ({
    heading: groupLabel(group),
    lines: group.items.map((item) => {
      const through = item.through === null ? '' : ` (through ${dayLabel(item.through)})`
      const repeats = recurrenceLabel(item)
      return `${dayLabel(item.day)}: ${actionLabel(item.action)} ${cropName(input.catalog, item.cropId)} in ${bedName(beds, item.bedId)}${through}, ${approxPlural(item.plantCount, 'plant', 'plants')}${repeats === null ? '' : `. ${repeats}`}`
    }),
  }))
  return {
    title: `Garden plan for ${input.locationLabel}`,
    season: seasonLine(input.site, input.frostPercentile),
    plot: plotLine,
    panels: (plot?.arrays ?? []).map((array) => panelLine(array, unit)),
    beds: beds.map((bed) => ({
      label: bed.label,
      size: bedSize(bed, unit),
      plantings: bed.plantings.map((planting) =>
        plantingLine(bed, planting, input.catalog, input.calendars),
      ),
    })),
    jobs,
    standing: input.reports.length === 0 ? null : standingOf(input.reports).verdict,
  }
}
