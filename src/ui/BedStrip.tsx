import type { ReactElement } from 'react'
import { EMPTY_LIST } from '../state/slices'
import { scenePlot, useAppStore } from '../state/store'
import type { Crop } from '../types/crop'
import type { Bed } from '../types/garden'
import { cropName, formatAreaTo } from './format'
import { useLengthUnit } from './length-units'

/** How many plants a card names before it counts the rest, because a card holds a line or two */
const NAMED_ON_CARD = 3

/**
 * What is in the bed, in the plants' own names.
 *
 * A card reading "10.5 m², 3 planted" gives a count of plants without naming any of them. The count
 * is in the panel beside every other figure about the bed. What a card is for is telling them apart
 * at a glance
 */
const plantedOnCard = (bed: Bed, catalog: readonly Crop[]): string => {
  const names = bed.plantings.map((planting) => cropName(catalog, planting.cropId))
  if (names.length === 0) return 'nothing planted yet'
  const shown = names.slice(0, NAMED_ON_CARD).join(', ')
  return names.length > NAMED_ON_CARD
    ? `${shown} and ${String(names.length - NAMED_ON_CARD)} more`
    : shown
}

/**
 * Every bed at once, as an overview the dropdown can't be.
 *
 * The dropdown stays: it's the keyboard path and it doesn't run out of room when a plot has
 * twenty beds. Both write `selectedBedId`, so there's one selection and two ways to reach it,
 * which isn't the same thing as two sources of truth
 */
export const BedStrip = (): ReactElement | null => {
  const beds = useAppStore((s) => scenePlot(s)?.beds ?? null)
  const catalog = useAppStore((s) => (s.catalog.status === 'ready' ? s.catalog.value : EMPTY_LIST))
  const selectedBedId = useAppStore((s) => s.selectedBedId)
  const otherSelected = useAppStore(
    (s) => s.selectedArrayId !== null || s.selectedObstructionId !== null,
  )
  const hovered = useAppStore((s) => s.hovered)
  const selectBed = useAppStore((s) => s.selectBed)
  const unit = useLengthUnit()

  if (beds === null || beds.length === 0) return null

  // the first bed stands in only while nothing at all is selected. Marked beside a selected house, it
  // would look like the thing the arrow keys and Delete act on
  const activeBedId = selectedBedId ?? (otherSelected ? null : (beds[0]?.id ?? null))

  return (
    <div className="bed-strip-wrap">
      <ul className="bed-strip" data-testid="list-bed-strip">
        {beds.map((bed) => (
          <li key={bed.id}>
            <button
              type="button"
              className="bed-card"
              data-testid={`item-bed-card-${bed.id}`}
              data-selected={bed.id === activeBedId}
              data-hovered={
                hovered !== null && hovered.kind !== 'array' && hovered.bedId === bed.id
              }
              onClick={() => {
                selectBed(bed.id)
              }}
            >
              <strong>{bed.label}</strong>
              <span>
                {formatAreaTo(bed.areaM2, unit, 1)}, {plantedOnCard(bed, catalog)}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  )
}
