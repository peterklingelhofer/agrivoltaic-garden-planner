import { describe, expect, it } from 'bun:test'
import type { GameView } from '../sim/rust-game'
import { bedId } from '../types/ids'
import { bedTip } from './tips'

/** Two beds of a view, with the rules' tip for each, which is all the tip reads */
const VIEW = {
  beds: [
    { id: 'bed-1', label: 'Bed 1' },
    { id: 'bed-2', label: 'Bed 2' },
  ],
  lines: { tips: ['tomato, thirsty', 'empty'] },
} as unknown as GameView

describe('the tip over a bed', () => {
  it("names the bed, and under it its crop and the rules' word, as the bed's row does", () => {
    expect(bedTip(VIEW, bedId('bed-1'))).toEqual({ title: 'Bed 1', detail: 'tomato, thirsty' })
    expect(bedTip(VIEW, bedId('bed-2'))).toEqual({ title: 'Bed 2', detail: 'empty' })
  })

  it("is nothing for a bed the view doesn't hold", () => {
    expect(bedTip(VIEW, bedId('bed-9'))).toBeNull()
  })
})
