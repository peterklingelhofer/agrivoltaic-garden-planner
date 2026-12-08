import { readdirSync, readFileSync } from 'node:fs'
import { afterAll, beforeAll, describe, expect, it } from 'bun:test'
import { installGameCore } from '../sim/core'
import { rustAgroCore } from '../sim/rust-core'
import { gameApply, gameNew, type GameView, placeFromFiles } from '../sim/rust-game'
import { utcOffsetMinutesAt } from '../sim/timezone'
import { codeOf } from '../simulation/evidence'
import { makeBed, makePlot } from '../state/defaults'
import { dayOfYearUtc } from '../state/sun'
import { cameraSubjectFor, digitForSelection, sceneTime, seasonYearOf } from './session'

const iso = (millis: number): string => new Date(millis).toISOString()

describe("the camera's subject", () => {
  it('is the chosen bed while the page follows it, and the whole plot otherwise', () => {
    const plot = { ...makePlot(), beds: [makeBed(1), makeBed(2)] }
    expect(cameraSubjectFor(plot, 1, true)).toEqual({ kind: 'bed', id: makeBed(2).id })
    expect(cameraSubjectFor(plot, 1, false)).toEqual({ kind: 'plot' })
    // no bed chosen, a bed the plot lacks, and no plot drawn yet
    expect(cameraSubjectFor(plot, null, true)).toEqual({ kind: 'plot' })
    expect(cameraSubjectFor(plot, 5, true)).toEqual({ kind: 'plot' })
    expect(cameraSubjectFor(null, 0, true)).toEqual({ kind: 'plot' })
  })
})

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

describe("the scene's pointer choosing a bed", () => {
  const view = (screen: Partial<GameView['screen']>): GameView =>
    ({
      screen: { bed: null, choosing: false, guide: null, ...screen },
      beds: [{ id: 'bed-1' }, { id: 'bed-2' }],
    }) as unknown as GameView

  it("presses the digit of a bed that isn't the chosen one", () => {
    expect(digitForSelection('bed-2', view({}))).toBe('2')
    expect(digitForSelection('bed-1', view({ bed: 1 }))).toBe('1')
  })

  it('presses nothing for the chosen bed, no bed, or while a digit means a crop or a card', () => {
    expect(digitForSelection('bed-2', view({ bed: 1 }))).toBeNull()
    expect(digitForSelection(null, view({ bed: 1 }))).toBeNull()
    expect(digitForSelection('bed-9', view({}))).toBeNull()
    expect(digitForSelection('bed-2', view({ choosing: true }))).toBeNull()
    expect(digitForSelection('bed-2', view({ guide: { first: 0, card: null } }))).toBeNull()
  })
})
