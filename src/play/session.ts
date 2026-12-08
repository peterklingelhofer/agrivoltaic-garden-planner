import { create } from 'zustand'
import { placeFiles } from '../data/place-files'
import { type ResolvedSite, siteForYear } from '../data/site'
import { at, MONTH_START_DAY, monthOfDay } from '../data/util'
import { ensureGameCore } from '../sim/rust-core-load'
import {
  type GameKey,
  type GameNewInput,
  gameNew,
  gamePlot,
  gamePress,
  gameRestore,
  gameSave,
  type GameView,
  placeFromFiles,
} from '../sim/rust-game'
import { utcOffsetMinutesAt } from '../sim/timezone'
import { codeOf, unit } from '../simulation/evidence'
import { attempt, messageOf } from '../state/safe'
import { type AsyncState, failed, idle, loading, ready } from '../state/slices'
import { DEFAULT_TIME, useAppStore } from '../state/store'
import type { Site } from '../types/site'
import { epochMillis, type EpochMillis } from '../types/units'
import type { MeasuredYear } from '../types/weather'
import { keepBroken, readSave, writeSave } from './save'

/**
 * The game on this page: the rules' last view of the garden, with the screen over it and its
 * lines, and the save. The rules decide everything, in `public/agv-game.wasm`. This sends each key
 * to them, keeps what they answer, and sets the planner's store from it so the planner's scene
 * draws the garden as it stands
 */

interface PlayState {
  /** The lookup the garden stands on */
  readonly place: ResolvedSite | null
  readonly game: AsyncState<GameView>
  /** Why the garden wasn't saved after the last morning, null when it was */
  readonly unsaved: string | null
  /** The planner's store holds a garden of the game's, so its scene has one to draw */
  readonly drawn: boolean
  /** A garden on the place: the one saved for it where that save restores, and a new one otherwise */
  start(resolved: ResolvedSite): Promise<void>
  key(key: GameKey): void
}

/** The year the scene's clock is in, the planner's own fixed day's */
const SCENE_YEAR = new Date(DEFAULT_TIME).getUTCFullYear()
const MINUTE_MS = 60_000
const HOUR_MS = 60 * MINUTE_MS
/** The third integer of a season's year draw, `YEAR_DRAW` in `game/crates/rules/src/garden.rs` */
const YEAR_DRAW = 11

/** The seed the rules draw a garden from, `code_of(site.id) as u32` as `Garden::amherst` seeds it */
const seedOf = (site: Site): number => codeOf(site.id) >>> 0

/**
 * The measured year season `season` runs on, as the rules draw it from the seed and the years
 * this page hands them (`season_year` in `game/crates/rules/src/garden.rs`, the store's random
 * year), or null where the place has none and the season runs on the typical year. The view
 * doesn't carry it
 */
export const seasonYearOf = <Year extends { readonly year: number }>(
  seed: number,
  years: readonly Year[],
  season: number,
): Year | null => {
  const index = Math.floor(unit(seed, season, YEAR_DRAW) * years.length)
  return years[Math.min(index, years.length - 1)] ?? null
}

/**
 * 10:00 on the garden's clock on its day of the season, in the season's calendar year, so the sun
 * and the plants' growth follow the garden through its year. A season's days are a year's without
 * February 29, as its weather is, so a day is the same date in any year. East of UTC+10, where
 * 10:00 falls on the day before in UTC, it's the first hour of the day in UTC instead, since the
 * scene reads the day it draws in UTC
 */
export const sceneTime = (
  day: number,
  year: number,
  site: Pick<Site, 'timezone' | 'utcOffsetHours'>,
): EpochMillis => {
  const month = monthOfDay(day - 1)
  const midnightUtc = Date.UTC(year, month - 1, day - at(MONTH_START_DAY, month - 1))
  const tenUtc = midnightUtc + 10 * HOUR_MS
  const standard = site.utcOffsetHours * 60
  const offset = utcOffsetMinutesAt(site.timezone, tenUtc - standard * MINUTE_MS, standard)
  return epochMillis(Math.max(tenUtc - offset * MINUTE_MS, midnightUtc))
}

/**
 * The place, once a garden stands on it: where the sun is. The scene draws the weather of the
 * hour its clock is on as the planner's seasons step does while a season plays, its cloud and its
 * rain, with no light colors over the ground
 */
const showPlace = ({ site }: ResolvedSite): void => {
  const store = useAppStore.getState()
  store.setLocation(site.location, site.label)
  store.setSidebarStep('seasons')
  store.setOverlayOnSeasons(false)
  store.setSweeping(true)
}

/**
 * The weather the scene draws the garden's day from: its season's measured year with the site as
 * it was that year, as the seasons step reads a season's year, or the typical year where it runs
 * on none. Set again only when the season's year changes
 */
const showWeather = ({ site, weather }: ResolvedSite, year: MeasuredYear | null): void => {
  const next = year?.weather ?? weather
  const shown = useAppStore.getState().weather
  if (shown.status === 'ready' && shown.value === next) return
  // the store has no setter for a lookup it didn't make itself
  useAppStore.setState({
    site: ready(year === null ? site : siteForYear(site, year)),
    weather: ready(next),
  })
}

/** The bed the screen has chosen, drawn as the selected bed */
const showBed = (bed: number): void => {
  const store = useAppStore.getState()
  store.selectBed(store.plot?.beds[bed]?.id ?? null)
}

/**
 * The garden as the rules left it: its plot, its day on the scene's clock in its season's year,
 * that year's weather, the chosen bed
 */
const showGarden = (view: GameView, resolved: ResolvedSite): void => {
  const store = useAppStore.getState()
  const year = seasonYearOf(seedOf(resolved.site), resolved.years, view.season)
  showWeather(resolved, year)
  store.setPlot(gamePlot())
  store.setTime(sceneTime(view.day, year?.year ?? SCENE_YEAR, resolved.site))
  showBed(view.screen.bed)
}

/** The text of the place's four files, and the seed the planner draws a garden on its site from */
const gardenInput = async (resolved: ResolvedSite): Promise<GameNewInput> => {
  // the page's place sits in no directory under `game/assets/places`, so it's named for the page
  const files = await placeFiles(resolved, { slug: 'play', script: 'src/play/session.ts' })
  return placeFromFiles(
    {
      site: JSON.stringify(files.site),
      typical: JSON.stringify(files.typical),
      years: files.years.map(({ year, weather }) => [year, JSON.stringify(weather)] as const),
      provenance: JSON.stringify(files.provenance),
    },
    seedOf(resolved.site),
  )
}

/**
 * The garden saved for this site, back in the rules, or null where there's none. One that
 * doesn't restore is moved aside and the new garden stands
 */
const restored = (site: Site): GameView | null => {
  const save = readSave(site.id)
  if (save === null) return null
  const back = attempt(() => gameRestore(save))
  if (back.ok) return back.value
  keepBroken(site.id, save)
  return null
}

/** The garden saved under its place's key and named first in the index, or why it couldn't be */
const saveGarden = ({ site }: ResolvedSite, view: GameView): string | null => {
  const text = attempt(gameSave)
  return text.ok
    ? writeSave(
        {
          siteId: site.id,
          place: { location: site.location, label: site.label },
          season: view.season,
        },
        text.value,
      )
    : text.message
}

/** Each start supersedes the one before, so a slow lookup's garden never replaces a newer one */
let starts = 0

export const usePlay = create<PlayState>()((set, get) => ({
  place: null,
  game: idle(),
  unsaved: null,
  drawn: false,

  start: async (resolved) => {
    starts += 1
    const turn = starts
    set({ place: resolved, game: loading() })
    try {
      const [input] = await Promise.all([gardenInput(resolved), ensureGameCore(import.meta.env)])
      if (turn !== starts) return
      // `restore` puts a save back on the place of the garden `new` made, so `new` comes first
      const made = gameNew(input)
      const back = restored(resolved.site)
      const view = back ?? made
      showPlace(resolved)
      showGarden(view, resolved)
      // a garden brought back is saved again at once, so the index puts it first with its season.
      // A new one is saved once it's played
      set({
        game: ready(view),
        unsaved: back === null ? null : saveGarden(resolved, view),
        drawn: true,
      })
    } catch (cause) {
      if (turn === starts)
        set({ game: failed(`The garden couldn't be set out: ${messageOf(cause)}`) })
    }
  },

  key: (key) => {
    const { game, place } = get()
    if (game.status !== 'ready' || place === null) return
    const pressed = attempt(() => gamePress(key))
    if (!pressed.ok) {
      set({ game: failed(`The rules couldn't answer that key: ${pressed.message}`) })
      return
    }
    const { outcome, view } = pressed.value
    // a key that changed only the screen, or a verb the rules refused, left the garden as it was,
    // so there's nothing to draw or save but the chosen bed
    if (outcome === null || outcome.kind === 'refused') {
      if (view.screen.bed !== game.value.screen.bed) showBed(view.screen.bed)
      set({ game: ready(view) })
      return
    }
    // the rest is a morning, the season's close or N twice's new garden, saved at once so a
    // reload doesn't bring the old one back
    showGarden(view, place)
    set({ game: ready(view), unsaved: saveGarden(place, view) })
  },
}))
