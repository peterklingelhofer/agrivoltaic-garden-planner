import { beforeEach, describe, expect, it } from 'bun:test'
import { bedId } from '../types/ids'
import { useBedLook } from './bed-look'

beforeEach(() => {
  useBedLook.getState().clear()
})

describe("the game's look of its beds", () => {
  it('starts empty, so the planner reads its own soil', () => {
    expect(useBedLook.getState().looks).toEqual({})
  })

  it('holds the looks of the last morning written, and none once cleared', () => {
    const wet = { wet: true, thirsty: false, ripe: false }
    const ripe = { wet: false, thirsty: false, ripe: true }
    const look = useBedLook.getState()
    look.set({ [bedId('bed-1')]: wet, [bedId('bed-2')]: ripe })
    expect(useBedLook.getState().looks[bedId('bed-1')]).toEqual(wet)
    // a morning's looks replace the last one's whole, so a bed left out has no look
    look.set({ [bedId('bed-2')]: wet })
    expect(useBedLook.getState().looks[bedId('bed-1')]).toBeUndefined()
    expect(useBedLook.getState().looks[bedId('bed-2')]).toEqual(wet)
    look.clear()
    expect(useBedLook.getState().looks).toEqual({})
  })
})
