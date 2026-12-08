import { type FinderPlace, FINDER_DEFAULTS, readFinderState, writeFinderState } from '../crops/url'
import { messageOf } from '../state/safe'

/**
 * The game's saves in this browser, a garden for each place: the rules' own text (`gameSave`)
 * under a key named for the place's site, and an index of the places saved, with each one's
 * season and when it was last played, which the page opens on and lists at the start. Both are
 * written after every morning the rules bring. A save that doesn't restore is moved to a key of
 * its own and a new garden starts. Every read and write is guarded, so a browser that keeps
 * nothing still plays, and keeps nothing
 */
const SAVE_PREFIX = 'agrivoltaic-garden-planner/game/'
export const INDEX_KEY = 'agrivoltaic-garden-planner/game-index'
export const BROKEN_SAVE_KEY = 'agrivoltaic-garden-planner/game-broken'
/** Where the page kept its one garden before each place had its own, moved once and removed */
export const OLD_SAVE_KEY = 'agrivoltaic-garden-planner/game'

/** The key a place's garden is saved under, by its site's id (`Site.id`) */
export const saveKey = (siteId: string): string => `${SAVE_PREFIX}${siteId}`

/** The page's address for a place, `?lat=&lon=&label=`, which opens the place's garden */
export const addressOf = (place: FinderPlace): string =>
  writeFinderState({ ...FINDER_DEFAULTS, place })

/** A place with a garden saved for it */
export interface SavedPlace {
  readonly siteId: string
  readonly place: FinderPlace
  /** The garden's season when it was saved, null for the one garden the page kept before */
  readonly season: number | null
  /** When it was last saved, in milliseconds since 1970 */
  readonly playedAt: number
}

const recordOf = (text: string): Record<string, unknown> | null => {
  try {
    const value: unknown = JSON.parse(text)
    return typeof value === 'object' && value !== null ? (value as Record<string, unknown>) : null
  } catch {
    return null
  }
}

/** An entry of the index, which holds each place as its address */
const savedOf = (value: unknown): SavedPlace | null => {
  if (typeof value !== 'object' || value === null) return null
  const { siteId, address, season, playedAt } = value as Record<string, unknown>
  const place = typeof address === 'string' ? readFinderState(address).place : null
  return typeof siteId === 'string' && place !== null && typeof playedAt === 'number'
    ? { siteId, place, season: typeof season === 'number' ? season : null, playedAt }
    : null
}

/** Every place with a garden saved, the last played first, and none where the browser keeps none */
export const savedPlaces = (): readonly SavedPlace[] => {
  try {
    const value: unknown = JSON.parse(globalThis.localStorage.getItem(INDEX_KEY) ?? '[]')
    return (Array.isArray(value) ? value : [])
      .map(savedOf)
      .filter((saved) => saved !== null)
      .sort((a, b) => b.playedAt - a.playedAt)
  } catch {
    return []
  }
}

/** The index with the site's entry taken out, and `saved` put first where there is one. Throws */
const writeIndex = (siteId: string, saved: SavedPlace | null): void => {
  const others = savedPlaces().filter((entry) => entry.siteId !== siteId)
  const entries = (saved === null ? others : [saved, ...others]).map(({ place, ...entry }) => ({
    ...entry,
    address: addressOf(place),
  }))
  globalThis.localStorage.setItem(INDEX_KEY, JSON.stringify(entries))
}

/** The garden saved for a site, or null where there's none or the browser keeps nothing */
export const readSave = (siteId: string): string | null => {
  try {
    return globalThis.localStorage.getItem(saveKey(siteId))
  } catch {
    return null
  }
}

/** The garden saved under its site's key and named first in the index, or why it couldn't be */
export const writeSave = (saved: Omit<SavedPlace, 'playedAt'>, save: string): string | null => {
  try {
    globalThis.localStorage.setItem(saveKey(saved.siteId), save)
    writeIndex(saved.siteId, { ...saved, playedAt: Date.now() })
    return null
  } catch (cause) {
    return messageOf(cause)
  }
}

/** A save that didn't restore, moved to the broken key in place of the one before it */
export const keepBroken = (siteId: string, raw: string): void => {
  try {
    globalThis.localStorage.setItem(BROKEN_SAVE_KEY, raw)
    globalThis.localStorage.removeItem(saveKey(siteId))
    writeIndex(siteId, null)
  } catch {
    // a browser that keeps nothing has nothing to move
  }
}

/**
 * The one garden the page kept before each place had its own, moved under its site's key and
 * into the index as the last played, and its key removed. A place with a save of its own keeps
 * that one, and text that isn't a save the page wrote is moved to the broken key
 */
export const moveOldSave = (): void => {
  try {
    const raw = globalThis.localStorage.getItem(OLD_SAVE_KEY)
    if (raw === null) return
    const old: Record<string, unknown> = recordOf(raw) ?? {}
    const { siteId, address, save } = old
    const place = typeof address === 'string' ? readFinderState(address).place : null
    if (typeof siteId !== 'string' || typeof save !== 'string' || place === null) {
      globalThis.localStorage.setItem(BROKEN_SAVE_KEY, raw)
    } else if (readSave(siteId) === null) {
      globalThis.localStorage.setItem(saveKey(siteId), save)
      writeIndex(siteId, { siteId, place, season: null, playedAt: Date.now() })
    }
    // only once the garden is under its new key, so a browser out of room keeps it to move later
    globalThis.localStorage.removeItem(OLD_SAVE_KEY)
  } catch {
    // a browser that keeps nothing has nothing to move
  }
}
