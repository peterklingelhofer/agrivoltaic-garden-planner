import { readKept, writeKept } from './kept'

/**
 * Whether the scene's camera follows the chosen bed: a bed's digit flies the camera to it, and a
 * morning, or the bed's own digit again, flies it back out to the whole plot. On unless this
 * browser turned it off
 */
export const FOLLOW_KEY = 'agrivoltaic-garden-planner/game-camera'

export const readFollow = (): boolean => readKept(FOLLOW_KEY) !== 'still'

export const writeFollow = (follow: boolean): void =>
  writeKept(FOLLOW_KEY, follow ? 'follow' : 'still')
