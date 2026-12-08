import { readKept, writeKept } from './kept'

/**
 * The temperatures on the page in the unit the player picks. The rules write every reading in
 * degrees Celsius, the unit the science states its thresholds in, and the page rewrites each one
 * for a player who reads Fahrenheit. The choice is this browser's, kept beside the saves
 */
export type TemperatureUnit = 'C' | 'F'

export const UNIT_KEY = 'agrivoltaic-garden-planner/game-unit'

/** A reading as the rules write it: "21 °C", "-1.5 °C", "10 °C" */
const CELSIUS = /(-?\d+(?:\.\d+)?) °C/g

/** The unit this browser last chose, Celsius where it chose none or keeps nothing */
export const readUnit = (): TemperatureUnit => (readKept(UNIT_KEY) === 'F' ? 'F' : 'C')

export const writeUnit = (unit: TemperatureUnit): void => writeKept(UNIT_KEY, unit)

/** A Celsius figure in Fahrenheit, to the places the rules gave it, with no negative zero */
const fahrenheit = (figure: string): string => {
  const places = figure.split('.')[1]?.length ?? 0
  return (Number((Number(figure) * 1.8 + 32).toFixed(places)) + 0).toFixed(places)
}

/** A line of the rules' with each temperature in the unit asked for */
export const inUnit = (line: string, unit: TemperatureUnit): string =>
  unit === 'C' ? line : line.replace(CELSIUS, (_, figure: string) => `${fahrenheit(figure)} °F`)
