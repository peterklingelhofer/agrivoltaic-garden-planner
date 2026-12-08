import { readdirSync, readFileSync } from 'node:fs'
import { afterAll, beforeAll, describe, expect, it } from 'bun:test'
import { installGameCore } from '../sim/core'
import { rustAgroCore } from '../sim/rust-core'
import { gameApply, gameNew, placeFromFiles } from '../sim/rust-game'
import { utcOffsetMinutesAt } from '../sim/timezone'
import { codeOf } from '../simulation/evidence'
import { dayOfYearUtc } from '../state/sun'
import { sceneTime, seasonYearOf } from './session'

const iso = (millis: number): string => new Date(millis).toISOString()

describe("the scene's clock on the garden's day", () => {
  it('puts the sun at 10:00 on the date the season names, in its own year and zone', () => {
    const amherst = { timezone: 'America/New_York', utcOffsetHours: -5 }
    // 2020 is a leap year, and a season leaves February 29 out as its weather does
    expect(iso(sceneTime(59, 2020, amherst))).toBe('2020-02-28T15:00:00.000Z')
    expect(iso(sceneTime(60, 2020, amherst))).toBe('2020-03-01T15:00:00.000Z')
    expect(iso(sceneTime(365, 2020, amherst))).toBe('2020-12-31T15:00:00.000Z')
    // 10:00 on the summer clock
    expect(iso(sceneTime(196, 2019, amherst))).toBe('2019-07-15T14:00:00.000Z')

    // a UTC+10 site: 10:00 in July is midnight UTC on the same day
    const sydney = { timezone: 'Australia/Sydney', utcOffsetHours: 10 }
    expect(iso(sceneTime(196, 2019, sydney))).toBe('2019-07-15T00:00:00.000Z')
    // and January's summer clock is UTC+11, where 10:00 is the day before in UTC, so the scene
    // stands at the first hour of the day in UTC, 11:00 there
    const newYear = sceneTime(1, 2019, sydney)
    expect(iso(newYear)).toBe('2019-01-01T00:00:00.000Z')
    expect(dayOfYearUtc(newYear)).toBe(1)
    expect(utcOffsetMinutesAt(sydney.timezone, newYear)).toBe(11 * 60)
  })
})

/*
  The game core plays here from the file `bun run rust:wasm` ships, as `src/sim/rust-game.test.ts`
  plays it, to hold the page's year to the one the rules ran each season on
*/
const PLACE = 'game/assets/places/amherst'

describe('the year a season runs on', () => {
  beforeAll(async () => {
    const bytes = readFileSync('public/agv-game.wasm')
    installGameCore(rustAgroCore(await WebAssembly.instantiate(await WebAssembly.compile(bytes))))
  })

  afterAll(() => {
    installGameCore(null)
  })

  it('is the measured year the rules draw for it', () => {
    const read = (file: string): string => readFileSync(`${PLACE}/${file}`, 'utf8')
    const years = readdirSync(`${PLACE}/years`)
      .filter((file) => file.endsWith('.json'))
      .sort()
      .map((file) => Number(file.replace('.json', '')))
    const site = read('site.json')
    const seed = codeOf((JSON.parse(site) as { readonly id: string }).id) >>> 0
    const files = {
      site,
      typical: read('typical.json'),
      years: years.map((year) => [year, read(`years/${String(year)}.json`)] as const),
      provenance: read('provenance.json'),
    }
    const measured = years.map((year) => ({ year }))
    gameNew(placeFromFiles(files, seed))
    for (const season of [1, 2]) {
      gameApply({ kind: 'accept_plan' })
      let ran: string | null = null
      for (let days = 0; ran === null; days += 1) {
        expect(days, 'a season closes within its 365 days').toBeLessThan(366)
        const { outcome } = gameApply({ kind: 'end_day' })
        if (outcome.kind === 'season') ran = outcome.boundary.year_label
      }
      expect(ran).toBe(String(seasonYearOf(seed, measured, season)?.year))
    }
  }, 120_000)
})
