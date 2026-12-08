import { beforeEach, describe, expect, it } from 'bun:test'
import type { FinderPlace } from '../crops/url'
import { degreesLatitude, degreesLongitude } from '../types/units'
import {
  addressOf,
  BROKEN_SAVE_KEY,
  keepBroken,
  moveOldSave,
  OLD_SAVE_KEY,
  readSave,
  savedPlaces,
  writeSave,
} from './save'

const placeAt = (label: string, latitude: number, longitude: number): FinderPlace => ({
  location: { latitudeDeg: degreesLatitude(latitude), longitudeDeg: degreesLongitude(longitude) },
  label,
})

const AMHERST = placeAt('Amherst, Massachusetts', 42.3736, -72.5199)
const TUCSON = placeAt('Tucson, Arizona', 32.2226, -110.9747)

/** The index as site, season and place's name, the last played first */
const index = () => savedPlaces().map(({ siteId, season, place }) => [siteId, season, place.label])

describe("the game's saves, a garden for each place", () => {
  beforeEach(() => globalThis.localStorage.clear())

  it('keeps each place its own garden and names the last played first', () => {
    expect(writeSave({ siteId: 'amherst', place: AMHERST, season: 1 }, 'garden 1')).toBeNull()
    expect(writeSave({ siteId: 'tucson', place: TUCSON, season: 3 }, 'garden 2')).toBeNull()
    expect([readSave('amherst'), readSave('tucson'), readSave('heggelbach')]).toEqual([
      'garden 1',
      'garden 2',
      null,
    ])
    expect(index()).toEqual([
      ['tucson', 3, 'Tucson, Arizona'],
      ['amherst', 1, 'Amherst, Massachusetts'],
    ])
    // played again, Amherst's garden is the one the page opens on next
    writeSave({ siteId: 'amherst', place: AMHERST, season: 2 }, 'garden 1, a season on')
    expect(index()).toEqual([
      ['amherst', 2, 'Amherst, Massachusetts'],
      ['tucson', 3, 'Tucson, Arizona'],
    ])
    expect(savedPlaces()[0]?.place).toEqual(AMHERST)
    // a save that doesn't restore leaves its key and the index for the broken key
    keepBroken('tucson', 'garden 2')
    expect([readSave('tucson'), globalThis.localStorage.getItem(BROKEN_SAVE_KEY)]).toEqual([
      null,
      'garden 2',
    ])
    expect(index()).toEqual([['amherst', 2, 'Amherst, Massachusetts']])
  })

  it('moves the one garden the page kept before under its place, once', () => {
    const old = (save: string) =>
      JSON.stringify({ siteId: 'amherst', address: addressOf(AMHERST), save })
    globalThis.localStorage.setItem(OLD_SAVE_KEY, old('the old garden'))
    moveOldSave()
    expect(globalThis.localStorage.getItem(OLD_SAVE_KEY)).toBeNull()
    expect(readSave('amherst')).toBe('the old garden')
    expect(index()).toEqual([['amherst', null, 'Amherst, Massachusetts']])
    // a place with a save of its own keeps it
    globalThis.localStorage.setItem(OLD_SAVE_KEY, old('an older garden'))
    moveOldSave()
    expect(readSave('amherst')).toBe('the old garden')
    // and text the page didn't write is kept under the broken key
    globalThis.localStorage.setItem(OLD_SAVE_KEY, 'not a save')
    moveOldSave()
    expect(globalThis.localStorage.getItem(OLD_SAVE_KEY)).toBeNull()
    expect(globalThis.localStorage.getItem(BROKEN_SAVE_KEY)).toBe('not a save')
    expect(index()).toEqual([['amherst', null, 'Amherst, Massachusetts']])
  })
})
