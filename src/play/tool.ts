import { create } from 'zustand'
import type { GameEvent, GameKey, GameView } from '../sim/rust-game'

/**
 * The verb in the player's hand, as Stardew's hotbar holds a watering can or a scythe: a verb's
 * key clicked while no bed is chosen holds the verb, and a click on a bed then uses it there.
 * Holding is the page's alone, and the rules see only the keys it sends. Beside it, what a verb
 * made and the harvest's stars, which the page shows for a moment after a harvest
 */

/** The verbs a click on a bed can use: water, harvest, plant and dig up */
export type Verb = 'W' | 'H' | 'P' | 'D'

const VERBS: readonly GameKey[] = ['W', 'H', 'P', 'D']

export const isVerb = (key: GameKey): key is Verb => VERBS.includes(key)

interface ToolState {
  /** The verb held, null while the hand is empty */
  readonly held: Verb | null
  /** Holds the verb, or puts it down where it's the one held */
  hold(verb: Verb): void
  drop(): void
}

export const useTool = create<ToolState>()((set) => ({
  held: null,
  hold: (verb) => set(({ held }) => ({ held: held === verb ? null : verb })),
  drop: () => set({ held: null }),
}))

/**
 * The events the last key's verb made. Every view carries the last verb's events, and a key that
 * sends no verb leaves them as they were, so events the same as the view before's are none. No
 * verb makes the same events twice running: a bed watered this morning refuses water, and each
 * harvest and sowing names its own planting
 */
export const madeBy = (
  before: Pick<GameView, 'events'>,
  after: Pick<GameView, 'events'>,
): readonly GameEvent[] =>
  JSON.stringify(after.events) === JSON.stringify(before.events) ? [] : after.events

/** The most stars a harvest earns, `rules::text::stars` */
const MOST_STARS = 3

/** A harvest's stars and the rules' words on it, as the page shows them for a moment */
export interface HarvestStars {
  /** "★★☆", and "2 of 3 stars" for a screen reader */
  readonly stars: { readonly glyphs: string; readonly spoken: string }
  /**
   * "84% of full yield, 0.9 kg dry", the rules' words after the stars in a done bed's row, so the
   * two agree
   */
  readonly words: string
}

type Ended = Extract<GameEvent, { readonly kind: 'ended' }>

const harvested = (event: GameEvent): event is Ended =>
  event.kind === 'ended' && event.outcome === 'harvested'

/** The stars of the harvest among a verb's events, or null where it made none */
export const harvestStars = (events: readonly GameEvent[]): HarvestStars | null => {
  const harvest = events.find(harvested)
  if (harvest === undefined || harvest.words === null) return null
  const count = harvest.stars
  return {
    stars: {
      glyphs: '★'.repeat(count) + '☆'.repeat(MOST_STARS - count),
      spoken: `${String(count)} of ${String(MOST_STARS)} stars`,
    },
    words: harvest.words,
  }
}
