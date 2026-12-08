import { describe, expect, it } from 'bun:test'
import { sceneTime } from '../play/session'
import { epochMillis } from '../types/units'
import { atDayOfYear, weatherDayOfYear } from './sun'

const DAYS = Array.from({ length: 365 }, (_, index) => index + 1)
const iso = (millis: number): string => new Date(millis).toISOString()

/**
 * The sun scrubber shows `weatherDayOfYear` and moves the clock with `atDayOfYear`, so the two
 * are one round trip. 2024 is a leap year and 2023 isn't
 */
describe("the sun scrubber's day and the date it lands on", () => {
  it('lands each day of the 365 on a date that reads back as that day, at the same hour', () => {
    for (const year of [2023, 2024]) {
      const from = epochMillis(Date.UTC(year, 6, 23, 16, 45))
      const landed = DAYS.map((day) => atDayOfYear(from, day))
      expect(landed.map(weatherDayOfYear), String(year)).toEqual(DAYS)
      expect(new Set(landed.map((millis) => iso(millis).slice(11))), String(year)).toEqual(
        new Set(['16:45:00.000Z']),
      )
      expect(iso(atDayOfYear(from, 59))).toBe(`${String(year)}-02-28T16:45:00.000Z`)
      expect(iso(atDayOfYear(from, 60))).toBe(`${String(year)}-03-01T16:45:00.000Z`)
      expect(iso(atDayOfYear(from, 365))).toBe(`${String(year)}-12-31T16:45:00.000Z`)
    }
  })

  it('puts back the instant it read, with February 29 read as February 28', () => {
    // every hour of 2024, at half past
    const hours = Array.from({ length: 366 * 24 }, (_, hour) =>
      epochMillis(Date.UTC(2024, 0, 1, hour, 30)),
    )
    expect(hours.map((at) => iso(atDayOfYear(at, weatherDayOfYear(at))))).toEqual(
      hours.map((at) => iso(at).replace('2024-02-29', '2024-02-28')),
    )
  })

  it('puts a season day on the date the play page draws it on', () => {
    const zones = [
      { timezone: 'America/New_York', utcOffsetHours: -5 },
      { timezone: 'Australia/Sydney', utcOffsetHours: 10 },
    ]
    for (const zone of zones) {
      for (const year of [2023, 2024]) {
        const newYear = sceneTime(1, year, zone)
        const scrubbed = DAYS.map((day) => iso(atDayOfYear(newYear, day)).slice(0, 10))
        const drawn = DAYS.map((day) => iso(sceneTime(day, year, zone)).slice(0, 10))
        expect(scrubbed, `${zone.timezone} in ${String(year)}`).toEqual(drawn)
      }
    }
  })
})
