import type { BedRain } from '../types/water'

/**
 * Where the rain a row sheds lands, for the bed panel: the bed's edge for a row whose modules shed
 * from a long edge, and strips that cross the bed for a row on a sloped axis, whose modules shed
 * from their low ends. It names the first row that sheds onto the bed
 */
export const bedDripLine = (rain: BedRain | null): string => {
  const crossing = rain?.crossings[0]
  if (crossing === undefined) return 'No panel sheds its rain onto this bed'
  const row = `Row ${crossing.rowIndex + 1} of ${crossing.rowCount}`
  return crossing.acrossRow
    ? `${row} sheds across this bed: the rain that runs off the low end of each module lands in strips of ground that cross it`
    : `${row} sheds onto this bed's ${crossing.side} edge: the rain that runs off its panels lands in a strip of ground there`
}
