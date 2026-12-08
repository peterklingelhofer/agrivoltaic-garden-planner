import { describe, expect, it } from 'bun:test'
import { decompose, resolveWeather } from './decomposition'
import { irradianceInstants, solarPositionSeries } from './solar'
import { buildYear, OBSERVER, recordCoreCalls, sameInstants } from './testkit'

const HALF_AN_HOUR_MS = 1_800_000

/** A year stamped at the starts of its hours whose irradiance stands half an hour into each */
const halfAnHourIn = { ...buildYear(), irradianceOffsetMs: HALF_AN_HOUR_MS }
const sun = solarPositionSeries(irradianceInstants(halfAnHourIn), OBSERVER, 'nrel-spa')

describe('the decomposition reads each row at the moment it stands for', () => {
  it("hands Engerer 2's clock the instants, which the model takes as the clock time", async () => {
    const calls = await recordCoreCalls(() => decompose(halfAnHourIn, sun, 'engerer2'))
    expect(calls.decomposedAt).toHaveLength(1)
    const [read = new Float64Array(0)] = calls.decomposedAt
    expect(sameInstants(read, irradianceInstants(halfAnHourIn))).toBe(true)
    expect(sameInstants(read, halfAnHourIn.utcMillis)).toBe(false)
  })

  it('splits a series as the same hours moved by the offset, with none left, are split', () => {
    const moved = {
      ...halfAnHourIn,
      utcMillis: halfAnHourIn.utcMillis.map((millis) => millis + HALF_AN_HOUR_MS),
      irradianceOffsetMs: 0,
    }
    const split = decompose(halfAnHourIn, sun, 'engerer2')
    expect(Array.from(split.dhiWM2)).toEqual(Array.from(decompose(moved, sun, 'engerer2').dhiWM2))
    // and the clock matters: the hours another half hour on split otherwise
    const later = { ...moved, utcMillis: moved.utcMillis.map((millis) => millis + HALF_AN_HOUR_MS) }
    expect(Array.from(decompose(later, sun, 'engerer2').dhiWM2)).not.toEqual(
      Array.from(split.dhiWM2),
    )
  })
})

describe('the closure rewrites the component the series names', () => {
  // GHI = DNI cos z + DHI at the sun of the hour's start, read at the sun half an hour later: the
  // shape of a source whose beam was computed at another moment than its irradiance
  const dniWM2 = Float32Array.from(sun.apparentElevationDeg, (elevation) =>
    elevation > 15 ? 650 : 0,
  )
  const dhiWM2 = Float32Array.from(sun.apparentElevationDeg, (elevation) =>
    elevation > 15 ? 90 : 0,
  )
  const atStart = solarPositionSeries(halfAnHourIn.utcMillis, OBSERVER, 'nrel-spa')
  const ghiWM2 = Float32Array.from(
    dniWM2,
    (dni, i) =>
      dni * Math.sin(((atStart.apparentElevationDeg[i] ?? 0) * Math.PI) / 180) + (dhiWM2[i] ?? 0),
  )
  const series = { ...halfAnHourIn, ghiWM2, dniWM2, dhiWM2 }
  const lit = Array.from(sun.apparentElevationDeg, (elevation, i) => [elevation, i] as const)
    .filter(([elevation]) => elevation > 30)
    .map(([, i]) => i)

  it('moves the miss into the diffuse where the series names nothing', () => {
    const closed = decompose(series, sun, 'passthrough')
    const moved = lit.filter((i) => Math.abs((closed.dhiWM2[i] ?? 0) - 90) > 1)
    expect(moved.length).toBeGreaterThan(lit.length / 2)
    for (const i of lit) expect(closed.dniWM2[i]).toBe(650)
  })

  it('keeps the global and the diffuse and derives the beam where the series names the beam', () => {
    const closed = decompose({ ...series, closureComponent: 'beam' }, sun, 'passthrough')
    for (const i of lit) {
      const cosZenith = Math.sin(((sun.apparentElevationDeg[i] ?? 0) * Math.PI) / 180)
      expect(closed.ghiWM2[i]).toBe(ghiWM2[i] ?? Number.NaN)
      expect(closed.dhiWM2[i]).toBeCloseTo(90, 3)
      expect((closed.dniWM2[i] ?? 0) * cosZenith + (closed.dhiWM2[i] ?? 0)).toBeCloseTo(
        ghiWM2[i] ?? Number.NaN,
        1,
      )
    }
  })
})

describe('the series every reader of the sun reads', () => {
  it('keeps the components a series carries and splits the global of one that carries none', () => {
    const carrying = {
      ...halfAnHourIn,
      dniWM2: Float32Array.from(sun.apparentElevationDeg, (elevation) =>
        elevation > 15 ? 650 : 0,
      ),
      dhiWM2: Float32Array.from(sun.apparentElevationDeg, (elevation) => (elevation > 15 ? 90 : 0)),
    }
    const carried = resolveWeather(carrying, sun)
    expect(carried.decomposition).toBe('passthrough')
    expect(Array.from(carried.dhiWM2)).toEqual(
      Array.from(decompose(carrying, sun, 'passthrough').dhiWM2),
    )
    // the year the other tests build is the global alone
    const split = resolveWeather(halfAnHourIn, sun)
    expect(split.decomposition).toBe('dirint')
    expect(split.dniWM2.some((value) => value > 0)).toBe(true)
    // the data decides whatever the label says, and `pack` labels a year with no components 'erbs'
    expect(resolveWeather({ ...halfAnHourIn, decomposition: 'erbs' }, sun).decomposition).toBe(
      'dirint',
    )
    expect(resolveWeather({ ...carrying, decomposition: 'erbs' }, sun).decomposition).toBe(
      'passthrough',
    )
  })
})
