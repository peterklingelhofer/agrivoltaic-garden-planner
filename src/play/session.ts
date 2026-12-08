import { create } from 'zustand'
import { placeFiles } from '../data/place-files'
import { type ResolvedSite, siteForYear } from '../data/site'
import { at, MONTH_START_DAY, monthOfDay } from '../data/util'
import { clamp } from '../sim/math'
import { ensureGameCore } from '../sim/rust-core-load'
import {
  type GameKey,
  type GameNewInput,
  gameNew,
  type GameOutcome,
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
import { type BedLooks, useBedLook } from '../state/bed-look'
import { type CameraSubject, useCameraSubject } from '../state/camera-subject'
import { prefersReducedMotion } from '../state/motion'
import { useSceneEffects } from '../state/scene-effects'
import { type AsyncState, failed, idle, loading, ready } from '../state/slices'
import { DEFAULT_TIME, useAppStore } from '../state/store'
import type { GardenPlot } from '../types/garden'
import type { Site } from '../types/site'
import { epochMillis, type EpochMillis } from '../types/units'
import type { MeasuredYear } from '../types/weather'
import { readFollow, writeFollow } from './follow'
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
  /** The scene's camera follows the chosen bed, `src/play/follow.ts` */
  readonly follow: boolean
  /**
   * The scene's clock is running through the night to the new morning, for about two seconds
   * after the day's end, so the page can hold the new date back until the morning comes. Never
   * true for a visitor who asked for less motion
   */
  readonly night: boolean
  /** A garden on the place: the one saved for it where that save restores, and a new one otherwise */
  start(resolved: ResolvedSite): Promise<void>
  key(key: GameKey): void
  setFollow(follow: boolean): void
}

/** The year the scene's clock is in, the planner's own fixed day's */
const SCENE_YEAR = new Date(DEFAULT_TIME).getUTCFullYear()
const MINUTE_MS = 60_000
const HOUR_MS = 60 * MINUTE_MS
const DAY_MS = 24 * HOUR_MS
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

/** How long a night takes on the scene, in milliseconds: a design figure */
export const NIGHT_MS = 2000
/** From a morning's 10:00 to midnight, where a night over quiet days moves on to the new date */
const TO_MIDNIGHT_MS = 14 * HOUR_MS

/** How far into the shown day of 24 hours the clock is `along` the night, eased in and out */
const shownMs = (along: number): number =>
  ((1 - Math.cos(Math.PI * clamp(along, 0, 1))) / 2) * DAY_MS

/**
 * The scene's clock `along` the night, 0 to 1, from one morning's 10:00 to the next one's: a day
 * of 24 hours shown, eased in and out, so the sun sets on the evening and rises on the morning.
 * The quiet days a night passes over all go by in that one night: the clock runs on from `from`
 * to midnight, then on from the midnight before `to` into the new morning, so the date moves on
 * in the dark
 */
export const nightTime = (from: EpochMillis, to: EpochMillis, along: number): EpochMillis => {
  const shown = shownMs(along)
  return epochMillis(shown < TO_MIDNIGHT_MS ? from + shown : to - (DAY_MS - shown))
}

/**
 * Whether the scene's clock runs through a night to the morning a key brought: the end of a day,
 * which moves the garden on to a later morning of the same season. A verb leaves the same
 * morning, a season's close puts the plan page up on the next season's first morning and a new
 * garden starts over, so none of them runs a night
 */
export const passesNight = (outcome: GameOutcome, before: GameView, after: GameView): boolean =>
  outcome.kind === 'day' && after.season === before.season && after.day > before.day

/** The night under way: its last frame asked for, the morning it ends on, and that morning's garden */
interface Night {
  frame: number
  readonly to: EpochMillis
  morning: (() => void) | null
}

let night: Night | null = null

/**
 * The night under way ends at once, where there's one: the new morning's garden drawn if it isn't
 * yet, and the clock on its 10:00. A key pressed in the night acts on that morning, which the
 * rules already hold
 */
const endNight = (): void => {
  if (night === null) return
  const { frame, to, morning } = night
  night = null
  cancelAnimationFrame(frame)
  morning?.()
  useAppStore.getState().setTime(to)
  usePlay.setState({ night: false })
}

/**
 * The scene's clock from the morning at `from` through the evening and the night to the morning
 * at `to`, a frame at a time over `NIGHT_MS`. The new morning's garden is drawn once the clock is
 * past midnight, so the beds change in the dark
 */
const passNight = (from: EpochMillis, to: EpochMillis, morning: () => void): void => {
  const startedAt = performance.now()
  const step = (): void => {
    const under = night
    if (under === null) return
    const along = (performance.now() - startedAt) / NIGHT_MS
    if (along >= 1) {
      endNight()
      return
    }
    const dawn = under.morning
    if (dawn !== null && shownMs(along) >= TO_MIDNIGHT_MS) {
      under.morning = null
      dawn()
      if (night !== under) return
    }
    useAppStore.getState().setTime(nightTime(from, to, along))
    under.frame = requestAnimationFrame(step)
  }
  night = { frame: requestAnimationFrame(step), to, morning }
  usePlay.setState({ night: true })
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

/** What the camera is on: the chosen bed while the page follows it, and the whole plot otherwise */
export const cameraSubjectFor = (
  plot: GardenPlot | null,
  bed: number | null,
  follow: boolean,
): CameraSubject => {
  const id = bed === null ? null : (plot?.beds[bed]?.id ?? null)
  return follow && id !== null ? { kind: 'bed', id } : { kind: 'plot' }
}

/** The bed the screen has chosen, drawn as the selected bed, with the camera on it if it follows */
const showBed = (bed: number | null, follow: boolean): void => {
  const store = useAppStore.getState()
  store.selectBed(bed === null ? null : (store.plot?.beds[bed]?.id ?? null))
  useCameraSubject.getState().set(cameraSubjectFor(store.plot, bed, follow))
}

/** Rain on the day that wets every bed's soil on the scene, in millimeters: a design threshold */
const WETTING_RAIN_MM = 2

/**
 * How each bed looks this morning, by its id: wet where it was watered or the day's rain reached
 * `WETTING_RAIN_MM`, thirsty and ripe where the rules' word for it is "thirsty" or "ready"
 */
export const bedLooksOf = (view: GameView): BedLooks => {
  const rained = view.weather.rain_mm >= WETTING_RAIN_MM
  return Object.fromEntries(
    view.beds.map((bed) => [
      bed.id,
      {
        wet: bed.watered_mm > 0 || rained,
        thirsty: bed.status_word === 'thirsty',
        ripe: bed.status_word === 'ready',
      },
    ]),
  )
}

/** Each bed's look this morning, for the scene's soil and the marker over a ripe crop */
export const showLooks = (view: GameView): void => useBedLook.getState().set(bedLooksOf(view))

/**
 * The garden as the rules left it: its plot, each bed's look, the chosen bed, its day on the
 * scene's clock in its season's year, and that year's weather. After the end of a day
 * (`overnight`) the clock runs through the night first, and the new morning's plot and looks are
 * drawn past its midnight. A visitor who asked for less motion gets the morning at once
 */
const showGarden = (
  view: GameView,
  resolved: ResolvedSite,
  follow: boolean,
  overnight: boolean,
): void => {
  const store = useAppStore.getState()
  const year = seasonYearOf(seedOf(resolved.site), resolved.years, view.season)
  showWeather(resolved, year)
  const plot = gamePlot()
  const morning = (): void => {
    useAppStore.getState().setPlot(plot)
    showLooks(view)
  }
  const from = store.timeUtcMillis
  const to = sceneTime(view.day, year?.year ?? SCENE_YEAR, resolved.site)
  if (overnight && to > from && !prefersReducedMotion()) {
    passNight(from, to, morning)
  } else {
    morning()
    store.setTime(to)
  }
  // the chosen bed at once, night or not, so a click in the night chooses a bed as one by day does
  showBed(view.screen.bed, follow)
}

/** The digits, `rules::screen::Key::Digit`: a bed, a crop on a list or a card in the guide */
export const DIGITS: readonly GameKey[] = ['1', '2', '3', '4', '5', '6', '7', '8', '9']

/**
 * The keys that do something to a bed the scene shows for a moment: W, H and D, and a crop's digit
 * on P's list, which sows it
 */
const SHOWN_VERBS: readonly GameKey[] = ['W', 'H', 'D', ...DIGITS]

/**
 * What the scene shows for a moment after a verb the player did to a bed: the water it was
 * given, a crop sown in it growing in plant by plant, a harvest leaving it plant by plant, or
 * picking over a perennial that stands on, and a plant dug up, which leaves the same way. A
 * morning's own events, the window-close picks, the frosts and the plan's sowings among them, show
 * nothing: days have gone by. A crop started under cover shows nothing either, since nothing goes
 * in the bed yet. Asked for before the plot is drawn again, so a plant that leaves is still drawn,
 * going
 */
const showEffects = (
  key: GameKey,
  view: GameView,
  before: GardenPlot | null,
  after: GardenPlot,
): void => {
  if (before === null || !SHOWN_VERBS.includes(key)) return
  const effects = useSceneEffects.getState()
  for (const event of view.events) {
    if (event.kind === 'watered') {
      const bed = before.beds[event.bed]
      if (bed !== undefined) effects.water(bed.id)
    } else if (event.kind === 'sown' && !event.indoors) {
      const bed = after.beds[event.bed]
      const planting = bed?.plantings.find((each) => each.id === event.planting)
      if (bed !== undefined && planting !== undefined) effects.plant(bed.id, planting.id)
    } else if (event.kind === 'ended' && event.outcome === 'harvested') {
      const bed = before.beds[event.bed]
      const planting = bed?.plantings.find((each) => each.id === event.planting)
      if (bed === undefined || planting === undefined) continue
      const kept = after.beds[event.bed]?.plantings.some((each) => each.id === planting.id)
      effects.harvest(bed.id, planting, kept ?? false)
    } else if (event.kind === 'dug_up') {
      const bed = before.beds.find((each) => each.id === event.bed_id)
      const planting = bed?.plantings[0]
      if (bed !== undefined && planting !== undefined) effects.harvest(bed.id, planting, false)
    }
  }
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

/**
 * The digit that chooses the bed the scene's pointer just selected, or null where the selection
 * is the rules' chosen bed already, names no bed, or a digit means something else right now: a
 * crop on P's list, a card in the field guide
 */
export const digitForSelection = (selected: string | null, view: GameView): GameKey | null => {
  const { screen, beds } = view
  if (screen.choosing || screen.guide !== null) return null
  const index = beds.findIndex((bed) => bed.id === selected)
  return index < 0 || index === screen.bed ? null : (DIGITS[index] ?? null)
}

/** Each start supersedes the one before, so a slow lookup's garden never replaces a newer one */
let starts = 0

export const usePlay = create<PlayState>()((set, get) => ({
  place: null,
  game: idle(),
  unsaved: null,
  drawn: false,
  follow: readFollow(),
  night: false,

  start: async (resolved) => {
    starts += 1
    const turn = starts
    // the garden on the scene is left behind: its night ends, and its beds lose their looks
    endNight()
    useBedLook.getState().clear()
    set({ place: resolved, game: loading() })
    try {
      const [input] = await Promise.all([gardenInput(resolved), ensureGameCore(import.meta.env)])
      if (turn !== starts) return
      // `restore` puts a save back on the place of the garden `new` made, so `new` comes first
      const made = gameNew(input)
      const back = restored(resolved.site)
      const view = back ?? made
      showPlace(resolved)
      showGarden(view, resolved, get().follow, false)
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
    // a key in the night lands on its morning at once, so it acts on the garden as it stands
    endNight()
    const pressed = attempt(() => gamePress(key))
    if (!pressed.ok) {
      set({ game: failed(`The rules couldn't answer that key: ${pressed.message}`) })
      return
    }
    const { outcome, view } = pressed.value
    // a key that changed only the screen, or a verb the rules refused, left the garden as it was,
    // so there's nothing to draw or save but the chosen bed. The view is kept before the scene
    // is told, since the scene's selection is read back against it
    if (outcome === null || outcome.kind === 'refused') {
      set({ game: ready(view) })
      if (view.screen.bed !== game.value.screen.bed) showBed(view.screen.bed, get().follow)
      return
    }
    // the rest is a morning, the season's close or N twice's new garden, saved at once so a
    // reload doesn't bring the old one back
    showEffects(key, view, useAppStore.getState().plot, gamePlot())
    set({ game: ready(view), unsaved: saveGarden(place, view) })
    showGarden(view, place, get().follow, passesNight(outcome, game.value, view))
  },

  setFollow: (follow) => {
    set({ follow })
    writeFollow(follow)
    // the camera answers at once: to the chosen bed, or back out to the whole plot
    const { game } = get()
    if (game.status === 'ready') showBed(game.value.screen.bed, follow)
  },
}))

/**
 * A bed the scene's pointer selects is chosen in the rules too, as its digit chooses it, so a
 * click on a bed and W water it. The scene's selection is the rules' chosen bed and nothing else:
 * a press on the ground, which deselects in the planner, leaves the game's bed chosen, and so does
 * a click while P's list or the field guide is open, when a digit means a crop or a card. The
 * bed's own digit, a morning or the season's close put it down
 */
useAppStore.subscribe((state, before) => {
  if (state.selectedBedId === before.selectedBedId) return
  const { game, key } = usePlay.getState()
  if (game.status !== 'ready') return
  const digit = digitForSelection(state.selectedBedId, game.value)
  if (digit !== null) {
    key(digit)
    return
  }
  const chosen = game.value.screen.bed
  const id = chosen === null ? null : (state.plot?.beds[chosen]?.id ?? null)
  if (state.selectedBedId !== id) state.selectBed(id)
})
