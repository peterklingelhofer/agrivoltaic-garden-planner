/**
 * A place as the four files the game reads (`parse_place` in `crates/agv-agro/src/place.rs`), from
 * the planner's own site lookup. `scripts/write-place.mjs` writes them under
 * `game/assets/places/<slug>/` and the game's page hands them to the rules in the browser, so both
 * build them here. Nothing here computes a figure: the site is `resolveSite`'s, each year is the
 * series the app hands the Rust (`hourlySeriesOf`), and every license is a string
 * `src/data/tmy.ts` or `staticLayerLicenses` reports
 */
import { hourlySeriesOf } from '../sim/rust-agro'
import type { LatLon } from '../types/geo'
import type { HardinessRating, Site } from '../types/site'
import type { ClosureComponent, TmySeries, WeatherSourceId } from '../types/weather'
import type { ResolvedSite } from './site'
import {
  decodeClassGrid,
  KOPPEN_GRID_PATH,
  sampleClassGrid,
  staticLayerLicenses,
} from './static-layers'
import { NASA_POWER_ATTRIBUTION, NASA_POWER_LICENSE } from './tmy'

/** A `TmySeries` as the crate's `WeatherYear`: the boundary's own columns and the three it adds */
export interface WeatherYearFile {
  readonly source: string
  readonly utcOffsetHours: number
  /** Where each hour's irradiance stands, in milliseconds from the hour's start */
  readonly irradianceOffsetMs: number
  /** Left out wherever the closure rewrites the diffuse, as the `TmySeries` leaves it out */
  readonly closureComponent?: ClosureComponent
  readonly utcMillis: readonly number[]
  readonly ghiWM2: readonly number[]
  readonly dniWM2: readonly number[]
  readonly dhiWM2: readonly number[]
  readonly dryBulbC: readonly number[]
  readonly dewPointC: readonly number[]
  readonly windSpeedMS: readonly number[]
  readonly pressureMb: readonly number[]
  readonly precipMm?: readonly number[]
  /** Each hour's clock in minutes east of UTC, daylight saving included */
  readonly offsetMinutes: readonly number[]
}

/** One upstream's credit, as the attribution panel shows it */
export interface PlaceCredit {
  readonly part: string
  readonly sourceId: string
  readonly license: string
  readonly attribution: string
}

/** `provenance.json`: which source answered, what each series is, and whom the place credits */
export interface PlaceProvenance {
  readonly slug: string
  readonly label: string
  readonly location: LatLon
  /** What wrote the place, from the repository root */
  readonly script: string
  readonly fetchedUtc: string
  readonly weather: {
    readonly source: WeatherSourceId
    readonly typical: {
      readonly datasetLabel: string
      readonly yearsCovered: readonly number[]
    }
    readonly years: readonly {
      readonly year: number
      readonly datasetLabel: string
      readonly yearsCovered: readonly number[]
    }[]
  }
  readonly upstreams: readonly PlaceCredit[]
}

/** The four files' bodies, before `JSON.stringify` */
export interface PlaceFiles {
  readonly site: Site
  readonly typical: WeatherYearFile
  /** Each measured year the typical one was assembled from, oldest first */
  readonly years: readonly { readonly year: number; readonly weather: WeatherYearFile }[]
  readonly provenance: PlaceProvenance
}

const weatherYear = (series: TmySeries): WeatherYearFile => {
  const hourly = hourlySeriesOf(series)
  return {
    source: hourly.source,
    utcOffsetHours: series.utcOffsetHours,
    irradianceOffsetMs: series.irradianceOffsetMs,
    ...(series.closureComponent === undefined ? {} : { closureComponent: series.closureComponent }),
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
 * The four bodies for a looked-up place. `slug` names the place's directory under
 * `game/assets/places/`, and `script` what wrote it.
 *
 * Async because the Koppen credit asks the bundled grid whether it holds the place:
 * `koppenAt` reads the grid first and classifies the thirty-year normals only off its cells
 */
export const placeFiles = async (
  { site, weather, years }: ResolvedSite,
  { slug, script }: { readonly slug: string; readonly script: string },
): Promise<PlaceFiles> => {
  /*
    The license and attribution of each source, as the attribution panel shows them: the weather's
    from its own series, NASA POWER's from `tmy.ts`, since its normals can sit beside another
    source's hours, and everything else from `staticLayerLicenses`, which credits Open-Meteo under
    the id `open-meteo-era5`
  */
  const credits = new Map<string, { license: string; attribution: string } | undefined>(
    staticLayerLicenses().map(({ sourceId, license, attribution }) => [
      sourceId,
      { license, attribution },
    ]),
  )
  credits.set('open-meteo', credits.get('open-meteo-era5'))
  credits.set('nasa-power', { license: NASA_POWER_LICENSE, attribution: NASA_POWER_ATTRIBUTION })
  credits.set(weather.source, {
    license: weather.provenance.license,
    attribution: weather.provenance.attribution,
  })
  const credit = (part: string, sourceId: string): PlaceCredit => {
    const known = credits.get(sourceId)
    if (known === undefined) {
      throw new Error(`the planner records no license for ${sourceId}, where the ${part} came from`)
    }
    return { part, sourceId, ...known }
  }

  const koppenGrid = decodeClassGrid(await (await fetch(KOPPEN_GRID_PATH)).arrayBuffer())
  const koppenFromGrid = koppenGrid !== null && sampleClassGrid(koppenGrid, site.location) !== null
  // a temperature rating is the PRISM grid's or a weather record's, and NRCan's is its grid's
  const hardinessSource = (rating: HardinessRating): string =>
    rating.scheme === 'nrcan'
      ? 'nrcan-hardiness'
      : rating.basis === 'grid'
        ? 'usda-phzm-2023'
        : (rating.source ?? site.normals.source)

  const provenance: PlaceProvenance = {
    slug,
    label: site.label,
    location: site.location,
    script,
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

  return {
    site,
    typical: weatherYear(weather),
    years: years.map(({ year, weather: measured }) => ({ year, weather: weatherYear(measured) })),
    provenance,
  }
}
