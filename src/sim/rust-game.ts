/**
 * The game's calls into its Rust rules, typed with the shapes of their answers.
 *
 * The game core, `public/agv-game.wasm` (`crates/agv-game-web`), holds one garden and answers every
 * op through the crop science's own `callJson`, so it loads the same way and only the game's page
 * loads it. Every call goes through `requireGameCore` and refuses until `ensureGameCore` has
 * installed it. An `err` envelope arrives as a thrown `Error` carrying the Rust's message, and a
 * verb the rules refuse is no error: it's an outcome, `refused`, with the rules' own sentence.
 * The page sends each key by its name (`gamePress`), and the view comes back with the screen the
 * rules keep over the garden and every line it says, so the page prints them and decides nothing.
 *
 * The types are written by hand from the crate's view structs, with the Rust side's snake_case
 * field names, except the plot, which is the planner's own `GardenPlot`.
 * `src/sim/rust-game.test.ts` plays a season through these and holds a real view to the types
 */

import type { GardenPlot } from '../types/garden'
import type { OutcomeKind } from '../types/simulation'
import { requireGameCore } from './core'

/**
 * A verb, `{ kind: 'plant', bed: 0, crop_id: 'arugula' }`. A bed is its index in `GameView.beds`.
 * `move_row`, `resize_row`, `build_bed`, `choose_offer`, `dig_up`, `drip` and `accept_plan` are
 * verbs between seasons
 */
export type GameVerb =
  | { readonly kind: 'plant'; readonly bed: number; readonly crop_id: string }
  | { readonly kind: 'water'; readonly bed: number }
  | { readonly kind: 'harvest'; readonly bed: number }
  | { readonly kind: 'end_day' }
  /** The row's west edge to `x_m` east of the plot's corner, inside `GameRow.span` */
  | { readonly kind: 'move_row'; readonly x_m: number }
  /** The row as this many module columns, 2 to 10, its west edge where it stands */
  | { readonly kind: 'resize_row'; readonly columns: number }
  /** The bed's offer of this crop moves to the front of its offers, so it sows first */
  | { readonly kind: 'choose_offer'; readonly bed: number; readonly crop_id: string }
  /** The plant standing in the bed comes out, so the plan offers the bed crops this season */
  | { readonly kind: 'dig_up'; readonly bed: number }
  /** Drip goes on the bed, so the barrel waters it each morning it wants water, or comes off it */
  | { readonly kind: 'drip'; readonly bed: number }
  /**
   * A new bed on the middle band, where no bed is and the row doesn't stand, up to nine beds, eight
   * beside the row
   */
  | { readonly kind: 'build_bed' }
  | { readonly kind: 'accept_plan' }

/** A rectangle on the plot in meters, `x` east and `y` north of the plot's southwest corner */
export interface GameFootprint {
  readonly x: number
  readonly y: number
  /** East to west */
  readonly width: number
  /** North to south */
  readonly length: number
}

/** A day's weather in degrees C and millimeters */
export interface GameWeather {
  readonly high_c: number
  readonly low_c: number
  readonly rain_mm: number
  /** `false` where the year carries no rain and the day's share of the monthly normal stands in */
  readonly rain_measured: boolean
}

/** What needs the player this morning */
export interface GameNeed {
  readonly kind: 'harvest' | 'water' | 'frost' | 'plant'
  readonly bed: number
  /** On a frost, how low tonight falls */
  readonly low_c?: number
}

/** What a verb did, in the order it happened */
export type GameEvent =
  | {
      readonly kind: 'sown'
      readonly bed: number
      readonly planting: string
      /** Started under cover, to be set out later */
      readonly indoors: boolean
    }
  | { readonly kind: 'set_out'; readonly bed: number; readonly planting: string }
  | { readonly kind: 'watered'; readonly bed: number; readonly mm: number }
  /** A planting's season ended: harvested, frosted, refused, too dark or unripe */
  | {
      readonly kind: 'ended'
      readonly bed: number
      readonly planting: string
      readonly crop_id: string
      readonly outcome: OutcomeKind
      /** The share of a full crop it brought in, 0 to 1 */
      readonly realized: number
      /** The harvest's stars, 0 to 3, from `realized` by the rules' cut points (`rules::text::stars`) */
      readonly stars: number
      /**
       * The harvest's weight in kilograms (`rules::day::kilograms`). Null for an end that brought
       * in no harvest, and for a crop with no full-sun yield on record
       */
      readonly kg: number | null
      /**
       * The harvest's share and weight as a done bed's row says them after its stars
       * (`rules::text::yield_words`), "84% of full yield, 0.9 kg dry". Null for an end that brought
       * in no harvest
       */
      readonly words: string | null
      readonly explanation: string
    }
  | { readonly kind: 'row_moved'; readonly x_m: number }
  /** The row was lengthened or shortened, to this many module columns */
  | { readonly kind: 'row_resized'; readonly columns: number }
  | { readonly kind: 'offer_chosen'; readonly bed_id: string; readonly crop_id: string }
  /** The plant standing in the bed was dug up, and the bed is free from the season's first day */
  | { readonly kind: 'dug_up'; readonly bed_id: string; readonly crop_id: string }
  /** Drip went on the bed, `on`, or came off it */
  | { readonly kind: 'drip'; readonly bed: number; readonly on: boolean }
  /** A new bed was built, `bed` its index in `GameView.beds` */
  | { readonly kind: 'bed_built'; readonly bed: number }
  | { readonly kind: 'plan_accepted' }
  /** A crop's first harvest in this garden earned its field guide card */
  | { readonly kind: 'card_earned'; readonly crop_id: string }

/** A bed's one word this morning, `Garden::status_word` */
export type GameStatusWord =
  | 'ready'
  | 'thirsty'
  | 'sown'
  | 'standing'
  | 'growing'
  | 'frosted'
  | 'done'
  | 'empty'

/** The planting standing in a bed. Days are days of the season, 1 to 365 */
export interface GamePlanting {
  readonly crop_id: string
  readonly label: string
  readonly sown_day: number
  /** The day it goes into the bed: its sowing day, or the end of its raising days under cover */
  readonly set_out_day: number
  readonly harvest_start_day: number
  readonly harvest_end_day: number
  /** Its heat is in and its harvest window is open */
  readonly ready: boolean
  /** Degree-days gathered so far */
  readonly gdd: number
}

export interface GameBed {
  readonly id: string
  readonly label: string
  readonly footprint: GameFootprint
  readonly irrigated: boolean
  /** Drip is laid on the bed, so the barrel waters it each morning it wants water */
  readonly drip: boolean
  /** Water given this morning, by hand or by drip, 0 until the bed is watered */
  readonly watered_mm: number
  readonly status_word: GameStatusWord
  /** Standing under cover or in the ground, null where nothing does */
  readonly planting: GamePlanting | null
}

/** The panel row and the figures the coarse driver reads of it */
export interface GameRow {
  readonly footprint: GameFootprint
  /** The strips within one pitch of the row, the one the modules face first */
  readonly front_strip: GameFootprint
  readonly back_strip: GameFootprint
  /** Where the row's west edge can stand, west end first, in meters east of the plot's corner */
  readonly span: readonly [west: number, east: number]
  /** The row's module columns, 2 to 10, which the up and down arrows change between seasons */
  readonly columns: number
  readonly collector_width_m: number
  readonly pitch_m: number
  readonly tilt_deg: number
  readonly clearance_height_m: number
  readonly row_azimuth_deg: number
  readonly surface_azimuth_deg: number
  readonly transmittance: number
}

/** The rain barrel at the row's low edge, in liters: the rain the row catches fills it */
export interface GameBarrel {
  readonly liters: number
  readonly capacity_l: number
}

/** One crop on offer for a bed */
export interface GameOffer {
  readonly crop_id: string
  readonly label: string
  /** The calendar's sowing day, a day of the year */
  readonly sow_day: number
  readonly score: number
  /** `true` for a recommended crop, `false` for a marginal one */
  readonly recommended: boolean
}

/** A bed's offers, best first */
export interface GameBedPlan {
  readonly bed_id: string
  /** The player chose the first offer with `choose_offer`, so it sows first */
  readonly chosen: boolean
  readonly offers: readonly GameOffer[]
}

/** What the pests took of one harvest */
export interface GamePestLoss {
  /** The bed's index in `GameView.beds` */
  readonly bed: number
  readonly crop_id: string
  readonly label: string
  /** The share of the harvest, 0 to 1 */
  readonly share: number
  /** "Pests took 21% of the arugula" */
  readonly line: string
}

/** The year a season runs on */
export interface GameYear {
  /** The calendar year, null for the typical year */
  readonly year: number | null
  /** As a season's close names it in `year_label`: "2016" or "a typical year" */
  readonly label: string
}

/** A season's close */
export interface GameBoundary {
  readonly season: number
  readonly year_label: string
  /** The season in one line */
  readonly line: string
  /** The standing's verdict over every season so far */
  readonly verdict: string
  /** The coach's advice on the season */
  readonly advice: string
  /** Each harvest the pests took from, empty in a season they took nothing from */
  readonly pests: readonly GamePestLoss[]
  /** The planner's note on the pest figure, null where `pests` is empty */
  readonly pest_note: string | null
  /**
   * The kilograms the season's harvests brought in, each harvest's weight summed. Null where no
   * harvest had a weight, which a crop with no full-sun yield on record has none of
   */
  readonly harvest_kg: number | null
  /**
   * The kilograms of `harvest_kg` from grain, pulses, seed and dried herb
   * (`rules::worth::weighed_apart`), which the close says as their own weight. Null where none of
   * them had a weight
   */
  readonly grain_kg: number | null
  /**
   * The rest of `harvest_kg`, its vegetables and fruit, as days of one person's at the WHO's 400 g
   * a day. Null where every weighed harvest was weighed apart
   */
  readonly person_days: number | null
  /** The row's electricity over the season's year as days of an average US home's, at EIA's figure */
  readonly home_days: number | null
  /**
   * The minutes the season's work took, summed from the rules' figure for each verb and for the
   * plan's sowings and the garden's own picks (`rules::labor`). Null for a season that closed
   * before the garden kept the tally
   */
  readonly labor_minutes: number | null
  /** `harvest_kg` over the hours `labor_minutes` makes, null without either */
  readonly kg_per_hour: number | null
}

/** One quiet day passed over */
export interface GameDayLine {
  readonly day: number
  readonly date: string
  readonly weather: GameWeather
}

/** The morning a daily verb or the end of a day leaves */
export interface GameDayReport {
  readonly season: number
  readonly day: number
  readonly date: string
  readonly weather: GameWeather
  readonly needs: readonly GameNeed[]
  readonly events: readonly GameEvent[]
  /** The quiet days passed over to reach this morning, oldest first */
  readonly skipped: readonly GameDayLine[]
}

/** A season's close as the season outcome carries it, with the end of its year */
export interface GameSeasonClose extends GameBoundary {
  readonly events: readonly GameEvent[]
  readonly skipped: readonly GameDayLine[]
}

export type GameOutcome =
  | { readonly kind: 'day'; readonly report: GameDayReport }
  /** The season closed, and the view is the next season's first morning */
  | { readonly kind: 'season'; readonly boundary: GameSeasonClose }
  /** Nothing changed, and `reason` is the rules' sentence */
  | { readonly kind: 'refused'; readonly reason: string }

/**
 * A key by the name on it, `rules::screen::Key`: a digit from 1 to 9, the eight letters the game
 * reads, Space, Enter, Escape and the four arrows
 */
export type GameKey =
  | '1'
  | '2'
  | '3'
  | '4'
  | '5'
  | '6'
  | '7'
  | '8'
  | '9'
  | 'P'
  | 'W'
  | 'H'
  | 'D'
  | 'I'
  | 'B'
  | 'G'
  | 'N'
  | 'Space'
  | 'Enter'
  | 'Escape'
  | 'Left'
  | 'Right'
  | 'Up'
  | 'Down'

/** The field guide while it's open */
export interface GameGuide {
  /** Where its page starts in `GameView.cards`: 0, then 9, 18 and on */
  readonly first: number
  /** The crop whose card is open, null while only the list is up */
  readonly card: string | null
}

/** What the screen shows besides the garden, `rules::screen::Screen`. A restore starts a new one */
export interface GameScreen {
  /** A season's first morning, with the plan on offer, or a morning in the season */
  readonly page: 'plan' | 'day'
  /**
   * The chosen bed, an index into `GameView.beds`, or null where none is: a morning puts the
   * chosen bed down, and so does its own digit pressed again
   */
  readonly bed: number | null
  /** P was pressed, and the top line lists the chosen bed's crops on offer */
  readonly choosing: boolean
  /** N was pressed once on the plan page, and a second N starts a new garden */
  readonly new_garden: boolean
  /** Why the last key did nothing, as the rules word it, or what a second N would do */
  readonly message: string | null
  /** The quiet days the last end of day passed over */
  readonly quiet_days: number
  /** The last season's close the plan page shows, which a restore leaves out */
  readonly boundary: GameBoundary | null
  readonly guide: GameGuide | null
  /** The crops whose cards this morning announces */
  readonly earned: readonly string[]
}

/**
 * Every line either page can show, as `rules::text` writes them, with the rules' own characters.
 * The page shows the ones its page and its field guide call for, as the Bevy shell lays them out
 */
export interface GameLines {
  /** P's list, the field guide's list, a refusal or the morning's line */
  readonly top: string
  /** A row per bed, the chosen one marked with ">", padded into columns */
  readonly beds: readonly string[]
  /** A bed's crop and its word for a tip over the bed, "tomato, thirsty" or "empty", one per bed */
  readonly tips: readonly string[]
  /** The plan on offer, a line per bed, then the line on pests where there is one */
  readonly plan: readonly string[]
  /** The last season's close, the standing and the advice, null before the first season closes */
  readonly season: readonly [close: string, standing: string, advice: string] | null
  /** The plan page's prompt */
  readonly prompt: string
  /** The field guide's list while it's open, which the top line shows then */
  readonly guide: string | null
  /** The keys that work on the screen as it stands */
  readonly keys: string
  /** The rain barrel's level to the liter below and what it holds full, "Barrel 640 of 1,000 L" */
  readonly barrel: string
  /** The card the field guide has open */
  readonly card: GameCard | null
}

/** The garden this morning */
export interface GameView {
  /** Counted from 1 */
  readonly season: number
  /** The day of the season, 1 to 365 */
  readonly day: number
  /** "Apr 9" */
  readonly date: string
  /** The year this season runs on, which its close names in `year_label` */
  readonly year: GameYear
  /** The morning of a season's first day, before it has run */
  readonly between_seasons: boolean
  /** This season's plan was accepted, so its crops go in on their sowing days */
  readonly accepted: boolean
  readonly weather: GameWeather
  readonly needs: readonly GameNeed[]
  readonly beds: readonly GameBed[]
  readonly row: GameRow
  /** The rain barrel, which the water verb draws on */
  readonly barrel: GameBarrel
  readonly plot: GameFootprint
  /** In the order of `beds` */
  readonly plan: readonly GameBedPlan[]
  /** The last season's close, null before the first one */
  readonly boundary: GameBoundary | null
  /** The crops whose cards the garden has earned, in the order it earned them */
  readonly cards: readonly string[]
  /** What the last verb did, empty after `new`, `restore` and a refusal */
  readonly events: readonly GameEvent[]
  readonly screen: GameScreen
  readonly lines: GameLines
}

export interface GameApplied {
  readonly outcome: GameOutcome
  /** The morning the verb leaves */
  readonly view: GameView
}

export interface GamePressed {
  /** The verb's outcome, null for a key that changed only the screen */
  readonly outcome: GameOutcome | null
  readonly view: GameView
}

/** A figure on a card, the catalog's own number */
export interface GameFigure {
  /** "Light floor" */
  readonly label: string
  /** "15 mol/m2/day, tier C" */
  readonly reading: string
  /** The tier's letter, null where the catalog records none */
  readonly tier: string | null
}

/** A USDA pomological watercolor, on the twelve fruit cards that have one */
export interface GameWatercolor {
  /** Under the game's asset root, "pomological/peach.png" */
  readonly path: string
  readonly pom_id: string
  /** Its page on Wikimedia Commons */
  readonly page: string
  readonly width: number
  readonly height: number
  /** Shown under the image in full */
  readonly credit: string
}

/** A crop's field guide card */
export interface GameCard {
  readonly crop_id: string
  /** "Tomato" */
  readonly name: string
  readonly latin_name: string
  readonly figures: readonly GameFigure[]
  /** In quotation marks, with its locator after it */
  readonly sentence: string
  /** The citation line, or the mark for the planner's own words */
  readonly source_line: string
  readonly watercolor: GameWatercolor | null
}

/** `gameNew`'s input: the text of each of a place's files and the seed every draw is made from */
export interface GameNewInput {
  readonly site: string
  readonly typical: string
  /** In the order `provenance.json` names them, oldest first */
  readonly years: readonly { readonly year: number; readonly weather: string }[]
  readonly provenance: string
  readonly seed: number
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

/**
 * One op by name: the input written as JSON, the core's answer read back, and an `err` envelope
 * thrown as an `Error` that names the op and carries the Rust's message. The decoded answer is
 * read as the op's type, the one cast here: the crate is the source of these shapes
 */
const gameCall = <O>(name: string, input: object): O => {
  const envelope: unknown = JSON.parse(requireGameCore().callJson(name, JSON.stringify(input)))
  if (isRecord(envelope) && 'ok' in envelope) return envelope.ok as O
  const message =
    isRecord(envelope) && typeof envelope.err === 'string'
      ? envelope.err
      : 'an answer with neither ok nor err'
  throw new Error(`the game core refused ${name}: ${message}`)
}

/**
 * The text of a place's files, as `scripts/write-place.mjs` writes them under
 * `game/assets/places/<slug>/`, as `gameNew` takes them. Each year is its calendar year and the
 * text of `years/<year>.json`, in the order `provenance.json` names them, which `new` holds them to
 */
export const placeFromFiles = (
  files: {
    readonly site: string
    readonly typical: string
    readonly years: readonly (readonly [year: number, text: string])[]
    readonly provenance: string
  },
  seed: number,
): GameNewInput => ({
  site: files.site,
  typical: files.typical,
  years: files.years.map(([year, weather]) => ({ year, weather })),
  provenance: files.provenance,
  seed,
})

/** A garden on the place, the first season's first morning, in place of any garden before it */
export const gameNew = (input: GameNewInput): GameView => gameCall('new', input)

/** A key, as a player presses it: the screen follows it and any verb it sends */
export const gamePress = (key: GameKey): GamePressed => gameCall('press', { key })

/** A verb straight to the rules, for a bot or a test: the screen stays as it was */
export const gameApply = (verb: GameVerb): GameApplied => gameCall('apply', { verb })

export const gameView = (): GameView => gameCall('view', {})

/** The garden as the planner's plot, its beds and the row's array, which the scene draws as it is */
export const gamePlot = (): GardenPlot => gameCall('plot', {})

/** A crop's card, earned or not: `GameView.cards` says which the garden has earned */
export const gameCard = (cropId: string): GameCard => gameCall('card', { crop_id: cropId })

/** Every verb that would succeed this morning */
export const gameLegalVerbs = (): readonly GameVerb[] => gameCall('legal_verbs', {})

/** The garden as text to keep, `Garden::save`'s, which holds no place */
export const gameSave = (): string => gameCall('save', {})

/**
 * The garden a save holds, back on the place of the garden `gameNew` made, since a save doesn't
 * carry its place. A save that doesn't read is refused and the garden stays as it was
 */
export const gameRestore = (save: string): GameView => gameCall('restore', { save })
