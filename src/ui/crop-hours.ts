/** One set of crop-favoring hours: its name in the menu and its words in the printed plan */
export interface CropHours {
  readonly label: string
  readonly printed: string
}

/**
 * The hours the crop-favoring setting offers, each with the two solar hours it stores. The panels
 * follow the sun from the first until the second and turn edge-on to it for the rest of the day.
 * Solar time puts the sun's highest point at 12. Two equal hours make an empty window, so on 12
 * until 12 the panels follow the sun at no hour. The first is Valle et al. 2017's schedule, and
 * the default
 */
export const CROP_HOURS = [
  {
    label: 'Before 11 and after 3',
    printed: 'before 11 and after 3, solar time',
    trackFromSolarHour: 11,
    trackUntilSolarHour: 15,
  },
  {
    label: 'Mornings until 10',
    printed: 'in the mornings until 10, solar time',
    trackFromSolarHour: 10,
    trackUntilSolarHour: 24,
  },
  { label: 'All day', printed: 'all day', trackFromSolarHour: 12, trackUntilSolarHour: 12 },
] as const

/** Hours no preset holds. The menu writes presets only, so these reach a design another way */
const OTHER_HOURS: CropHours = {
  label: 'Other hours',
  printed: 'at other hours',
}

/**
 * The words for a pair of stored hours. A first hour at or past the second leaves no hours to
 * follow the sun in, whatever the two are, so every such pair is "All day"
 */
export const cropHoursOf = (trackFromSolarHour: number, trackUntilSolarHour: number): CropHours => {
  const allDay = trackFromSolarHour >= trackUntilSolarHour
  return (
    CROP_HOURS.find((hours) =>
      allDay
        ? hours.trackFromSolarHour >= hours.trackUntilSolarHour
        : hours.trackFromSolarHour === trackFromSolarHour &&
          hours.trackUntilSolarHour === trackUntilSolarHour,
    ) ?? OTHER_HOURS
  )
}
