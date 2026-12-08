import { readdirSync, readFileSync } from 'node:fs'
import { afterAll, beforeAll, describe, expect, it } from 'bun:test'
import { keyOf } from '../play/keys'
import { installGameCore } from './core'
import { rustAgroCore } from './rust-core'
import {
  type GameBarrel,
  type GameBed,
  type GameBedPlan,
  type GameBoundary,
  type GameDayLine,
  type GameDayReport,
  type GameEvent,
  type GameFootprint,
  type GameGuide,
  type GameKey,
  type GameLines,
  type GameNeed,
  type GameOffer,
  type GamePestLoss,
  type GamePlanting,
  type GameRow,
  type GameScreen,
  type GameSeasonClose,
  type GameVerb,
  type GameView,
  type GameWeather,
  type GameYear,
  gameApply,
  gameCard,
  gameLegalVerbs,
  gameNew,
  gamePlot,
  gamePress,
  gameRestore,
  gameSave,
  gameView,
  placeFromFiles,
} from './rust-game'

/*
  The game core plays here from the file `bun run rust:wasm` ships, loaded inside this test rather
  than in the preload: the planner's suites never load the game, as the planner's pages never do
*/
const WASM = 'public/agv-game.wasm'
const PLACE = 'game/assets/places/amherst'

const instantiate = async (): Promise<WebAssembly.Instance> => {
  let bytes: Buffer
  try {
    bytes = readFileSync(WASM)
  } catch (cause) {
    throw new Error(
      `the game core isn't built: ${WASM} is missing. Run \`bun run rust:wasm\`, which builds it`,
      { cause },
    )
  }
  return WebAssembly.instantiate(await WebAssembly.compile(bytes), {})
}

/** Amherst's files as `new` takes them, its measured years in their files' order, oldest first */
const amherst = (seed: number) => {
  const read = (file: string): string => readFileSync(`${PLACE}/${file}`, 'utf8')
  const years = readdirSync(`${PLACE}/years`)
    .filter((file) => file.endsWith('.json'))
    .sort()
    .map((file) => [Number(file.replace('.json', '')), read(`years/${file}`)] as const)
  return placeFromFiles(
    {
      site: read('site.json'),
      typical: read('typical.json'),
      years,
      provenance: read('provenance.json'),
    },
    seed,
  )
}

/*
  What each key of a type holds, as `typeof` names it, with `null` and `array` told apart and `?`
  for a key that may be missing. Each table below `satisfies` the record of its type's keys, so a
  key the type gains or loses fails the typecheck here, and `expectShape` holds a real answer to
  the same keys
*/
type Kind =
  | 'number'
  | 'number|null'
  | 'string'
  | 'boolean'
  | 'array'
  | 'object'
  | 'object|null'
  | 'string|null'
  | 'array|null'
type Shape<T> = Readonly<Record<keyof T, Kind | `${Kind}?`>>

const kindOf = (value: unknown): string =>
  value === null ? 'null' : Array.isArray(value) ? 'array' : typeof value

const expectShape = (value: unknown, shape: Readonly<Record<string, string>>, where: string) => {
  expect(kindOf(value), where).toBe('object')
  const record = value as Record<string, unknown>
  expect(
    Object.keys(record).filter((key) => !(key in shape)),
    `${where} has keys its type doesn't name`,
  ).toEqual([])
  for (const [key, kind] of Object.entries(shape)) {
    if (kind.endsWith('?') && record[key] === undefined) continue
    expect(kind.replace('?', '').split('|'), `${where}.${key}`).toContain(kindOf(record[key]))
  }
}

const FOOTPRINT = {
  x: 'number',
  y: 'number',
  width: 'number',
  length: 'number',
} as const satisfies Shape<GameFootprint>

const WEATHER = {
  high_c: 'number',
  low_c: 'number',
  rain_mm: 'number',
  rain_measured: 'boolean',
} as const satisfies Shape<GameWeather>

const NEED = { kind: 'string', bed: 'number', low_c: 'number?' } as const satisfies Shape<GameNeed>

const YEAR = { year: 'number|null', label: 'string' } as const satisfies Shape<GameYear>

const BED = {
  id: 'string',
  label: 'string',
  footprint: 'object',
  irrigated: 'boolean',
  drip: 'boolean',
  watered_mm: 'number',
  status_word: 'string',
  planting: 'object|null',
} as const satisfies Shape<GameBed>

const PLANTING = {
  crop_id: 'string',
  label: 'string',
  sown_day: 'number',
  set_out_day: 'number',
  harvest_start_day: 'number',
  harvest_end_day: 'number',
  ready: 'boolean',
  gdd: 'number',
} as const satisfies Shape<GamePlanting>

const ROW = {
  footprint: 'object',
  front_strip: 'object',
  back_strip: 'object',
  span: 'array',
  columns: 'number',
  collector_width_m: 'number',
  pitch_m: 'number',
  tilt_deg: 'number',
  clearance_height_m: 'number',
  row_azimuth_deg: 'number',
  surface_azimuth_deg: 'number',
  transmittance: 'number',
} as const satisfies Shape<GameRow>

const BARREL = { liters: 'number', capacity_l: 'number' } as const satisfies Shape<GameBarrel>

const BED_PLAN = {
  bed_id: 'string',
  chosen: 'boolean',
  offers: 'array',
} as const satisfies Shape<GameBedPlan>

const OFFER = {
  crop_id: 'string',
  label: 'string',
  sow_day: 'number',
  score: 'number',
  recommended: 'boolean',
} as const satisfies Shape<GameOffer>

const BOUNDARY = {
  season: 'number',
  year_label: 'string',
  line: 'string',
  verdict: 'string',
  advice: 'string',
  pests: 'array',
  pest_note: 'string|null',
  harvest_kg: 'number|null',
  grain_kg: 'number|null',
  person_days: 'number|null',
  home_days: 'number|null',
  labor_minutes: 'number|null',
  kg_per_hour: 'number|null',
} as const satisfies Shape<GameBoundary>

const PEST_LOSS = {
  bed: 'number',
  crop_id: 'string',
  label: 'string',
  share: 'number',
  line: 'string',
} as const satisfies Shape<GamePestLoss>

const SEASON_CLOSE = {
  ...BOUNDARY,
  events: 'array',
  skipped: 'array',
} as const satisfies Shape<GameSeasonClose>

const DAY_REPORT = {
  season: 'number',
  day: 'number',
  date: 'string',
  weather: 'object',
  needs: 'array',
  events: 'array',
  skipped: 'array',
} as const satisfies Shape<GameDayReport>

const DAY_LINE = {
  day: 'number',
  date: 'string',
  weather: 'object',
} as const satisfies Shape<GameDayLine>

/** Each event's keys by its kind */
const EVENTS = {
  sown: { kind: 'string', bed: 'number', planting: 'string', indoors: 'boolean' },
  set_out: { kind: 'string', bed: 'number', planting: 'string' },
  watered: { kind: 'string', bed: 'number', mm: 'number' },
  ended: {
    kind: 'string',
    bed: 'number',
    planting: 'string',
    crop_id: 'string',
    outcome: 'string',
    realized: 'number',
    stars: 'number',
    kg: 'number|null',
    words: 'string|null',
    explanation: 'string',
  },
  row_moved: { kind: 'string', x_m: 'number' },
  row_resized: { kind: 'string', columns: 'number' },
  offer_chosen: { kind: 'string', bed_id: 'string', crop_id: 'string' },
  dug_up: { kind: 'string', bed_id: 'string', crop_id: 'string' },
  drip: { kind: 'string', bed: 'number', on: 'boolean' },
  bed_built: { kind: 'string', bed: 'number' },
  plan_accepted: { kind: 'string' },
  card_earned: { kind: 'string', crop_id: 'string' },
} as const satisfies { [K in GameEvent['kind']]: Shape<Extract<GameEvent, { kind: K }>> }

const SCREEN = {
  page: 'string',
  bed: 'number|null',
  choosing: 'boolean',
  new_garden: 'boolean',
  message: 'string|null',
  quiet_days: 'number',
  boundary: 'object|null',
  guide: 'object|null',
  earned: 'array',
} as const satisfies Shape<GameScreen>

const GUIDE = { first: 'number', card: 'string|null' } as const satisfies Shape<GameGuide>

const LINES = {
  top: 'string',
  beds: 'array',
  tips: 'array',
  plan: 'array',
  season: 'array|null',
  prompt: 'string',
  guide: 'string|null',
  keys: 'string',
  barrel: 'string',
  card: 'object|null',
} as const satisfies Shape<GameLines>

const VIEW = {
  season: 'number',
  day: 'number',
  date: 'string',
  year: 'object',
  between_seasons: 'boolean',
  accepted: 'boolean',
  weather: 'object',
  needs: 'array',
  beds: 'array',
  row: 'object',
  barrel: 'object',
  plot: 'object',
  plan: 'array',
  boundary: 'object|null',
  cards: 'array',
  events: 'array',
  screen: 'object',
  lines: 'object',
} as const satisfies Shape<GameView>

/**
 * A season's close held to its type's keys, `GameBoundary`'s unless another shape is named, and
 * each of the pests' shares with it
 */
const expectBoundary = (
  boundary: GameBoundary,
  where: string,
  shape: Readonly<Record<string, string>> = BOUNDARY,
) => {
  expectShape(boundary, shape, where)
  for (const [index, loss] of boundary.pests.entries()) {
    expectShape(loss, PEST_LOSS, `${where}.pests[${String(index)}]`)
  }
  expect(boundary.pest_note === null).toBe(boundary.pests.length === 0)
}

const expectEvents = (events: readonly GameEvent[], where: string) => {
  for (const [index, event] of events.entries()) {
    expect(Object.keys(EVENTS), `${where}.events[${String(index)}]`).toContain(event.kind)
    expectShape(event, EVENTS[event.kind], `${where}.events[${String(index)}]`)
  }
}

/** The whole view held to `GameView`, down to every bed, offer, need and event it carries */
const expectView = (view: GameView, where: string) => {
  expectShape(view, VIEW, where)
  expectShape(view.year, YEAR, `${where}.year`)
  expectShape(view.weather, WEATHER, `${where}.weather`)
  expectShape(view.plot, FOOTPRINT, `${where}.plot`)
  expectShape(view.row, ROW, `${where}.row`)
  for (const strip of [view.row.footprint, view.row.front_strip, view.row.back_strip]) {
    expectShape(strip, FOOTPRINT, `${where}.row`)
  }
  expect(view.row.span).toHaveLength(2)
  expectShape(view.barrel, BARREL, `${where}.barrel`)
  expect(view.barrel.liters).toBeLessThanOrEqual(view.barrel.capacity_l)
  for (const [index, bed] of view.beds.entries()) {
    expectShape(bed, BED, `${where}.beds[${String(index)}]`)
    expectShape(bed.footprint, FOOTPRINT, `${where}.beds[${String(index)}].footprint`)
    if (bed.planting !== null) {
      expectShape(bed.planting, PLANTING, `${where}.beds[${String(index)}].planting`)
    }
  }
  for (const [index, plan] of view.plan.entries()) {
    expectShape(plan, BED_PLAN, `${where}.plan[${String(index)}]`)
    for (const offer of plan.offers) expectShape(offer, OFFER, `${where}.plan[${String(index)}]`)
  }
  for (const need of view.needs) expectShape(need, NEED, `${where}.needs`)
  if (view.boundary !== null) expectBoundary(view.boundary, `${where}.boundary`)
  expectEvents(view.events, where)
  const { screen, lines } = view
  expectShape(screen, SCREEN, `${where}.screen`)
  expect(['plan', 'day']).toContain(screen.page)
  if (screen.guide !== null) expectShape(screen.guide, GUIDE, `${where}.screen.guide`)
  if (screen.boundary !== null) expectBoundary(screen.boundary, `${where}.screen.boundary`)
  expectShape(lines, LINES, `${where}.lines`)
  expect(lines.beds).toHaveLength(view.beds.length)
  expect(lines.tips).toHaveLength(view.beds.length)
  expect(lines.plan.length).toBeGreaterThanOrEqual(view.beds.length)
  if (lines.season !== null) expect(lines.season).toHaveLength(3)
  for (const line of [
    lines.top,
    lines.prompt,
    lines.keys,
    ...lines.beds,
    ...lines.tips,
    ...lines.plan,
  ]) {
    expect(line.length, `${where}.lines`).toBeGreaterThan(0)
  }
}

/**
 * The Caretaker's verb over a view, as the rules' own bot picks it: water a thirsty bed where the
 * barrel holds its water, which the legal verbs say, pick a ripe planting, else end the day
 */
const caretaker = (view: GameView): GameVerb => {
  const legal = gameLegalVerbs()
  const waterable = (bed: number): boolean =>
    legal.some((verb) => verb.kind === 'water' && verb.bed === bed)
  const need = view.needs.find(
    (each) => each.kind === 'harvest' || (each.kind === 'water' && waterable(each.bed)),
  )
  if (need?.kind === 'water') return { kind: 'water', bed: need.bed }
  if (need?.kind === 'harvest') return { kind: 'harvest', bed: need.bed }
  return { kind: 'end_day' }
}

describe('the game core', () => {
  beforeAll(async () => {
    installGameCore(rustAgroCore(await instantiate()))
  })

  afterAll(() => {
    installGameCore(null)
  })

  it('plays Amherst through its first season to the boundary', () => {
    const first = gameNew(amherst(1))
    expectView(first, 'the first morning')
    expect([first.season, first.day, first.date]).toEqual([1, 1, 'Jan 1'])
    expect(first.between_seasons).toBe(true)
    expect(first.boundary).toBeNull()
    // a new garden's barrel starts full
    expect(first.barrel).toEqual({ liters: 1000, capacity_l: 1000 })
    expect(gameView()).toEqual(first)

    // the rules' sentence, word for word, and the garden as it was
    const bare = gameApply({ kind: 'harvest', bed: 0 })
    expect(bare.outcome).toEqual({ kind: 'refused', reason: 'Bed 1 has nothing growing in it' })
    expect(bare.view).toEqual(first)
    expect(gameLegalVerbs()).toContainEqual({ kind: 'accept_plan' })

    const plot = gamePlot()
    expect(plot.beds).toHaveLength(6)
    expect(plot.arrays).toHaveLength(1)
    expect(plot.beds.map((bed) => bed.id)).toEqual(first.beds.map((bed) => bed.id))

    const accepted = gameApply({ kind: 'accept_plan' })
    expect(accepted.outcome.kind).toBe('day')
    expect(accepted.view.accepted).toBe(true)
    expect(accepted.view.events).toContainEqual({ kind: 'plan_accepted' })

    let view = accepted.view
    let growing: GameView | null = null
    let close: GameSeasonClose | null = null
    // each harvest's weight, from every planting's end the season's answers carry
    const weights: number[] = []
    for (let verbs = 0; close === null; verbs += 1) {
      expect(verbs, 'a season ends within a few hundred verbs').toBeLessThan(600)
      const { outcome, view: next } = gameApply(caretaker(view))
      view = next
      if (outcome.kind === 'season') {
        close = outcome.boundary
      } else {
        expect(outcome.kind, JSON.stringify(outcome)).toBe('day')
        if (outcome.kind === 'day') {
          expectShape(outcome.report, DAY_REPORT, 'a day report')
          expectEvents(outcome.report.events, 'a day report')
          for (const line of outcome.report.skipped) expectShape(line, DAY_LINE, 'a skipped day')
        }
        if (growing === null && view.beds.every((bed) => bed.planting !== null)) growing = view
      }
      const events =
        outcome.kind === 'season'
          ? outcome.boundary.events
          : outcome.kind === 'day'
            ? outcome.report.events
            : []
      for (const event of events) {
        if (event.kind === 'ended' && event.kg !== null) weights.push(event.kg)
      }
    }

    expect(growing, 'a morning with every bed planted').not.toBeNull()
    if (growing !== null) expectView(growing, 'a morning mid-season')
    expectView(view, 'the next season')
    expectBoundary(close, 'the season outcome', SEASON_CLOSE)
    expectEvents(close.events, 'the season outcome')
    expect([view.season, view.day, view.between_seasons]).toEqual([2, 1, true])
    expect(view.boundary).toEqual({
      season: 1,
      year_label: close.year_label,
      line: close.line,
      verdict: close.verdict,
      advice: close.advice,
      pests: close.pests,
      pest_note: close.pest_note,
      harvest_kg: close.harvest_kg,
      grain_kg: close.grain_kg,
      person_days: close.person_days,
      home_days: close.home_days,
      labor_minutes: close.labor_minutes,
      kg_per_hour: close.kg_per_hour,
    })
    expect(close.line.length).toBeGreaterThan(0)
    // what the season was worth: its harvests' weights summed, where any had one, the vegetables
    // and fruit among them as days of one person's at 400 g and the grain, seed and dried herb as their own
    // weight, the row's electricity as days of a home's, and the kilograms an hour of its work
    // brought in
    const { harvest_kg: kg, grain_kg: grain, labor_minutes: minutes } = close
    const weighed = weights.reduce((sum, each) => sum + each, 0)
    if (weights.length === 0) expect(kg).toBeNull()
    else expect(kg ?? Number.NaN).toBeCloseTo(weighed, 9)
    if (kg === null) expect(grain).toBeNull()
    const produce = kg === null ? null : grain === null ? kg : kg > grain ? kg - grain : null
    expect(close.person_days).toBe(produce === null ? null : produce / 0.4)
    expect(close.home_days ?? 0).toBeGreaterThan(0)
    const hours = (minutes ?? 0) / 60
    expect(close.kg_per_hour).toBe(kg !== null && kg > 0 && hours > 0 ? kg / hours : null)
    // the close names the year the season ran on, the one the view carried all season
    expect(close.year_label).toBe(first.year.label)
    expect(growing?.year).toEqual(first.year)

    expect(view.cards.length, 'the first season picks something').toBeGreaterThan(0)
    const card = gameCard(view.cards[0] ?? '')
    expect(card.crop_id).toBe(view.cards[0] ?? '')
    expect(card.sentence.length).toBeGreaterThan(0)
    expect(card.source_line.length).toBeGreaterThan(0)
    expect(card.figures.length).toBeGreaterThan(0)

    // a save restores the morning it was made on, after the garden has moved on
    const save = gameSave()
    gameApply({ kind: 'accept_plan' })
    expect(gameRestore(save)).toEqual({ ...view, events: [] })
  }, 60_000)

  it('answers each key with the screen over the garden and the lines it says', () => {
    const first = gameNew(amherst(1))
    expect(first.screen).toEqual({
      page: 'plan',
      bed: null,
      choosing: false,
      new_garden: false,
      message: null,
      quiet_days: 0,
      boundary: null,
      guide: null,
      earned: [],
    })
    // the rules' own characters, the degree sign among them
    expect(first.lines.top).toStartWith('Jan 1: high ')
    expect(first.lines.tips).toEqual(Array<string>(6).fill('empty'))
    expect(first.lines.top).toContain(' °C, low ')
    expect(first.lines.plan[0]).toStartWith('Bed 1: sow ')
    // bed 1's third offer is strawberry, which the plan sows only where it's chosen first
    expect(first.lines.plan[0]).toEndWith('; or strawberry Apr 1 if you choose it first')
    expect(first.lines.prompt).toStartWith('Enter accepts the plan.')
    expect(first.lines.keys).toStartWith('1 to 6 chooses a bed, P chooses its first crop')
    expect([first.lines.season, first.lines.guide, first.lines.card]).toEqual([null, null, null])

    // a digit changes only the screen, and the rules' refusal is the top line until the next key
    const chosen = gamePress('4')
    expect(chosen.outcome).toBeNull()
    expect(chosen.view.screen.bed).toBe(3)
    expect(chosen.view.lines.beds[3]).toStartWith('> Bed 4 ')
    // the bed's own digit again puts it down, and P then has no bed to list crops for
    const down = gamePress('4')
    expect(down.view.screen.bed).toBeNull()
    expect(down.view.lines.beds[3]).toStartWith('  Bed 4 ')
    expect(gamePress('P').view.lines.top).toBe('No bed is chosen. 1 to 6 chooses one')
    expect(gamePress('4').view.screen.bed).toBe(3)
    const listed = gamePress('P')
    expect(listed.view.lines.top).toStartWith('First crop for Bed 4: 1 ')
    expect(listed.view.lines.keys).toStartWith("A crop's number makes it the bed's first crop")
    gamePress('Escape')
    expect(gamePress('Right').outcome?.kind).toBe('day')
    const accepted = gamePress('Enter')
    expect(accepted.outcome?.kind).toBe('day')
    expect(accepted.view.lines.prompt).toStartWith('Enter again starts the season.')
    const day = gamePress('Enter')
    expect(day.outcome).toBeNull()
    expect(day.view.screen.page).toBe('day')
    const again = gamePress('Enter')
    expect(again.outcome).toEqual({
      kind: 'refused',
      reason: "This season's plan is already accepted",
    })
    expect(again.view.lines.top).toBe("This season's plan is already accepted")
    expect(gamePress('4').view.screen.message).toBeNull()

    // Space alone through the season to its close, which the plan page shows in three lines
    let view = day.view
    let close: GameSeasonClose | null = null
    for (let presses = 0; close === null; presses += 1) {
      expect(presses, 'a season ends within a few hundred presses').toBeLessThan(600)
      const { outcome, view: next } = gamePress('Space')
      view = next
      expect(['day', 'season'], JSON.stringify(outcome)).toContain(outcome?.kind ?? 'none')
      if (outcome?.kind === 'day') {
        expect(view.screen.quiet_days).toBe(outcome.report.skipped.length)
      }
      if (outcome?.kind === 'season') close = outcome.boundary
    }
    expectView(view, 'the next season by the keys')
    expect(view.screen.page).toBe('plan')
    expect(view.screen.boundary).toEqual(view.boundary)
    // the first line wraps the close's own line in the season's stars, then says what the season
    // and its row were worth, the minutes last, with what an hour brought in where it has a figure
    const [season, verdict, advice] = view.lines.season ?? ['', '', '']
    expect(season).toStartWith(`Season 1 (${close.year_label}): `)
    expect(season).toContain(`${close.line}.`)
    expect(season).toContain(" The row's electricity would run an average US home for ")
    expect(season).toEndWith(
      close.kg_per_hour === null ? ' in the garden this season.' : ' kg an hour.',
    )
    expect([verdict, advice]).toEqual([close.verdict, close.advice])
    const earned = close.events.flatMap((event) =>
      event.kind === 'card_earned' ? [event.crop_id] : [],
    )
    expect(view.screen.earned).toEqual(earned)
    expect(view.lines.top.includes(' joined your field guide.')).toBe(earned.length > 0)

    // G lists the cards on the top line, and 1 opens the first, which the lines carry as `card` does
    const guide = gamePress('G')
    expect(guide.view.lines.guide).toBe(guide.view.lines.top)
    const opened = gamePress('1').view
    const firstCard = view.cards[0]
    expect(opened.lines.card).toEqual(firstCard === undefined ? null : gameCard(firstCard))
    gamePress('Escape')

    // N twice on the plan page starts over on the garden `new` made, with a new screen
    expect(gamePress('N').view.lines.top).toBe('N again starts a new garden over this one')
    const started = gamePress('N')
    expect(started.outcome?.kind).toBe('day')
    expect(started.view).toEqual(first)
  }, 60_000)

  it("digs up a chosen perennial with the page's d on the next plan page", () => {
    gameNew(amherst(1))
    // bed 1's third offer is strawberry, a perennial: chosen with P and 3, it holds the bed, so
    // its line keeps the bed's annuals for the day the bed comes free
    gamePress('1')
    gamePress('P')
    const chosen = gamePress('3').view.lines.plan[0]
    expect(chosen).toStartWith('Bed 1: sow strawberry Apr 1, then ')
    expect(chosen).toEndWith(' if the bed comes free')
    // the plan accepted and the season played on Space alone, so it stands in bed 1 on the next
    // plan page
    for (const key of ['Enter', 'Enter'] as const) gamePress(key)
    let view = gameView()
    for (let presses = 0; view.season === 1; presses += 1) {
      expect(presses, 'a season ends within a few hundred presses').toBeLessThan(600)
      view = gamePress('Space').view
    }
    expect(view.beds[0]?.status_word).toBe('standing')
    expect(view.beds[0]?.planting?.crop_id).toBe('strawberry')
    // the season's close put the chosen bed down, and 1 chooses bed 1 again
    expect(view.screen.bed).toBeNull()
    view = gamePress('1').view
    expect(view.lines.keys).toContain(' D digs up its plant, ')
    expect(gameLegalVerbs()).toContainEqual({ kind: 'dig_up', bed: 0 })
    const d = keyOf({ key: 'd', code: 'KeyD', altKey: false, ctrlKey: false, metaKey: false })
    expect(d).toBe('D')
    const dug = gamePress(d ?? 'D')
    expect(dug.outcome?.kind).toBe('day')
    expect(dug.view.events).toEqual([
      { kind: 'dug_up', bed_id: 'bed-1', crop_id: view.beds[0]?.planting?.crop_id ?? '' },
    ])
    expectView(dug.view, 'the plan page after a dig-up')
    expect(dug.view.beds[0]?.status_word).toBe('empty')
    expect(dug.view.plan[0]?.offers).toHaveLength(3)
    // and the bed it leaves has nothing more to dig up
    expect(gameApply({ kind: 'dig_up', bed: 0 }).outcome).toEqual({
      kind: 'refused',
      reason: 'Bed 1 has nothing to dig up',
    })
  }, 60_000)

  it("lays drip on a chosen bed with the page's i on the plan page, which the save keeps", () => {
    const first = gameNew(amherst(1))
    expect(first.beds.every((bed) => !bed.drip)).toBe(true)
    gamePress('3')
    const i = keyOf({ key: 'i', code: 'KeyI', altKey: false, ctrlKey: false, metaKey: false })
    expect(i).toBe('I')
    const laid = gamePress(i ?? 'I')
    expect(laid.outcome?.kind).toBe('day')
    expect(laid.view.events).toEqual([{ kind: 'drip', bed: 2, on: true }])
    expectView(laid.view, 'the plan page after drip')
    expect(laid.view.beds.map((bed) => bed.drip)).toEqual([false, false, true, false, false, false])
    expect(laid.view.lines.keys).toContain(', I lays drip on it or takes it off, ')
    expect(laid.view.lines.plan[2]).toStartWith('Bed 3 on drip: sow ')
    expect(gameLegalVerbs()).toContainEqual({ kind: 'drip', bed: 2 })
    // the save keeps it, and I again takes it off
    expect(gameRestore(gameSave()).beds[2]?.drip).toBe(true)
    gamePress('3')
    expect(gamePress('I').view.beds[2]?.drip).toBe(false)
    // laid again on the bed still chosen, it stays through the season, where I is refused in the
    // rules' words
    gamePress('I')
    for (const key of ['Enter', 'Enter', 'Space', '3'] as const) gamePress(key)
    expect(gamePress('I').outcome).toEqual({
      kind: 'refused',
      reason: 'Drip goes on or comes off a bed between seasons',
    })
    expect(gameView().beds[2]?.drip).toBe(true)
  })

  it("builds a seventh bed with the page's b on the plan page, which the plot and the save keep", () => {
    const first = gameNew(amherst(1))
    expect(first.beds).toHaveLength(6)
    expect(first.lines.keys).toContain(', B builds a bed, ')
    expect(gameLegalVerbs()).toContainEqual({ kind: 'build_bed' })
    const b = keyOf({ key: 'b', code: 'KeyB', altKey: false, ctrlKey: false, metaKey: false })
    expect(b).toBe('B')
    const built = gamePress(b ?? 'B')
    expect(built.outcome?.kind).toBe('day')
    expectView(built.view, 'the plan page after a bed is built')
    expect(built.view.events).toEqual([{ kind: 'bed_built', bed: 6 }])
    expect(built.view.beds).toHaveLength(7)
    expect(built.view.beds[6]?.footprint).toEqual({ x: 8, y: 4.4, width: 3, length: 1.2 })
    expect(built.view.plan).toHaveLength(7)
    expect(built.view.plan[6]?.offers.length).toBeGreaterThan(0)
    expect(built.view.lines.keys).toStartWith('1 to 7 chooses a bed, ')
    expect(gamePlot().beds).toHaveLength(7)
    expect(gameRestore(gameSave()).beds).toHaveLength(7)
    // the row stands over the rest of the middle band, and the rules say so
    expect(gamePress('B').outcome).toEqual({
      kind: 'refused',
      reason: 'The row stands over the ground left for a bed. Move it or shorten it first',
    })
  })

  it("lengthens and shortens the row with the page's up and down arrows on the plan page", () => {
    const first = gameNew(amherst(1))
    expect(first.row.columns).toBe(6)
    expect(first.lines.keys).toContain(', the up and down arrows lengthen or shorten it, ')
    expect(gameLegalVerbs()).toContainEqual({ kind: 'resize_row', columns: 7 })
    const arrow = (key: string) =>
      keyOf({ key, code: key, altKey: false, ctrlKey: false, metaKey: false })
    expect([arrow('ArrowUp'), arrow('ArrowDown')]).toEqual(['Up', 'Down'])
    const longer = gamePress('Up')
    expect(longer.outcome?.kind).toBe('day')
    expectView(longer.view, 'the plan page after the up arrow')
    expect(longer.view.events).toEqual([{ kind: 'row_resized', columns: 7 }])
    expect(longer.view.row.columns).toBe(7)
    expect(longer.view.row.footprint.x).toBe(first.row.footprint.x)
    expect(longer.view.row.footprint.width).toBeGreaterThan(first.row.footprint.width)
    // a seventh column reaches over bed 3's ground, south of the row's east end
    const stripEnd = (view: GameView) => view.row.front_strip.x + view.row.front_strip.width
    const bed3 = first.beds[2]?.footprint.x ?? 0
    expect(stripEnd(first)).toBeLessThanOrEqual(bed3)
    expect(stripEnd(longer.view)).toBeGreaterThan(bed3)
    expect(gamePlot().arrays[0]?.geometry.modulesPerRow).toBe(7)
    expect(gameRestore(gameSave()).row.columns).toBe(7)
    expect(gamePress('Down').view.row.columns).toBe(6)
    for (const _ of [5, 4, 3, 2]) gamePress('Down')
    expect(gamePress('Down').outcome).toEqual({
      kind: 'refused',
      reason: 'The row is 2 module columns at its shortest',
    })
  })

  it("refuses what can't run, with the Rust's own words", () => {
    expect(() => gameCard('no-such-crop')).toThrow(
      "the game core refused card: no-such-crop isn't in the catalog",
    )
    expect(() => gameRestore('not a garden')).toThrow(
      "the game core refused restore: the save didn't read as a garden",
    )
    // a key goes by the name on it, so a letter in lowercase is no key
    expect(() => gamePress('p' as GameKey)).toThrow('refused press: press: unknown key `p`')
  })
})
