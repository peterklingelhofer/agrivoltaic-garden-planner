import { describe, expect, it } from 'bun:test'
// biome-ignore lint/style/noRestrictedImports: the year is built the way an upload builds it, through the app's own normalizeWeather, which sits upstream in data
import { normalizeWeather } from '../../data/tmy'
// biome-ignore lint/style/noRestrictedImports: the site, plot and bed light are the app's own fixtures, which sit upstream in recommend
import * as fixtures from '../../recommend/testkit'
import { simulateSeason } from '../../simulation/season'
import { typicalYear } from '../../simulation/year'
// biome-ignore lint/style/noRestrictedImports: the array is the app's own default one, which sits upstream in state
import { DEFAULT_ROW_GEOMETRY, makeArray } from '../../state/defaults'
// biome-ignore lint/style/noRestrictedImports: the array's derived figures are the app's own, which sit upstream in state
import { withDerived } from '../../state/derive'
import type { Degrees } from '../../types/units'
import { HOURS_PER_TMY, type TmySeries } from '../../types/weather'
import { chainOptionsFor } from './chain'
import { pvEnergyReport } from './report'

/**
 * The year of electricity the planner prints and the year the Rust season books are one reading
 * of the weather (Decision Record 2.5a), so a year gives both the same figure. The season runs
 * `pv_energy_report` in Rust on the year it is handed, and `simulateSeason` returns its annual AC
 * as `energyKwh`
 */

const SITE = fixtures.siteFixture()

/** A bare upload: global irradiance and temperature, the two columns a file needs, as a file holds them */
const bareUpload = (): TmySeries => {
  const rows = Array.from({ length: HOURS_PER_TMY }, (_, hour) => {
    const localHour = (hour + 19) % 24
    const daylight = Math.max(0, Math.sin((Math.PI * (localHour - 6)) / 12))
    const seasonal = 0.6 + 0.4 * Math.cos((2 * Math.PI * (Math.floor(hour / 24) - 172)) / 365)
    return `${(900 * daylight * seasonal).toFixed(1)},${(8 + 14 * seasonal).toFixed(1)}`
  })
  const body = ['GHI,Temperature', ...rows].join('\n')
  return normalizeWeather(
    { source: 'user-upload', body },
    { latitudeDeg: SITE.location.latitudeDeg, longitudeDeg: SITE.location.longitudeDeg },
  ).typical
}

const plotWithAnArray = () => ({
  ...fixtures.plotFixture([fixtures.bedFixture('bed-1')]),
  arrays: [
    withDerived({
      ...makeArray(1),
      geometry: { ...DEFAULT_ROW_GEOMETRY, rowAzimuthDeg: 90 as Degrees },
    }),
  ],
})

/** The report the editor prints, and the electricity the Rust season books, for one year */
const bothFigures = (weather: TmySeries): { readonly ts: number; readonly rust: number | null } => {
  const plot = plotWithAnArray()
  const ts = pvEnergyReport(
    SITE,
    plot.arrays,
    weather,
    chainOptionsFor(SITE, weather, plot.groundCover),
  ).annualAcKwh
  const season = simulateSeason({
    site: SITE,
    year: typicalYear(SITE, weather),
    plot,
    bedLight: [fixtures.bedLightFixture('bed-1', 0.1)],
    history: [],
    season: 1,
    seed: 1,
    frostPercentile: 20,
    retailPrice: null,
    economyInputs: { perKwh: null, currency: 'USD', installedCost: null },
  })
  return { ts, rust: season.report.energyKwh }
}

describe('the TypeScript report and the Rust season read one year the same way', () => {
  it('splits a bare upload as pack labels it, which is by the model its timestep permits', () => {
    const upload = bareUpload()
    // what a real file carries: no components, and the label `pack` gives that case
    expect(upload.decomposition).toBe('erbs')
    expect(upload.dniWM2.some((value) => value > 0)).toBe(false)
    const { ts, rust } = bothFigures(upload)
    expect(ts).toBeGreaterThan(0)
    expect(rust).toBe(ts)
  })

  it('closes a PVGIS-style year into its beam in both', () => {
    const upload = bareUpload()
    const pvgis: TmySeries = {
      ...upload,
      source: 'pvgis-sarah3',
      decomposition: 'passthrough',
      irradianceOffsetMs: 1_800_000,
      closureComponent: 'beam',
      dniWM2: Float32Array.from(upload.ghiWM2, (ghi) => ghi * 0.8),
      dhiWM2: Float32Array.from(upload.ghiWM2, (ghi) => ghi * 0.2),
    }
    const { ts, rust } = bothFigures(pvgis)
    expect(rust).toBe(ts)
    // and the diffuse closure of the same hours is another figure, so the component crossed
    expect(bothFigures({ ...pvgis, closureComponent: undefined }).ts).not.toBe(ts)
  })
})
