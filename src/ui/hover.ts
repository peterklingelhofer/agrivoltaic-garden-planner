import { approxPercent, OUTCOME_LABEL } from '../simulation/coach'
import type { HoverTarget, LengthUnit } from '../state/slices'
import type { Crop } from '../types/crop'
import { isSupportRole, type Bed, type GardenPlot } from '../types/garden'
import type { SeasonReport } from '../types/simulation'
import { approxPlural, cropName, formatAreaTo, formatLength, rowsOfPanels } from './format'

export interface HoverLabel {
  readonly title: string
  readonly detail: string
}

const bedOf = (plot: GardenPlot | null, target: HoverTarget): Bed | undefined =>
  target.kind === 'array' ? undefined : plot?.beds.find((bed) => bed.id === target.bedId)

/**
 * What the pointer is over, in the words the sidebar already uses for it.
 *
 * Every figure here is read off the design or the catalog, because a
 * tooltip that derived its own numbers would be a second place for them to disagree with the
 * panel beside it. It returns null for a target that is no longer in the plot
 */
export const describeHover = (
  plot: GardenPlot | null,
  catalog: readonly Crop[],
  target: HoverTarget,
  /** The unit every length and area on the plot now follows, saved with the design */
  unit: LengthUnit,
  /** The last season run, so a plant can say what happened to it. The report is only read */
  lastReport: SeasonReport | null = null,
): HoverLabel | null => {
  if (target.kind === 'array') {
    const array = plot?.arrays.find((entry) => entry.id === target.arrayId)
    if (array === undefined) return null
    const { rowCount, pitchM } = array.geometry
    const { rows, stack } = rowsOfPanels(array)
    return {
      title: array.label,
      /*
       * Counted, and in the same word the panels are called everywhere else. "1 rows of 6 modules"
       * on the shipped example would be the first thing anybody hovering the scene sees, and
       * "module" is the trade word for a panel, which no label in the PV panel uses. The tooltip is
       * the one surface a beginner meets without having opened a panel at all, so it's the last
       * place to keep either. A single row has no spacing to give
       */
      detail: [rows, stack, rowCount > 1 ? `${formatLength(pitchM, unit)} apart` : null]
        .filter((part) => part !== null)
        .join(', '),
    }
  }
  const bed = bedOf(plot, target)
  if (bed === undefined) return null
  if (target.kind === 'bed') {
    // the plantings are named, because a tooltip that only says "3 plantings" never lets anyone
    // learn the names. Four is a tooltip's worth: past that the rest are only counted
    const names = bed.plantings.map((planting) => cropName(catalog, planting.cropId))
    const shown = names.slice(0, 4).join(', ')
    return {
      title: bed.label,
      detail:
        names.length === 0
          ? `${formatAreaTo(bed.areaM2, unit, 1)}, nothing planted yet`
          : `${formatAreaTo(bed.areaM2, unit, 1)}: ${shown}${names.length > 4 ? ` and ${String(names.length - 4)} more` : ''}`,
    }
  }
  const planting = bed.plantings.find((entry) => entry.id === target.plantingId)
  if (planting === undefined) return null
  const outcome = lastReport?.outcomes.find((entry) => entry.plantingId === planting.id)
  const season =
    outcome === undefined || lastReport === null
      ? ''
      : `. Season ${String(lastReport.season)}: ${
          outcome.kind !== 'harvested'
            ? OUTCOME_LABEL[outcome.kind]
            : `${isSupportRole(planting.role) ? '' : `${OUTCOME_LABEL.harvested} at `}${approxPercent(outcome.realized)} of full yield`
        }`
  return {
    title: cropName(catalog, planting.cropId),
    detail: `${approxPlural(planting.plantCount, 'plant', 'plants')} in ${bed.label}${season}`,
  }
}
