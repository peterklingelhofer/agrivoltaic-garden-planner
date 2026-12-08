/**
 * Writes a real place for the game: the planner's own site lookup, run once from the shell and
 * saved where `crates/agv-agro/src/place.rs` reads it. Nothing here computes a figure.
 * `resolveSite` in `src/data/site.ts` fetches the weather, the soil and the normals and assembles
 * the site, `hourlySeriesOf` in `src/sim/rust-agro.ts` writes each year the way the app hands one
 * to the Rust, and every license is a string `src/data/tmy.ts` or `staticLayerLicenses` reports
 *
 *     bun scripts/write-place.mjs <lat> <lon> "<label>" <slug>
 *     bun scripts/write-place.mjs 42.3736 -72.5199 "Amherst, Massachusetts" amherst
 *
 * writes under `game/assets/places/<slug>/`:
 *
 *   site.json          the resolved `Site`, as `JSON.stringify` writes it
 *   typical.json       the typical year as the crate's `WeatherYear`: the hourly columns, and each
 *                      hour's clock in minutes east of UTC with daylight saving included
 *   years/<year>.json  each measured year the typical one was assembled from, the same shape
 *   provenance.json    the source that answered with its dataset labels and years, the license and
 *                      attribution of every upstream the site holds an answer from, the fetch date
 *                      and this script's name
 *
 * A rerun rewrites every file and removes a year the record no longer holds, so the files change
 * only where an upstream's answer or the fetch date did.
 *
 * The shell isn't the browser, so `fetch` is wrapped for the run. A Worker route goes straight to
 * the origin the Worker forwards it to, a bundled grid under `/data/` is read from `public/data/`,
 * and every request ends at 60 seconds, its body included. Only Open-Meteo, NASA POWER and
 * SoilGrids are reached. PVGIS and NSRDB answer a typical year with no measured years behind it,
 * which a place for the game can't use, so refusing them sends the planner's own fallback from
 * Open-Meteo straight on to NASA POWER.
 *
 * The site's water index runs in the crop-science core, so the wasm has to be built first, as for
 * the test suite: `bun run rust:wasm`. The crop science's tables and the physics core go in beside
 * it, as the test preload installs them
 */
import { mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { relative } from 'node:path'
import { fileURLToPath } from 'node:url'
// bun, because the app's modules import without file extensions, which plain Node can't resolve
import { UPSTREAM_LABEL, upstreamOrigin, WORKER_PROXY_BASE } from '../src/data/http.ts'
import { resolveSite, SITE_PARTS } from '../src/data/site.ts'
import {
  decodeClassGrid,
  KOPPEN_GRID_PATH,
  sampleClassGrid,
  staticLayerLicenses,
} from '../src/data/static-layers.ts'
import { loadStaticTables } from '../src/data/static-tables.ts'
import { installAgroCore, installPhysicsCore } from '../src/sim/core.ts'
import { hourlySeriesOf, rustInstallStatic } from '../src/sim/rust-agro.ts'
import { rustAgroCore, rustCore } from '../src/sim/rust-core.ts'

const ROOT = new URL('..', import.meta.url)
const SCRIPT = relative(fileURLToPath(ROOT), fileURLToPath(import.meta.url))
const WASM = 'target/wasm32-unknown-unknown/release/agv_web.wasm'
const AGRO_WASM = 'target/wasm32-unknown-unknown/release/agv_agro_web.wasm'
const REQUEST_CAP_MS = 60_000
const REACHED = new Set(['open-meteo', 'nasa-power', 'soilgrids'])
const UPSTREAMS = Object.keys(UPSTREAM_LABEL)

/** A coordinate within `limitDeg` of zero, or null, so a blank argument isn't read as 0 */
const coordinate = (text, limitDeg) => {
  const value = text === undefined || text.trim() === '' ? Number.NaN : Number(text)
  return Math.abs(value) <= limitDeg ? value : null
}

const [latitudeText, longitudeText, label, slug, ...extra] = process.argv.slice(2)
const latitudeDeg = coordinate(latitudeText, 90)
const longitudeDeg = coordinate(longitudeText, 180)
// the slug names a directory under game/assets/places, so it can't climb out of it
if (
  latitudeDeg === null ||
  longitudeDeg === null ||
  label === undefined ||
  label.trim() === '' ||
  !/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(slug ?? '') ||
  extra.length > 0
) {
  console.error(`usage: bun ${SCRIPT} <lat> <lon> "<label>" <slug>`)
  console.error('the slug is lowercase letters and digits, joined by single hyphens')
  process.exit(2)
}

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

/** A grid the app ships in `public/data/`, as the dev server would serve it */
const bundled = (url) => {
  const name = /^\/data\/([\w.-]+)$/.exec(url)?.[1]
  const entry = { upstream: 'bundled', url, startedAt: performance.now() }
  requests.push(entry)
  try {
    const bytes = readFileSync(new URL(`public/data/${name}`, ROOT))
    Object.assign(entry, { status: 200, bytes: bytes.byteLength, totalMs: since(entry.startedAt) })
    return new Response(bytes)
  } catch {
    entry.status = 404
    return new Response(null, { status: 404 })
  }
}

/**
 * The response with a body that notes when its last byte arrived, or why it never did. The body is
 * already decoded, so the length and encoding headers, which describe the bytes on the wire, go
 */
const counted = (response, entry) => {
  const headers = new Headers(response.headers)
  headers.delete('content-encoding')
  headers.delete('content-length')
  const reader = response.body?.getReader()
  let bytes = 0
  const body =
    reader === undefined
      ? null
      : new ReadableStream({
          async pull(controller) {
            try {
              const { done, value } = await reader.read()
              if (done) {
                Object.assign(entry, { bytes, totalMs: since(entry.startedAt) })
                controller.close()
                return
              }
              bytes += value.byteLength
              controller.enqueue(value)
            } catch (error) {
              entry.error = `the body broke off after ${String(bytes)} bytes: ${String(error?.message ?? error)}`
              controller.error(error)
            }
          },
          cancel: (reason) => reader.cancel(reason),
        })
  return new Response(body, { status: response.status, statusText: response.statusText, headers })
}

const platformFetch = globalThis.fetch
globalThis.fetch = async (input, init = {}) => {
  const asked = String(input instanceof Request ? input.url : input)
  if (asked.startsWith('/data/')) return bundled(asked)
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
  // the planner's own deadline still bounds the wait for the headers, and this one the whole read
  const cap = AbortSignal.timeout(REQUEST_CAP_MS)
  try {
    const response = await platformFetch(route.url, {
      ...init,
      signal: init.signal ? AbortSignal.any([init.signal, cap]) : cap,
    })
    Object.assign(entry, { status: response.status, headersMs: since(entry.startedAt) })
    return counted(response, entry)
  } catch (error) {
    entry.error = String(error?.message ?? error)
    throw error
  }
}

const seconds = (ms) => (ms === undefined ? 'never' : `${(ms / 1000).toFixed(1)} s`)

/** What a request asked for, in a few words: its path, its cadence, its span and its point */
const summary = (url) => {
  const { pathname, searchParams } = new URL(url, 'file:///')
  const words = [pathname]
  for (const cadence of ['hourly', 'daily']) if (searchParams.has(cadence)) words.push(cadence)
  const span = [
    ['start_date', 'end_date'],
    ['start', 'end'],
  ].find(([from]) => searchParams.has(from))
  if (span !== undefined) words.push(`${searchParams.get(span[0])} to ${searchParams.get(span[1])}`)
  if (searchParams.has('lat'))
    words.push(`at ${searchParams.get('lat')}, ${searchParams.get('lon')}`)
  return words.join(' ')
}

const report = (landed) => {
  console.log('requests:')
  for (const entry of requests) {
    const answer =
      entry.status === undefined
        ? []
        : [
            String(entry.status),
            `${String(entry.bytes ?? '?')} bytes`,
            // a bundled grid is read off the disk, so it has no headers to wait for
            ...(entry.headersMs === undefined ? [] : [`headers ${seconds(entry.headersMs)}`]),
            `done ${seconds(entry.totalMs)}`,
          ]
    const outcome = [...answer, entry.error].filter(Boolean).join(', ')
    console.log(`  ${entry.upstream} ${summary(entry.url)}: ${outcome}`)
  }
  const parts = SITE_PARTS.map((part) => `${part} ${seconds(landed[part])}`)
  console.log(`parts landed after: ${parts.join(', ')}`)
}

const instantiate = async (path, what) => {
  let bytes
  try {
    bytes = readFileSync(new URL(path, ROOT))
  } catch (cause) {
    throw new Error(`the ${what} core isn't built: ${path} is missing. Run \`bun run rust:wasm\``, {
      cause,
    })
  }
  return WebAssembly.instantiate(await WebAssembly.compile(bytes), {})
}
installPhysicsCore(rustCore(await instantiate(WASM, 'physics')))
installAgroCore(rustAgroCore(await instantiate(AGRO_WASM, 'crop science')))
rustInstallStatic(await loadStaticTables())

const location = { latitudeDeg, longitudeDeg }
const landed = {}
let resolved
try {
  // no signal of its own: every request carries its cap, and a signal that ended would make
  // `fetchWeather` give up where it otherwise falls through to the next source
  resolved = await resolveSite(location, label, null, null, (part) => {
    landed[part] = since(started)
  })
} catch (error) {
  report(landed)
  console.error(`the lookup failed: ${String(error?.message ?? error)}`)
  process.exit(1)
}
const { site, weather, years } = resolved

/** A `TmySeries` as the crate's `WeatherYear`, the boundary's own columns and the three it adds */
const weatherYear = (series) => {
  const hourly = hourlySeriesOf(series)
  return {
    source: hourly.source,
    utcOffsetHours: series.utcOffsetHours,
    utcMillis: hourly.utcMillis,
    ghiWM2: hourly.ghiWM2,
    dniWM2: Array.from(series.dniWM2),
    dhiWM2: Array.from(series.dhiWM2),
    dryBulbC: hourly.dryBulbC,
    dewPointC: hourly.dewPointC,
    windSpeedMS: hourly.windSpeedMS,
    pressureMb: hourly.pressureMb,
    ...(series.precipMm === undefined ? {} : { precipMm: Array.from(series.precipMm) }),
    offsetMinutes: hourly.offsetMinutes,
  }
}

/**
 * The license and attribution of each source, as the attribution panel shows them: the weather's
 * from its own series, everything else from `staticLayerLicenses`, which credits Open-Meteo under
 * the id `open-meteo-era5`
 */
const credits = new Map(
  staticLayerLicenses().map(({ sourceId, license, attribution }) => [
    sourceId,
    { license, attribution },
  ]),
)
credits.set('open-meteo', credits.get('open-meteo-era5'))
credits.set(weather.source, {
  license: weather.provenance.license,
  attribution: weather.provenance.attribution,
})
const credit = (part, sourceId) => {
  const known = credits.get(sourceId)
  if (known === undefined) {
    throw new Error(`the planner records no license for ${sourceId}, where the ${part} came from`)
  }
  return { part, sourceId, ...known }
}

// `koppenAt` reads the grid first and classifies the thirty-year normals only off its cells
const koppenGrid = decodeClassGrid(await (await fetch(KOPPEN_GRID_PATH)).arrayBuffer())
const koppenFromGrid = koppenGrid !== null && sampleClassGrid(koppenGrid, location) !== null
// a temperature rating is the PRISM grid's or the daily normals' own, and NRCan's is its grid's
const hardinessSource = (rating) =>
  rating.scheme === 'nrcan'
    ? 'nrcan-hardiness'
    : rating.basis === 'grid'
      ? 'usda-phzm-2023'
      : site.normals.source

const provenance = {
  slug,
  label: site.label,
  location: site.location,
  script: SCRIPT,
  fetchedUtc: new Date(weather.provenance.retrievedUtcMillis).toISOString(),
  weather: {
    source: weather.source,
    typical: {
      datasetLabel: weather.provenance.datasetLabel,
      yearsCovered: weather.provenance.yearsCovered,
    },
    years: years.map(({ year, weather: measured }) => ({
      year,
      datasetLabel: measured.provenance.datasetLabel,
      yearsCovered: measured.provenance.yearsCovered,
    })),
  },
  // only the upstreams the site holds an answer from: the assumed loam and an empty botanical
  // area credit nobody
  upstreams: [
    credit('weather', weather.source),
    credit('frost-normals', site.normals.source),
    ...(site.soil.sourceId === 'soilgrids' ? [credit('soil', 'soilgrids')] : []),
    ...site.hardiness.map((rating) => credit('hardiness', hardinessSource(rating))),
    credit('koppen', koppenFromGrid ? 'koppen-beck-2018' : site.normals.source),
    ...(site.botanicalArea === null ? [] : [credit('botanical-area', 'govaerts2021-wcvp')]),
  ],
}

const OUT = new URL(`game/assets/places/${slug}/`, ROOT)
const YEARS = new URL('years/', OUT)
mkdirSync(YEARS, { recursive: true })
const kept = new Set(years.map(({ year }) => `${String(year)}.json`))
// a year an earlier run wrote and this record doesn't hold would otherwise read as one of its years
for (const name of readdirSync(YEARS)) {
  if (/^\d+\.json$/.test(name) && !kept.has(name)) rmSync(new URL(name, YEARS))
}
const written = []
const write = (name, value, indent) => {
  writeFileSync(new URL(name, OUT), `${JSON.stringify(value, null, indent)}\n`)
  written.push(name)
}
write('site.json', site, 2)
// the hourly columns on one line each file, since nobody reads 8,760 numbers by eye
write('typical.json', weatherYear(weather))
for (const { year, weather: measured } of years) {
  write(`years/${String(year)}.json`, weatherYear(measured))
}
write('provenance.json', provenance, 2)

report(landed)
const yearList = years.map(({ year }) => year)
console.log(
  `weather from ${weather.source}: the typical year and ${String(years.length)} measured years${
    years.length === 0 ? '' : `, ${String(yearList[0])} to ${String(yearList.at(-1))}`
  }`,
)
if (years.length === 0) {
  console.warn('no measured years: a season here can run on the typical year alone')
}
console.log(
  `normals from ${site.normals.source}, soil ${site.soil.sourceId}${
    site.soil.unreachable === true ? ' (SoilGrids unreachable)' : ''
  }, Koppen ${site.koppenCode}, elevation ${String(site.elevationM)} m, zone ${site.timezone}`,
)
console.log(`game/assets/places/${slug}/ written:`)
for (const name of written) {
  console.log(`  ${name}  ${String(statSync(new URL(name, OUT)).size)} bytes`)
}
