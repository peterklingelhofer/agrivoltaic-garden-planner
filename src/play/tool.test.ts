import { beforeEach, describe, expect, it } from 'bun:test'
import type { GameEvent, GameKey } from '../sim/rust-game'
import type { OutcomeKind } from '../types/simulation'
import { harvestStars, isVerb, madeBy, useTool } from './tool'

/**
 * The `ended` event H leaves on a harvest with the rules' stars and words, or a planting's end by
 * another outcome, which carries no words
 */
const ended = (
  realized: number,
  {
    stars,
    words,
    outcome = 'harvested',
  }: { readonly stars: number; readonly words?: string; readonly outcome?: OutcomeKind },
): GameEvent => ({
  kind: 'ended',
  bed: 2,
  planting: 'bed-3-kale-1',
  crop_id: 'kale',
  outcome,
  realized,
  stars,
  kg: null,
  words: words ?? null,
  explanation: 'about 85% of full yield: a random draw within the published range for 30% shade',
})

const held = () => useTool.getState().held

describe('the verb in hand', () => {
  beforeEach(() => useTool.getState().drop())

  it('holds a verb, trades it for another, and puts it down on its own key or a drop', () => {
    const { hold, drop } = useTool.getState()
    expect(held()).toBeNull()
    hold('W')
    expect(held()).toBe('W')
    hold('H')
    expect(held()).toBe('H')
    hold('H')
    expect(held()).toBeNull()
    hold('P')
    drop()
    expect(held()).toBeNull()
  })

  it('takes the four verbs a bed answers to, and no other key', () => {
    const keys: readonly GameKey[] = ['W', 'H', 'P', 'D', 'G', 'N', 'Space', 'Escape', '1']
    expect(keys.filter(isVerb)).toEqual(['W', 'H', 'P', 'D'])
  })
})

describe('what a verb made', () => {
  it('reads the events that changed, and none where the key sent no verb', () => {
    const watered: GameEvent = { kind: 'watered', bed: 0, mm: 12 }
    expect(madeBy({ events: [] }, { events: [watered] })).toEqual([watered])
    const picked = ended(0.84, { stars: 2, words: '84% of full yield' })
    expect(madeBy({ events: [watered] }, { events: [picked] })).toEqual([picked])
    // a digit after W hands back W's events again, in a view of its own
    expect(madeBy({ events: [watered] }, { events: [{ ...watered }] })).toEqual([])
  })
})

describe("the harvest's stars", () => {
  it("shows the stars as glyphs beside the rules' words, and says them in words", () => {
    const stevia = '80% of full yield, 0.9 kg dry'
    expect(harvestStars([ended(0.8, { stars: 2, words: stevia })])).toEqual({
      stars: { glyphs: '★★☆', spoken: '2 of 3 stars' },
      words: stevia,
    })
    const kale = '97% of full yield'
    expect(harvestStars([ended(0.97, { stars: 3, words: kale })])?.stars?.glyphs).toBe('★★★')
    expect(harvestStars([ended(0.31, { stars: 0, words: '31% of full yield' })])).toEqual({
      stars: { glyphs: '☆☆☆', spoken: '0 of 3 stars' },
      words: '31% of full yield',
    })
  })

  it("finds the harvest among a verb's events, and nothing where there was none", () => {
    const card: GameEvent = { kind: 'card_earned', crop_id: 'kale' }
    const picked = ended(0.62, { stars: 1, words: '62% of full yield' })
    expect(harvestStars([picked, card])?.words).toBe('62% of full yield')
    expect(harvestStars([ended(0.5, { stars: 0, outcome: 'frosted' }), card])).toBeNull()
    expect(harvestStars([])).toBeNull()
  })
})
