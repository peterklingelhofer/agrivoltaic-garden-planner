/**
 * The Rutgers RAREC 2024 Solanaceae trial (Mata et al. 2026, `mata2026-rutgers-solanaceous`) baked
 * by the planner: the light each of the trial's beds received from transplanting to the last
 * harvest, under the trackers and in the open
 *
 *   bun scripts/rarec-2024.mjs --law=st --limit=50
 *   bun scripts/rarec-2024.mjs --law=st,st-nobt --limit=50,55
 *   bun scripts/rarec-2024.mjs --law=fixed --gcr=0.202
 *   bun scripts/rarec-2024.mjs --law=st,ct --limit=60
 *
 * One run bakes every ground cover ratio given (both of the trial's by default) under every law and
 * limit given, and writes `beds.csv`, `tables.md` and `summary.json` to `<out>/runs/<tag>/`. Each
 * run also reports the year's electricity: the planner's own PV chain, `pvEnergyReport` called as
 * the editor's `runEnergy` calls it (`src/state/store.ts`), over every hour of the measured year
 * with the window ignored, on the plot's own ground cover. It's a console line, a table in
 * `tables.md` and the run's `energy` in `summary.json`
 *
 * The control laws:
 *
 *   fixed     the panels held level at the pivot height, a sanity row
 *   st        sun-following with backtracking, Valle et al. 2017's "solar tracking" (ST), turned
 *             no further than --limit degrees either way. Their trackers stopped at 50 degrees, and
 *             the planner's own default stop is 55
 *   st-nobt   the same without backtracking
 *   ct        Valle et al. 2017's "controlled tracking" (CT), which the planner calls "Single axis,
 *             crop-favoring hours": edge-on to the sun, the panels parallel to its rays, outside
 *             the hours --hours gives, 11 to 15 by default, and following the sun with backtracking
 *             between them. The stop binds the edge-on pose too: with the sun within 90 degrees
 *             minus the stop of overhead, measured across the rows, the panels hold the stop on the
 *             side away from the sun
 *
 * --hours=11-15 gives the ct law's two solar hours, written from-until. The panels follow the sun
 * from the first until the second and stand edge-on outside them. Solar time puts the sun's highest
 * point at 12, so the default is Valle et al.'s 11 a.m. to 3 p.m., the planner's "Before 11 and
 * after 3". `10-24` is the planner's "Mornings until 10" and `12-12` its "All day", an empty
 * window that leaves the panels edge-on all day. A first hour after the second makes the same empty
 * window. Each hour runs from 0 to 24 and may be a fraction (`12.2-12.3`). The other laws ignore
 * --hours
 *
 * The geometry, every default with its source:
 *
 *   --gcr=0.202,0.404   single and double portrait modules, from the Rutgers program's page of
 *                       2025-07-02 (cached in local-docs/scratchpad/2026-10-23-rarec-2024/)
 *   --pitch=10.36       the row spacing in meters, Both et al. 2025 (`both2025-nj-lessons`), the
 *                       Figure 2 caption: "Row spacing: 10.36 m (34 feet)". Mata et al. round it to
 *                       10 m. The collector width is the ground cover ratio times the pitch, so
 *                       2.09 and 4.19 m here, one and two of the 2.09 m modules Both et al. name
 *   --pivot=2.44        the axis height in meters, Mata et al.: "a pivot height of 2.44m (8 ft)"
 *   --rows=3            Mata et al.: "Each whole-plot experimental unit contained three rows"
 *   --modules=21        modules along each row, Both et al.: "Each North-South-oriented row has
 *                       either 21 or 42 bifacial panels", each 1.04 m wide (--module-width) and
 *                       2.09 m long (--module-height), so each row is 21.84 m long
 *   --beds-ft=6.75,12.25,17.25,22.25,27.25
 *                       the bed centers in feet east and west of the central row, Mata et al.
 *                       Figure 1. At a 34 ft pitch the farthest bed is 6.75 ft from the next row,
 *                       as the nearest is from the central one
 *   --bed-length=17     meters, Mata et al.: "five 17 m-long raised plastic mulch beds"
 *   --bed-width=0.5     meters, an assumption: the strip along the single plant row the light is
 *                       averaged over. The paper gives the beds' centers and not their width
 *   --height=0          meters above the ground the light is read at. 0 is the ground, and a crop's
 *                       leaves stand higher (Decision Record 33)
 *   --start=2024-06-10 --end=2024-10-18
 *                       transplanting ("June 10 and 11, 2024") to the last harvest ("October
 *                       18"), both days counted
 *   --lat=39.495 --lon=-75.217
 *                       Upper Deerfield Township, New Jersey, the township RAREC is in, at the
 *                       point its Wikipedia entry gives. RAREC's own point is in no cached source,
 *                       and the township's is a few kilometers from it, which moves the sun by
 *                       hundredths of a degree
 *
 * The bake: `resolveSite` looks the place up, the measured year it returns for the window's year is
 * cut to the window (every hour outside it zeroed, so the bake's months hold the window's light and
 * nothing else), and `runSimulation` bakes it on the CPU reference backend at --cell=0.1 m,
 * --sky=reinhart-mf4 and --substeps=4: the app's own sky and sub-steps, at a finer cell than its
 * 0.12 m. The open-field control is the bake's open-sky reference, the same ground with no panels.
 * Beside each bed's light goes the planner's own reading of it: the season's relative shade ratio
 * and the fruity-vegetables curve (Laub et al. 2022, the curve the three crops read) at that
 * shade through the `laubCurve` and `laubRelativeYield` that
 * `src/recommend/shade-validation.test.ts` drives. The beds were irrigated, so the planner's gate
 * holds the curve at 100% at most (`crates/agv-agro/src/shade_response.rs`)
 *
 * The weather: only Open-Meteo, NASA POWER and SoilGrids are reached, as in
 * `scripts/write-place.mjs`, because PVGIS and NSRDB answer a typical year with no measured year
 * behind it. Every request ends at 60 seconds, its body included, and every good answer is kept in
 * `<out>/cache/`, so a rerun asks again only what never answered. `--no-cache` asks everything again
 *
 * --out=local-docs/scratchpad/2026-10-31-rarec is where `runs/` and `cache/` go, --tag names the
 * run's folder (the laws and limits by default, then `hours-<from>-<until>` when --hours is given
 * with the ct law), and --label is the place's name in the tables
 *
 * --shift-minutes=0 moves every hour of the weather that many minutes before the bake. The default
 * bakes each hour at the moment its values stand for: the planner reads Open-Meteo's values, which
 * are means over the hour before the label, at the middle of that hour, with the four sub-steps
 * spread around it (`irradianceOffsetMs`, Decision Record 2.5a). A shift moves that moment as well.
 * The year's electricity reads the weather as measured, with no shift
 *
 * The cores are read from `public/agv-sim.wasm` and `public/agv-agro.wasm`, the files the page
 * fetches, so they have to be built
 */
import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, relative, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'
// bun, because the app's modules import without file extensions, which plain Node can't resolve
import { laubCurve } from '../src/data/crops.ts'
import { UPSTREAM_LABEL, upstreamOrigin, WORKER_PROXY_BASE } from '../src/data/http.ts'
import { resolveSite, siteForYear } from '../src/data/site.ts'
import { loadStaticTables } from '../src/data/static-tables.ts'
import { laubCentralRelativeYield, laubRelativeYield } from '../src/recommend/yield.ts'
import { installAgroCore, installPhysicsCore } from '../src/sim/core.ts'
import { FINAL_OPTIONS, runSimulation } from '../src/sim/pipeline.ts'
import { chainOptionsFor } from '../src/sim/pv/chain.ts'
import { pvEnergyReport } from '../src/sim/pv/report.ts'
import { rustInstallStatic } from '../src/sim/rust-agro.ts'
import { rustAgroCore, rustCore } from '../src/sim/rust-core.ts'
import { molPerM2FromWhPerM2 } from '../src/sim/units.ts'
import { DEFAULT_MODULE, makeArray, makeBed, makePlot } from '../src/state/defaults.ts'
import { withDerived } from '../src/state/derive.ts'
import { polygonOf, rectangleRing, vec2 } from '../src/state/geom.ts'
import { degrees, meters, wattsPeak } from '../src/types/units.ts'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const PUBLIC = join(ROOT, 'public')
const SCRIPT = relative(ROOT, fileURLToPath(import.meta.url))
const FT_TO_M = 0.3048
const HOUR_MS = 3_600_000
const DAY_MS = 86_400_000
const REQUEST_CAP_MS = 60_000
const REACHED = new Set(['open-meteo', 'nasa-power', 'soilgrids'])
const UPSTREAMS = Object.keys(UPSTREAM_LABEL)
// the raster divides a month's light by these, February without its 29th, as `src/sim/raster.ts` does
const DAYS_PER_MONTH = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
const MONTH = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']

const DEFAULTS = {
  law: 'st',
  limit: '50',
  hours: '11-15',
  gcr: '0.202,0.404',
  pitch: '10.36',
  pivot: '2.44',
  rows: '3',
  modules: '21',
  'module-width': '1.04',
  'module-height': '2.09',
  'beds-ft': '6.75,12.25,17.25,22.25,27.25',
  'bed-length': '17',
  'bed-width': '0.5',
  height: '0',
  start: '2024-06-10',
  end: '2024-10-18',
  lat: '39.495',
  lon: '-75.217',
  label: 'RAREC, Upper Deerfield Township, New Jersey',
  cell: '0.1',
  sky: 'reinhart-mf4',
  substeps: '4',
  'shift-minutes': '0',
  out: 'local-docs/scratchpad/2026-10-31-rarec',
  tag: '',
}

/* ------------------------------------ the arguments ------------------------------------ */

const usage = (problem) => {
  console.error(problem)
  console.error(
    `usage: bun ${SCRIPT} --law=fixed|st|st-nobt|ct[,...] [--limit=50[,55]] [--hours=11-15] [--gcr=0.202,0.404] [--tag=name] [--no-cache]`,
  )
  console.error(`the geometry's arguments and their sources are in the header of ${SCRIPT}`)
  process.exit(2)
}

const given = new Map()
let useCache = true
for (const entry of process.argv.slice(2)) {
  if (entry === '--no-cache') {
    useCache = false
    continue
  }
  const match = /^--([a-z-]+)=(.*)$/.exec(entry)
  if (match === null || !Object.hasOwn(DEFAULTS, match[1])) {
    usage(`not an argument this script takes: ${entry}`)
  }
  given.set(match[1], match[2])
}
const arg = (name) => given.get(name) ?? DEFAULTS[name]
const list = (name) =>
  arg(name)
    .split(',')
    .map((part) => part.trim())
    .filter((part) => part !== '')
const number = (name, text = arg(name)) => {
  const value = Number(text)
  if (text.trim() === '' || !Number.isFinite(value))
    usage(`--${name} wants a number, not "${text}"`)
  return value
}
const positive = (name) => {
  const value = number(name)
  if (value <= 0) usage(`--${name} has to be more than 0`)
  return value
}

const LAWS = ['fixed', 'st', 'st-nobt', 'ct']
const laws = list('law')
if (laws.length === 0) usage('--law names no law')
for (const law of laws) {
  if (!LAWS.includes(law)) usage(`--law=${law} isn't a law here: the laws are ${LAWS.join(', ')}`)
}
const limits = list('limit').map((text) => number('limit', text))
for (const limit of limits) {
  if (limit <= 0 || limit > 90)
    usage(`--limit=${limit}: a rotation limit is more than 0 and at most 90 degrees`)
}
// the ct law's two solar hours, written from-until. Each part has to be a number, and Number('')
// would read an empty one as 0
const trackHours = arg('hours')
  .split('-')
  .map((text) => (text.trim() === '' ? Number.NaN : Number(text)))
if (trackHours.length !== 2 || !trackHours.every((hour) => hour >= 0 && hour <= 24))
  usage(`--hours=${arg('hours')}: two solar hours from 0 to 24, written from-until, like 11-15`)
const [TRACK_FROM_HOUR, TRACK_UNTIL_HOUR] = trackHours
const gcrs = list('gcr').map((text) => number('gcr', text))
for (const gcr of gcrs)
  if (gcr <= 0 || gcr >= 1) usage(`--gcr=${gcr}: a ground cover ratio is between 0 and 1`)

const PITCH_M = positive('pitch')
const PIVOT_M = positive('pivot')
const ROWS = positive('rows')
const MODULES = positive('modules')
const MODULE_WIDTH_M = positive('module-width')
const MODULE_HEIGHT_M = positive('module-height')
const BEDS_FT = list('beds-ft').map((text) => number('beds-ft', text))
const BED_LENGTH_M = positive('bed-length')
const BED_WIDTH_M = positive('bed-width')
const HEIGHT_M = number('height')
const LAT = number('lat')
const LON = number('lon')
const CELL_M = positive('cell')
const SKY = arg('sky')
const SUBSTEPS = positive('substeps')
const SHIFT_MS = number('shift-minutes') * 60_000
if (!Number.isInteger(ROWS) || ROWS % 2 !== 1)
  usage('--rows has to be odd, so there is a central row')
if (!Number.isInteger(MODULES)) usage('--modules has to be a whole number')
if (HEIGHT_M < 0) usage('--height is 0 for the ground, or more')
if (!['tregenza-mf1', 'reinhart-mf2', 'reinhart-mf4'].includes(SKY))
  usage('--sky is tregenza-mf1, reinhart-mf2 or reinhart-mf4')
if (BEDS_FT.some((feet) => feet <= 0))
  usage('--beds-ft are distances from the central row, each more than 0')

const dateOf = (name) => {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(arg(name))
  if (match === null) usage(`--${name} wants a date as YYYY-MM-DD, not "${arg(name)}"`)
  return Date.UTC(Number(match[1]), Number(match[2]) - 1, Number(match[3]))
}
// the window on the site's standard clock. The end day counts, so the window closes at its midnight
const START_MS = dateOf('start')
const END_MS = dateOf('end') + DAY_MS
const YEAR = new Date(START_MS).getUTCFullYear()
if (END_MS <= START_MS || new Date(END_MS - DAY_MS).getUTCFullYear() !== YEAR) {
  usage('--start and --end have to be in order and inside one calendar year')
}

const runs = gcrs.flatMap((gcr) =>
  laws.flatMap((law) =>
    law === 'fixed' ? [{ gcr, law, limit: null }] : limits.map((limit) => ({ gcr, law, limit })),
  ),
)
const trackerLaws = laws.filter((law) => law !== 'fixed')
// the hours go in the folder's name when they're given, so two runs of the ct law at different
// hours don't write to one folder
const TAG =
  arg('tag') ||
  [
    ...laws,
    ...(trackerLaws.length > 0 ? [limits.join('+')] : []),
    ...(laws.includes('ct') && given.has('hours')
      ? [`hours-${TRACK_FROM_HOUR}-${TRACK_UNTIL_HOUR}`]
      : []),
    ...(HEIGHT_M > 0 ? [`height-${HEIGHT_M}`] : []),
  ]
    .join('-')
    .replaceAll('+', '-')
if (!/^[a-z0-9]+(?:[.-][a-z0-9]+)*$/.test(TAG))
  usage(`--tag=${TAG}: lowercase letters, digits, dots and hyphens`)
const OUT = resolve(ROOT, arg('out'))
const RUN_DIR = join(OUT, 'runs', TAG)
const CACHE_DIR = join(OUT, 'cache')

// st and ct follow the sun with backtracking on, st-nobt with it off
const backtracks = (law) => law === 'st' || law === 'ct'
const lawText = (run) => {
  if (run.law === 'fixed') return 'fixed, held level'
  const stop = `${run.law}, a ${run.limit} degree stop`
  const backtracking = `backtracking ${backtracks(run.law) ? 'on' : 'off'}`
  if (run.law !== 'ct') return `${stop}, ${backtracking}`
  // a first hour at or past the second leaves no window to track in, so the panels stay edge-on
  return TRACK_FROM_HOUR >= TRACK_UNTIL_HOUR
    ? `${stop}, edge-on all day`
    : `${stop}, edge-on outside ${TRACK_FROM_HOUR} to ${TRACK_UNTIL_HOUR} solar time, ${backtracking}`
}
const runKey = (run) => `${run.gcr}-${run.law}${run.limit === null ? '' : `-${run.limit}`}`

/* ------------------------------------- the network ------------------------------------- */

const started = performance.now()
const since = (from) => Math.round(performance.now() - from)
/** Every request the run made, what it asked, how it ended and how long it took */
const requests = []

/** Where a request goes from the shell, and the upstream it's for, or null for an unknown URL */
const routeOf = (url) => {
  if (url.startsWith(`${WORKER_PROXY_BASE}/`)) {
    const rest = url.slice(WORKER_PROXY_BASE.length + 1)
    const upstream = UPSTREAMS.find((id) => rest.startsWith(`${id}/`))
    return upstream === undefined
      ? null
      : { upstream, url: `${upstreamOrigin(upstream)}${rest.slice(upstream.length)}` }
  }
  const upstream = UPSTREAMS.find((id) => url.startsWith(`${upstreamOrigin(id)}/`))
  return upstream === undefined ? null : { upstream, url }
}

const cacheIndexPath = join(CACHE_DIR, 'index.json')
const cacheIndex = (() => {
  try {
    return JSON.parse(readFileSync(cacheIndexPath, 'utf8'))
  } catch {
    return {}
  }
})()
const cacheKeyOf = (url) => createHash('sha256').update(url).digest('hex').slice(0, 32)

const platformFetch = globalThis.fetch
globalThis.fetch = async (input, init = {}) => {
  const asked = String(input instanceof Request ? input.url : input)
  // a path on the page's own origin is a file in public/, as the dev server serves it: the grids
  // and tables under /data/ and the two cores
  if (asked.startsWith('/') && !asked.startsWith(`${WORKER_PROXY_BASE}/`)) {
    const file = resolve(PUBLIC, `.${asked.split('?')[0]}`)
    if (!file.startsWith(`${PUBLIC}${sep}`)) return new Response(null, { status: 404 })
    try {
      return new Response(readFileSync(file))
    } catch {
      return new Response(null, { status: 404 })
    }
  }
  const route = routeOf(asked)
  const entry = {
    upstream: route?.upstream ?? 'unknown',
    url: route?.url ?? asked,
    startedAt: performance.now(),
  }
  requests.push(entry)
  if (route === null || !REACHED.has(route.upstream)) {
    entry.error = `refused, ${SCRIPT} reaches only ${[...REACHED].join(', ')}`
    throw new Error(entry.error)
  }
  const key = cacheKeyOf(route.url)
  if (useCache && cacheIndex[key] !== undefined) {
    try {
      const kept = readFileSync(join(CACHE_DIR, `${key}.bin`))
      Object.assign(entry, {
        status: 200,
        bytes: kept.byteLength,
        cachedFrom: cacheIndex[key].fetchedUtc,
        totalMs: since(entry.startedAt),
      })
      return new Response(kept, { status: 200 })
    } catch {
      // indexed and gone: asked again below
    }
  }
  // the planner's own deadline still bounds the wait for the headers, and this one the whole read
  const cap = AbortSignal.timeout(REQUEST_CAP_MS)
  try {
    const response = await platformFetch(route.url, {
      ...init,
      signal: init.signal ? AbortSignal.any([init.signal, cap]) : cap,
    })
    entry.status = response.status
    const body = Buffer.from(await response.arrayBuffer())
    Object.assign(entry, { bytes: body.byteLength, totalMs: since(entry.startedAt) })
    if (response.ok) {
      mkdirSync(CACHE_DIR, { recursive: true })
      writeFileSync(join(CACHE_DIR, `${key}.bin`), body)
      cacheIndex[key] = {
        upstream: route.upstream,
        url: route.url,
        bytes: body.byteLength,
        fetchedUtc: new Date().toISOString(),
      }
      writeFileSync(cacheIndexPath, `${JSON.stringify(cacheIndex, null, 1)}\n`)
    }
    // the body is already decoded, so the length and encoding headers, which describe the bytes on
    // the wire, go
    const headers = new Headers(response.headers)
    headers.delete('content-encoding')
    headers.delete('content-length')
    return new Response(body, { status: response.status, statusText: response.statusText, headers })
  } catch (error) {
    entry.error = String(error?.message ?? error)
    throw error
  }
}

const seconds = (ms) => (ms === undefined ? 'never' : `${(ms / 1000).toFixed(1)} s`)
const requestLines = () =>
  requests.map((entry) => {
    const { pathname, searchParams } = new URL(entry.url, 'file:///')
    const span = [
      ['start_date', 'end_date'],
      ['start', 'end'],
    ].find(([from]) => searchParams.has(from))
    const what = [
      pathname,
      ...['hourly', 'daily'].filter((cadence) => searchParams.has(cadence)),
      ...(span === undefined
        ? []
        : [`${searchParams.get(span[0])} to ${searchParams.get(span[1])}`]),
    ].join(' ')
    const outcome = [
      entry.status === undefined ? null : String(entry.status),
      entry.bytes === undefined ? null : `${String(entry.bytes)} bytes`,
      entry.cachedFrom === undefined
        ? `done ${seconds(entry.totalMs)}`
        : `kept from ${entry.cachedFrom}`,
      entry.error,
    ]
      .filter(Boolean)
      .join(', ')
    return `${entry.upstream} ${what}: ${outcome}`
  })

/* -------------------------------------- the place -------------------------------------- */

const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex')
const coreBytes = (file) => {
  try {
    return readFileSync(join(PUBLIC, file))
  } catch {
    console.error(`public/${file} is missing: the cores have to be built (bun run rust:wasm)`)
    return process.exit(1)
  }
}
const cores = {
  'agv-sim.wasm': coreBytes('agv-sim.wasm'),
  'agv-agro.wasm': coreBytes('agv-agro.wasm'),
}
const instantiate = async (bytes) => WebAssembly.instantiate(await WebAssembly.compile(bytes), {})
installPhysicsCore(rustCore(await instantiate(cores['agv-sim.wasm'])))
installAgroCore(rustAgroCore(await instantiate(cores['agv-agro.wasm'])))
rustInstallStatic(await loadStaticTables())

console.log(`resolving ${arg('label')} at ${LAT}, ${LON}`)
let resolved
try {
  // no signal of its own: every request carries its cap, and a signal that ended would make
  // `fetchWeather` give up where it otherwise falls through to the next source
  resolved = await resolveSite({ latitudeDeg: LAT, longitudeDeg: LON }, arg('label'), null)
} catch (error) {
  for (const line of requestLines()) console.log(`  ${line}`)
  console.error(`the lookup failed, so nothing was baked: ${String(error?.message ?? error)}`)
  process.exit(1)
}
for (const line of requestLines()) console.log(`  ${line}`)
const measured = resolved.years.find((entry) => entry.year === YEAR)
if (measured === undefined) {
  const held = resolved.years.map((entry) => entry.year)
  console.error(
    `${resolved.weather.source} answered no measured ${YEAR}: its record holds ${held.length === 0 ? 'a typical year only' : held.join(', ')}, so nothing was baked`,
  )
  process.exit(1)
}
const site = siteForYear(resolved.site, measured)

/**
 * The year cut to the window: every hour outside it zeroed, all three components, so the closure
 * test leaves it at zero and no sun direction or sky patch takes a weight from it. The window is
 * read on the site's standard clock, so it turns at 1 a.m. daylight time, in the dark. The hours
 * are chosen by their labels and moved by --shift-minutes after
 */
const windowOf = (weather) => {
  const offsetMs = weather.utcOffsetHours * HOUR_MS
  const ghi = new Float32Array(weather.ghiWM2.length)
  const dni = new Float32Array(weather.dniWM2.length)
  const dhi = new Float32Array(weather.dhiWM2.length)
  const daysByMonth = new Array(12).fill(0)
  const seen = new Set()
  let ghiWh = 0
  let hours = 0
  for (let hour = 0; hour < weather.utcMillis.length; hour += 1) {
    const local = weather.utcMillis[hour] + offsetMs
    if (local < START_MS || local >= END_MS) continue
    ghi[hour] = weather.ghiWM2[hour]
    dni[hour] = weather.dniWM2[hour]
    dhi[hour] = weather.dhiWM2[hour]
    ghiWh += weather.ghiWM2[hour]
    hours += 1
    const day = Math.floor(local / DAY_MS)
    if (!seen.has(day)) {
      seen.add(day)
      daysByMonth[new Date(day * DAY_MS).getUTCMonth()] += 1
    }
  }
  const shifted = SHIFT_MS === 0 ? '' : `, every hour moved ${arg('shift-minutes')} min`
  return {
    weather: {
      ...weather,
      startUtcMillis: weather.startUtcMillis + SHIFT_MS,
      utcMillis: weather.utcMillis.map((millis) => millis + SHIFT_MS),
      ghiWM2: ghi,
      dniWM2: dni,
      dhiWM2: dhi,
      provenance: {
        ...weather.provenance,
        datasetLabel: `${weather.provenance.datasetLabel}, ${arg('start')} to ${arg('end')} only${shifted}`,
      },
    },
    days: seen.size,
    hours,
    daysByMonth,
    ghiWh,
  }
}
const cut = windowOf(measured.weather)
const expectedDays = Math.round((END_MS - START_MS) / DAY_MS)
if (cut.days !== expectedDays) {
  console.warn(`the ${YEAR} record covers ${cut.days} of the window's ${expectedDays} days`)
}
const WINDOW_MONTHS = cut.daysByMonth.flatMap((days, month) => (days > 0 ? [month] : []))
const monthLabel = (month) => {
  const days = cut.daysByMonth[month]
  if (days === DAYS_PER_MONTH[month]) return MONTH[month]
  const first = month === new Date(START_MS).getUTCMonth() ? new Date(START_MS).getUTCDate() : 1
  return `${MONTH[month]} ${first}-${first + days - 1}`
}

/* -------------------------------------- the design ------------------------------------- */

const ROW_OFFSETS_M = Array.from({ length: ROWS }, (_, k) => (k - (ROWS - 1) / 2) * PITCH_M)
const SIDES = [
  { name: 'West', sign: -1 },
  { name: 'East', sign: 1 },
]
const placements = SIDES.flatMap((side) =>
  BEDS_FT.map((feet) => {
    const xM = side.sign * feet * FT_TO_M
    return {
      side: side.name,
      feet,
      xM,
      nearestRowM: Math.min(...ROW_OFFSETS_M.map((rowX) => Math.abs(xM - rowX))),
    }
  }),
)
// the beds run north-south along the rows, centered on the rows' midpoint
const beds = placements.map((placement, index) =>
  makeBed(index + 1, {
    label: `${placement.side} ${placement.feet} ft`,
    footprint: polygonOf(rectangleRing(vec2(placement.xM, 0), BED_WIDTH_M, BED_LENGTH_M)),
  }),
)

const trackerFor = (run) =>
  run.law === 'fixed'
    ? { mode: 'fixed', tiltDeg: degrees(0), surfaceAzimuthDeg: degrees(90) }
    : {
        mode: run.law === 'ct' ? 'single-axis-crop-favoring' : 'single-axis-horizontal-ns',
        axisTiltDeg: degrees(0),
        // the axis pointed south, as pvlib points a north-south axis and as the Rucker
        // comparison's tracker was built, for st and ct alike
        axisAzimuthDeg: degrees(180),
        maxRotationDeg: degrees(run.limit),
        backtracking: backtracks(run.law),
        ...(run.law === 'ct'
          ? { trackFromSolarHour: TRACK_FROM_HOUR, trackUntilSolarHour: TRACK_UNTIL_HOUR }
          : {}),
      }

const arrayFor = (run) => {
  const array = withDerived({
    ...makeArray(1),
    label: `RAREC 2024, ground cover ratio ${run.gcr}`,
    geometry: {
      collectorWidthM: meters(run.gcr * PITCH_M),
      pitchM: meters(PITCH_M),
      rowLengthM: meters(MODULES * MODULE_WIDTH_M),
      rowCount: ROWS,
      modulesPerRow: MODULES,
      clearanceHeightM: meters(PIVOT_M),
      // the rows run north-south and step east one pitch at a time, the central one on x = 0
      rowAzimuthDeg: degrees(0),
      originM: vec2(0, 0),
    },
    tracker: trackerFor(run),
    module: {
      ...DEFAULT_MODULE,
      widthM: meters(MODULE_WIDTH_M),
      heightM: meters(MODULE_HEIGHT_M),
      nameplateWp: wattsPeak(450),
    },
  })
  // `withDerived` raises an axis or a pitch the planner can't build, and a raised one isn't the trial's
  if (array.geometry.clearanceHeightM !== PIVOT_M || array.geometry.pitchM !== PITCH_M) {
    console.error(
      `the planner settles ground cover ratio ${run.gcr} at a ${array.geometry.clearanceHeightM} m axis and a ${array.geometry.pitchM} m pitch, which isn't the trial's geometry`,
    )
    process.exit(1)
  }
  return array
}

const plotFor = (array) => ({
  ...makePlot(),
  label: 'RAREC 2024, one whole plot',
  // a token outline, so the ground baked is the rows and the beds and the bake's margin around them
  boundary: polygonOf(rectangleRing(vec2(0, 0), 1, 1)),
  beds,
  arrays: [array],
  obstructions: [],
})

/* --------------------------------------- the bake -------------------------------------- */

const options = {
  ...FINAL_OPTIONS,
  windows: [],
  cropPlanesM: HEIGHT_M > 0 ? [meters(HEIGHT_M)] : [],
  backend: 'cpu-reference',
  subdivision: SKY,
  substepsPerHour: SUBSTEPS,
  targetCellSizeM: meters(CELL_M),
}

console.log(
  `weather: ${measured.weather.provenance.datasetLabel} (source ${measured.weather.source}), ${cut.days} days and ${cut.hours} hours from ${arg('start')} to ${arg('end')}`,
)
// the curve the trial's three crops read, as not water-limited, since the beds were drip irrigated
// "as needed". The planner's gate then holds it at 100% at most
const CURVE = laubCurve('fruity-vegetables')
const curveAt = (rsr) => {
  const band = laubRelativeYield(CURVE, rsr, false).interval
  return {
    central: laubCentralRelativeYield(CURVE, rsr, false),
    lower: band.lower,
    upper: band.upper,
  }
}
const total = (monthly) =>
  WINDOW_MONTHS.reduce((sum, month) => sum + monthly[month] * DAYS_PER_MONTH[month], 0)
const overWindowDays = (monthly, month) =>
  (monthly[month] * DAYS_PER_MONTH[month]) / cut.daysByMonth[month]
const grouped = (value) => Math.round(value).toLocaleString('en-US')

const baked = []
for (const run of runs) {
  const array = arrayFor(run)
  // the one plot the bake and the year's electricity both read
  const plot = plotFor(array)
  const bakeStarted = performance.now()
  const result = await runSimulation(site, plot, cut.weather, options, () => {})
  const bakeSeconds = since(bakeStarted) / 1000
  const { grid, quality } = result.raster
  console.log(
    `${runKey(run)}: ${bakeSeconds.toFixed(1)} s, ${quality.sunDirectionCount} sun directions, ${grid.cols} x ${grid.rows} cells at ${grid.cellSizeM} m`,
  )
  // the year's electricity as `runEnergy` in `src/state/store.ts` computes it: every hour of the
  // measured year, so the window is ignored, and the plot's own ground cover passed explicitly
  const {
    annualAcKwh,
    nameplateDcKw,
    specificYieldKwhPerKwp,
    rowShadingLossFraction,
    bifacialGainFraction,
  } = pvEnergyReport(
    site,
    [array],
    measured.weather,
    chainOptionsFor(site, measured.weather, plot.groundCover),
  )
  console.log(
    `${runKey(run)}: ${grouped(annualAcKwh)} kWh AC over ${YEAR}, ${grouped(specificYieldKwhPerKwp)} kWh per kW DC`,
  )
  const bedRows = placements.map((placement, index) => {
    const light = result.bedLight[index]
    if (light === undefined || light.bedId !== beds[index].id)
      throw new Error(`no light for ${beds[index].label}`)
    // the bake adds planes of its own at the low edges of the rows
    const read = HEIGHT_M > 0 ? light.atHeights.find((at) => at.heightM === HEIGHT_M) : light
    const under = read.monthlyMeanDliMolM2Day
    const open = light.monthlyOpenSkyDliMolM2Day
    const seasonMol = total(under)
    const openSeasonMol = total(open)
    const rsr = Math.min(1, Math.max(0, 1 - seasonMol / openSeasonMol))
    return {
      ...placement,
      cells: light.cellCount,
      seasonMol,
      openSeasonMol,
      percentOfOpen: (100 * seasonMol) / openSeasonMol,
      rsr,
      curve: curveAt(rsr),
      meanDli: seasonMol / cut.days,
      monthly: WINDOW_MONTHS.map((month) => ({
        month,
        dli: overWindowDays(under, month),
        openDli: overWindowDays(open, month),
      })),
    }
  })
  baked.push({
    run,
    collectorWidthM: array.geometry.collectorWidthM,
    groundCoverRatio: array.derived.groundCoverRatio,
    seconds: bakeSeconds,
    sunDirections: quality.sunDirectionCount,
    grid: `${grid.cols} x ${grid.rows} at ${grid.cellSizeM} m`,
    physics: result.physics,
    energy: {
      annualAcKwh,
      nameplateDcKw,
      specificYieldKwhPerKwp,
      rowShadingLossFraction,
      bifacialGainFraction,
    },
    beds: bedRows,
  })
}

/* -------------------------------------- the write -------------------------------------- */

const fixed = (value, digits) => value.toFixed(digits)
const meanOf = (values) => values.reduce((sum, value) => sum + value, 0) / values.length
const openSeason = meanOf(baked.flatMap((entry) => entry.beds.map((bed) => bed.openSeasonMol)))
const openFromWeather = molPerM2FromWhPerM2(cut.ghiWh, options.parFraction)
const openMonthly = WINDOW_MONTHS.map((month) =>
  meanOf(
    baked.flatMap((entry) =>
      entry.beds.map((bed) => bed.monthly.find((m) => m.month === month).openDli),
    ),
  ),
)

const csvHeader = [
  'gcr',
  'collector_m',
  'law',
  'limit_deg',
  'backtracking',
  'side',
  'distance_ft',
  'distance_m',
  'nearest_row_m',
  'cells',
  'season_mol_m2',
  'open_season_mol_m2',
  'percent_of_open',
  'mean_dli_mol_m2_day',
  'rsr_percent',
  'curve_central_percent',
  'curve_low_percent',
  'curve_high_percent',
  ...WINDOW_MONTHS.flatMap((month) => [
    `${MONTH[month].toLowerCase()}_dli`,
    `${MONTH[month].toLowerCase()}_open_dli`,
  ]),
]
const csvRows = baked.flatMap((entry) =>
  entry.beds.map((bed) =>
    [
      entry.run.gcr,
      fixed(entry.collectorWidthM, 3),
      entry.run.law,
      entry.run.limit ?? '',
      entry.run.law === 'fixed' ? '' : backtracks(entry.run.law) ? 'yes' : 'no',
      bed.side,
      bed.feet,
      fixed(bed.xM, 3),
      fixed(bed.nearestRowM, 3),
      bed.cells,
      fixed(bed.seasonMol, 1),
      fixed(bed.openSeasonMol, 1),
      fixed(bed.percentOfOpen, 2),
      fixed(bed.meanDli, 2),
      fixed(100 * bed.rsr, 2),
      fixed(100 * bed.curve.central, 1),
      fixed(100 * bed.curve.lower, 1),
      fixed(100 * bed.curve.upper, 1),
      ...bed.monthly.flatMap((m) => [fixed(m.dli, 2), fixed(m.openDli, 2)]),
    ].join(','),
  ),
)

const byDistance = (entry) =>
  BEDS_FT.map((feet) => {
    const pair = entry.beds.filter((bed) => bed.feet === feet)
    const west = pair.find((bed) => bed.side === 'West')
    const east = pair.find((bed) => bed.side === 'East')
    return {
      feet,
      nearestRowM: west.nearestRowM,
      west,
      east,
      seasonMol: meanOf(pair.map((bed) => bed.seasonMol)),
      percentOfOpen: meanOf(pair.map((bed) => bed.percentOfOpen)),
      curve: curveAt(
        1 - meanOf(pair.map((bed) => bed.seasonMol)) / meanOf(pair.map((bed) => bed.openSeasonMol)),
      ),
      monthly: WINDOW_MONTHS.map((month) =>
        meanOf(pair.map((bed) => bed.monthly.find((m) => m.month === month).dli)),
      ),
    }
  })

const md = []
const period = `${arg('start')} to ${arg('end')} (${cut.days} days)`
md.push(`# RAREC ${YEAR} at the trial's geometry: ${TAG}`)
md.push('')
md.push(
  `${arg('label')}, ${LAT} N ${Math.abs(LON)} W, elevation ${site.elevationM ?? 'unknown'} m. Weather: ${measured.weather.provenance.datasetLabel}, source \`${measured.weather.source}\`, the hours from ${period} on the standard clock. Rows: ${ROWS} north-south rows ${PITCH_M} m apart, ${MODULES} modules of ${MODULE_WIDTH_M} by ${MODULE_HEIGHT_M} m each (${fixed(MODULES * MODULE_WIDTH_M, 2)} m long), axis ${PIVOT_M} m up. Beds: ${BED_LENGTH_M} m long and read over a ${BED_WIDTH_M} m strip${HEIGHT_M > 0 ? `, ${HEIGHT_M} m above the ground` : ''}, east and west of the central row. Bake: CPU reference, ${SKY}, ${SUBSTEPS} sub-steps an hour, ${CELL_M} m cells${SHIFT_MS === 0 ? '' : `, every hour of the weather moved ${arg('shift-minutes')} min`}.`,
)
md.push('')
md.push(
  `Season totals are mol/m2 of PAR over the window. The month columns are the mean daily light over the window's days in that month, mol/m2/day, averaged over the west and east beds. The open field is the same ground with no panels: ${grouped(openSeason)} mol/m2 for the season in the bake, ${grouped(openFromWeather)} from the weather's own global horizontal sum.`,
)
for (const gcr of gcrs) {
  const entries = baked.filter((entry) => entry.run.gcr === gcr)
  md.push('')
  md.push(`## Ground cover ratio ${gcr}, ${fixed(gcr * PITCH_M, 2)} m of collector`)
  for (const entry of entries) {
    md.push('')
    md.push(`### ${lawText(entry.run)}`)
    md.push('')
    md.push(
      `| Bed, ft from the central row (m) | m to the nearest row | West, mol/m2 | East, mol/m2 | Mean, mol/m2 | % of open | ${WINDOW_MONTHS.map(monthLabel).join(' | ')} |`,
    )
    md.push(`|${'---|'.repeat(6 + WINDOW_MONTHS.length)}`)
    const rows = byDistance(entry)
    for (const row of rows) {
      md.push(
        `| ${row.feet} (${fixed(row.feet * FT_TO_M, 2)}) | ${fixed(row.nearestRowM, 2)} | ${grouped(row.west.seasonMol)} | ${grouped(row.east.seasonMol)} | ${grouped(row.seasonMol)} | ${fixed(row.percentOfOpen, 1)} | ${row.monthly.map((value) => fixed(value, 1)).join(' | ')} |`,
      )
    }
    const plotMean = meanOf(entry.beds.map((bed) => bed.seasonMol))
    md.push(
      `| All ten beds | | | | ${grouped(plotMean)} | ${fixed((100 * plotMean) / openSeason, 1)} | ${WINDOW_MONTHS.map((month) => fixed(meanOf(entry.beds.map((bed) => bed.monthly.find((m) => m.month === month).dli)), 1)).join(' | ')} |`,
    )
    md.push(
      `| Open field | | | | ${grouped(openSeason)} | 100.0 | ${openMonthly.map((value) => fixed(value, 1)).join(' | ')} |`,
    )
  }
}
if (baked.length > 1) {
  md.push('')
  md.push('## Side by side: each bed pair as a % of the open field, the season over')
  for (const gcr of gcrs) {
    const entries = baked.filter((entry) => entry.run.gcr === gcr)
    md.push('')
    md.push(`Ground cover ratio ${gcr}`)
    md.push('')
    md.push(
      `| Bed, ft from the central row | ${entries.map((entry) => lawText(entry.run)).join(' | ')} |`,
    )
    md.push(`|${'---|'.repeat(1 + entries.length)}`)
    const tables = entries.map(byDistance)
    for (const [index, feet] of BEDS_FT.entries()) {
      md.push(
        `| ${feet} | ${tables.map((rows) => fixed(rows[index].percentOfOpen, 1)).join(' | ')} |`,
      )
    }
    md.push(
      `| All ten beds | ${entries.map((entry) => fixed((100 * meanOf(entry.beds.map((bed) => bed.seasonMol))) / openSeason, 1)).join(' | ')} |`,
    )
  }
}
md.push('')
md.push("## The year's electricity")
md.push('')
md.push(
  `The figures come from the planner's PV chain run over every hour of the measured year (${YEAR}), with the window ignored, on the plot's ground cover.`,
)
for (const gcr of gcrs) {
  const entries = baked.filter((entry) => entry.run.gcr === gcr)
  md.push('')
  md.push(`Ground cover ratio ${gcr}`)
  md.push('')
  md.push(
    "| Law | Nameplate, kW DC | Year's electricity, kWh AC | kWh per kW DC | % of the first law listed |",
  )
  md.push(`|${'---|'.repeat(5)}`)
  for (const entry of entries) {
    const { annualAcKwh, nameplateDcKw, specificYieldKwhPerKwp } = entry.energy
    md.push(
      `| ${lawText(entry.run)} | ${fixed(nameplateDcKw, 2)} | ${grouped(annualAcKwh)} | ${grouped(specificYieldKwhPerKwp)} | ${fixed((100 * annualAcKwh) / entries[0].energy.annualAcKwh, 1)} |`,
    )
  }
}
md.push('')
md.push(
  "## The planner's reading: each bed pair's season shade (RSR, %), then the fruity-vegetables curve's center and its 95% band at that shade, % of the open field's yield, held at 100 at most because the beds were irrigated",
)
for (const gcr of gcrs) {
  const entries = baked.filter((entry) => entry.run.gcr === gcr)
  md.push('')
  md.push(`Ground cover ratio ${gcr}`)
  md.push('')
  md.push(
    `| Bed, ft from the central row | ${entries.map((entry) => lawText(entry.run)).join(' | ')} |`,
  )
  md.push(`|${'---|'.repeat(1 + entries.length)}`)
  const tables = entries.map(byDistance)
  for (const [index, feet] of BEDS_FT.entries()) {
    md.push(
      `| ${feet} | ${tables.map((rows) => `${fixed(100 - rows[index].percentOfOpen, 1)}: ${fixed(100 * rows[index].curve.central, 0)} (${fixed(100 * rows[index].curve.lower, 0)} to ${fixed(100 * rows[index].curve.upper, 0)})`).join(' | ')} |`,
    )
  }
}

const summary = {
  script: SCRIPT,
  ranAtUtc: new Date().toISOString(),
  elapsedSeconds: since(started) / 1000,
  place: {
    label: arg('label'),
    latitudeDeg: LAT,
    longitudeDeg: LON,
    elevationM: site.elevationM,
    timezone: site.timezone,
    utcOffsetHours: site.utcOffsetHours,
  },
  weather: {
    source: measured.weather.source,
    datasetLabel: measured.weather.provenance.datasetLabel,
    license: measured.weather.provenance.license,
    attribution: measured.weather.provenance.attribution,
    yearsInRecord: resolved.years.map((entry) => entry.year),
    requests: requestLines(),
  },
  window: {
    start: arg('start'),
    end: arg('end'),
    days: cut.days,
    hours: cut.hours,
    daysByMonth: Object.fromEntries(
      WINDOW_MONTHS.map((month) => [MONTH[month], cut.daysByMonth[month]]),
    ),
    openFieldMolM2: { bake: openSeason, weatherGhi: openFromWeather },
  },
  geometry: {
    pitchM: PITCH_M,
    pivotM: PIVOT_M,
    rows: ROWS,
    modulesPerRow: MODULES,
    moduleWidthM: MODULE_WIDTH_M,
    moduleHeightM: MODULE_HEIGHT_M,
    rowLengthM: MODULES * MODULE_WIDTH_M,
    bedsFt: BEDS_FT,
    bedLengthM: BED_LENGTH_M,
    bedWidthM: BED_WIDTH_M,
    readAtM: HEIGHT_M,
  },
  bake: {
    backend: options.backend,
    sky: SKY,
    substepsPerHour: SUBSTEPS,
    cellM: CELL_M,
    parFraction: options.parFraction,
    shiftMinutes: SHIFT_MS / 60_000,
  },
  cores: Object.fromEntries(Object.entries(cores).map(([file, bytes]) => [file, sha256(bytes)])),
  runs: baked.map((entry) => ({
    key: runKey(entry.run),
    law: lawText(entry.run),
    groundCoverRatio: entry.groundCoverRatio,
    collectorWidthM: entry.collectorWidthM,
    seconds: entry.seconds,
    sunDirections: entry.sunDirections,
    grid: entry.grid,
    physics: entry.physics,
    energy: entry.energy,
    beds: entry.beds,
  })),
}

mkdirSync(RUN_DIR, { recursive: true })
writeFileSync(join(RUN_DIR, 'beds.csv'), `${[csvHeader.join(','), ...csvRows].join('\n')}\n`)
writeFileSync(join(RUN_DIR, 'tables.md'), `${md.join('\n')}\n`)
writeFileSync(join(RUN_DIR, 'summary.json'), `${JSON.stringify(summary, null, 1)}\n`)
console.log(
  `open field over the window: ${grouped(openSeason)} mol/m2 in the bake, ${grouped(openFromWeather)} from the weather's global horizontal sum`,
)
console.log(
  `wrote ${relative(ROOT, RUN_DIR)}/ (beds.csv, tables.md, summary.json) in ${seconds(since(started))}`,
)
