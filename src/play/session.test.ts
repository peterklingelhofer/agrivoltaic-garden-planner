import { readdirSync, readFileSync } from 'node:fs'
import { afterAll, beforeAll, describe, expect, it } from 'bun:test'
import { installGameCore } from '../sim/core'
import { rustAgroCore } from '../sim/rust-core'
import {
  gameApply,
  gameNew,
  type GameOutcome,
  type GameView,
  placeFromFiles,
} from '../sim/rust-game'
import { utcOffsetMinutesAt } from '../sim/timezone'
import { codeOf } from '../simulation/evidence'
import { useBedLook } from '../state/bed-look'
import { makeBed, makePlot } from '../state/defaults'
import { dayOfYearUtc, sunAt } from '../state/sun'
import { bedId } from '../types/ids'
import { degreesLatitude, degreesLongitude, type EpochMillis } from '../types/units'
import {
  bedLooksOf,
  cameraSubjectFor,
  digitForSelection,
  nightTime,
  passesNight,
  sceneTime,
  seasonYearOf,
  showLooks,
} from './session'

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

describe('a night on the scene', () => {
  const amherst = { timezone: 'America/New_York', utcOffsetHours: -5 }
  const location = { latitudeDeg: degreesLatitude(42.37), longitudeDeg: degreesLongitude(-72.52) }
  const HOUR_MS = 3_600_000
  const dark = (time: EpochMillis): boolean => sunAt(location, time).elevationDeg < 0
  /** The clock at each of `steps` frames along a night, the first and the last included */
  const visited = (from: EpochMillis, to: EpochMillis, steps: number): readonly EpochMillis[] =>
    Array.from({ length: steps + 1 }, (_, step) => nightTime(from, to, step / steps))

  it('runs from the morning through the dark to the next morning', () => {
    const from = sceneTime(196, 2019, amherst)
    const to = sceneTime(197, 2019, amherst)
    expect(nightTime(from, to, 0)).toBe(from)
    expect(dark(nightTime(from, to, 0.5))).toBe(true)
    expect(nightTime(from, to, 1)).toBe(to)
    // the clock only runs forward, and the sun sets and rises on the way
    const times = visited(from, to, 40)
    expect(times.every((time, step) => time >= (times[step - 1] ?? from))).toBe(true)
    expect(dark(from) || dark(to)).toBe(false)
  })

  it('passes quiet days over in one night, its date moving on in the dark', () => {
    // a morning, nine quiet days, and the morning that needs the player
    const from = sceneTime(196, 2019, amherst)
    const to = sceneTime(206, 2019, amherst)
    const times = visited(from, to, 200)
    expect(times[0]).toBe(from)
    expect(times.at(-1)).toBe(to)
    // a frame's step is never more than an hour of clock, but at midnight, once
    const jumps = times.flatMap((time, step) => {
      const last = times[step - 1]
      return last !== undefined && time - last > HOUR_MS ? [[last, time] as const] : []
    })
    expect(jumps).toHaveLength(1)
    const [[evening, morning] = [from, to]] = jumps
    expect(dark(evening) && dark(morning)).toBe(true)
    expect(evening).toBeLessThan(from + 24 * HOUR_MS)
    expect(morning).toBeGreaterThan(to - 24 * HOUR_MS)
  })

  it("runs at a day's end on a later morning, and not for a verb, a season's close or a new garden", () => {
    const on = (season: number, day: number): GameView => ({ season, day }) as unknown as GameView
    const morning = { kind: 'day' } as GameOutcome
    const close = { kind: 'season' } as GameOutcome
    expect(passesNight(morning, on(1, 120), on(1, 121))).toBe(true)
    expect(passesNight(morning, on(1, 120), on(1, 134))).toBe(true)
    expect(passesNight(morning, on(1, 120), on(1, 120))).toBe(false)
    expect(passesNight(close, on(1, 365), on(2, 1))).toBe(false)
    expect(passesNight(morning, on(3, 1), on(1, 1))).toBe(false)
  })
})

describe("the beds' looks this morning", () => {
  const view = (rainMm: number): GameView =>
    ({
      weather: { rain_mm: rainMm },
      beds: [
        { id: 'bed-1', watered_mm: 0, status_word: 'thirsty' },
        { id: 'bed-2', watered_mm: 6, status_word: 'growing' },
        { id: 'bed-3', watered_mm: 0, status_word: 'ready' },
      ],
    }) as unknown as GameView

  it('writes a thirsty bed, a watered one and a ripe one for the scene', () => {
    useBedLook.getState().clear()
    showLooks(view(0))
    const { looks } = useBedLook.getState()
    expect(looks[bedId('bed-1')]).toEqual({ wet: false, thirsty: true, ripe: false })
    expect(looks[bedId('bed-2')]).toEqual({ wet: true, thirsty: false, ripe: false })
    expect(looks[bedId('bed-3')]).toEqual({ wet: false, thirsty: false, ripe: true })
  })

  it('wets every bed on a day with 2 mm of rain or more, and none on less', () => {
    expect(Object.values(bedLooksOf(view(2))).every((look) => look.wet)).toBe(true)
    expect(bedLooksOf(view(1.9))[bedId('bed-1')]?.wet).toBe(false)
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
