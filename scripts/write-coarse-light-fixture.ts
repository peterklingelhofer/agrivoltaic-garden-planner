/**
 * Writes the fixtures that `crates/agv-sim/tests/coarse_spec.rs` holds the Rust coarse light to.
 * Each is what the TypeScript side computes on `src/sim/gap.test.ts`'s own fixture: the year from
 * `buildYear()`, the `'nrel-spa'` sun for `OBSERVER` and the DIRINT split that test applies.
 * Derived, never edited by hand: rerun this after a change to the driver, the bake or anything they
 * read
 *
 *     bun scripts/write-coarse-light-fixture.ts
 *
 *   coarse-light.json       the five hourly columns whole, nothing downsampled, and the coarse
 *                           driver in `src/sim/testkit.ts`, its finite-run sky view factor and
 *                           the infinite-row oracle on `ARRAY` and three arrays that differ in
 *                           tilt and pitch, one of them flat
 *   coarse-light-rows.json  one row and three rows of `ARRAY` baked on the CPU reference backend,
 *                           the ground one pitch either side of the middle row read beam and diffuse
 *                           apart, and the driver's readings of those strips, `OneRow` among them.
 *                           Then the example garden's row, the one the game reads, and its two
 *                           `OneRow` readings. The bake repeats the last `describe` block of
 *                           `gap.test.ts` line for line, and that block holds this file to it
 *
 * The sun's path comes from the physics core, so the wasm has to be built first, as for the test
 * suite: `bun run rust:wasm`. The example garden's row comes from
 * `crates/agv-agro/tests/fixtures/plot.json`, so after a change to the example garden
 * `bun scripts/write-agro-fixtures.mjs` runs first. Two runs write the same bytes
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import type { Occluder, PanelPolygon } from '../src/types/pv'
import type { Degrees, EpochMillis, Fraction, Meters } from '../src/types/units'
import { installPhysicsCore } from '../src/sim/core'
import { createCpuReferenceBackend } from '../src/sim/cpu'
import { decompose, selectDecompositionModel } from '../src/sim/decomposition'
import { panelSnapshot } from '../src/sim/geometry'
import { at } from '../src/sim/math'
import { rustCore } from '../src/sim/rust-core'
import {
  annualFromMonthly,
  cumulativeSkySet,
  DEFAULT_SUN_BINNING_DEG,
  patchWeightsOfSkies,
} from '../src/sim/skydome'
import { irradianceInstants, solarPositionSeries } from '../src/sim/solar'
import {
  ARRAY,
  buildArray,
  buildYear,
  createCoarseLight,
  OBSERVER,
  type OneRow,
  type RunPosition,
  skyViewFactorForRun,
  type TileArray,
  type TileLight,
} from '../src/sim/testkit'
import { molPerM2FromWhPerM2 } from '../src/sim/units'
import { vfGroundSky2dOracle } from '../src/sim/viewfactor'

const ROOT = resolve(import.meta.dirname, '..')
const WASM = 'target/wasm32-unknown-unknown/release/agv_web.wasm'
const FIXTURES = `${ROOT}/crates/agv-sim/tests/fixtures`

const wasmBytes = () => {
  try {
    return readFileSync(`${ROOT}/${WASM}`)
  } catch (cause) {
    throw new Error(`the physics core isn't built: ${WASM} is missing. Run \`bun run rust:wasm\``, {
      cause,
    })
  }
}
installPhysicsCore(
  rustCore(await WebAssembly.instantiate(await WebAssembly.compile(wasmBytes()), {})),
)

// gap.test.ts, line for line
const rawWeather = buildYear()
const position = solarPositionSeries(irradianceInstants(rawWeather), OBSERVER, 'nrel-spa')
const weather = decompose(rawWeather, position, selectDecompositionModel(false, 60))
const coarse = createCoarseLight(weather, OBSERVER)

// shallower and tighter with a translucent module, then steeper, wider and turned off south, then
// flat, the one shape whose far rows leave gaps of sky, so the oracle's ten-row reach shows
const SHALLOW: TileArray = {
  collectorWidthM: 2.0,
  pitchM: 4.5,
  tiltDeg: 15,
  clearanceHeightM: 2.2,
  rowAzimuthDeg: 90,
  surfaceAzimuthDeg: 180,
  transmittance: 0.15,
}
const STEEP: TileArray = {
  collectorWidthM: 2.4,
  pitchM: 9,
  tiltDeg: 45,
  clearanceHeightM: 3.5,
  rowAzimuthDeg: 110,
  surfaceAzimuthDeg: 200,
  transmittance: 0,
}

const FLAT: TileArray = { ...ARRAY, tiltDeg: 0 }

type Call = readonly [TileArray | null, RunPosition | null]

const TILES: readonly Call[] = [
  [null, null],
  [ARRAY, null],
  [ARRAY, { length: 1, index: 0 }],
  [ARRAY, { length: 3, index: 0 }],
  [ARRAY, { length: 3, index: 1 }],
  [ARRAY, { length: 3, index: 2 }],
  [SHALLOW, null],
  [SHALLOW, { length: 4, index: 3 }],
  [STEEP, null],
  [STEEP, { length: 2, index: 1 }],
  [FLAT, null],
]

// calls the memo must answer from an entry it already holds: open ground ignores its run, and
// the row azimuth isn't part of the key
const REPEATS: readonly (readonly [TileArray | null, RunPosition | null, number])[] = [
  [null, { length: 3, index: 1 }, 0],
  [{ ...ARRAY, rowAzimuthDeg: 0 }, null, 1],
  [ARRAY, { length: 3, index: 1 }, 4],
]

const lightOf = (light: TileLight) => ({
  annualDliMolM2Day: light.annualDliMolM2Day,
  openSkyDliMolM2Day: light.openSkyDliMolM2Day,
  beamDliMolM2Day: light.beamDliMolM2Day,
  diffuseDliMolM2Day: light.diffuseDliMolM2Day,
  skyViewFactor: light.skyViewFactor,
  shadeFraction: light.shadeFraction,
  monthlyDliMolM2Day: [...light.monthlyDliMolM2Day],
})

const answered = TILES.map(([array, run]) => coarse.forTile(array, run))
const tiles = TILES.map(([array, run], i) => ({
  array,
  run,
  light: lightOf(answered[i] as TileLight),
}))
const repeats = REPEATS.map(([array, run, sameAs]) => {
  if (coarse.forTile(array, run) !== answered[sameAs]) {
    throw new Error(`repeat ${JSON.stringify({ array, run })} missed the memo`)
  }
  return { array, run, sameAs }
})

/*
  The same year with its irradiance standing half an hour into each hour, as NSRDB's does. The driver
  reads the sun at that moment, so three tiles come out other than the main fixture's, and the Rust
  driver is held to these when it is given the offset (Decision Record 2.5a)
*/
const SHIFT_MS = 1_800_000
const SHIFTED_TILES: readonly Call[] = [
  [null, null],
  [ARRAY, null],
  [ARRAY, { length: 3, index: 1 }],
]
const shiftedCoarse = createCoarseLight({ ...weather, irradianceOffsetMs: SHIFT_MS }, OBSERVER)
const shifted = {
  irradianceOffsetMs: SHIFT_MS,
  tiles: SHIFTED_TILES.map(([array, run]) => ({
    array,
    run,
    light: lightOf(shiftedCoarse.forTile(array, run)),
  })),
}

const SVF_RUNS: readonly (readonly [TileArray, number, number, number])[] = [
  [ARRAY, 0, 0, 24],
  [ARRAY, 1, 0, 24],
  [ARRAY, 2, 0, 24],
  [ARRAY, 2, 1, 24],
  [ARRAY, 3, 0, 24],
  [ARRAY, 3, 1, 24],
  [ARRAY, 3, 2, 24],
  [ARRAY, 5, 2, 24],
  [ARRAY, 8, 0, 12],
  [ARRAY, 12, 6, 48],
  [ARRAY, 1, 0, 1],
  [ARRAY, 3, 1, 7],
  [ARRAY, 4, 2, 0],
  [SHALLOW, 3, 1, 24],
  [SHALLOW, 6, 0, 24],
  [STEEP, 3, 1, 24],
  [STEEP, 6, 5, 24],
  [STEEP, 20, 10, 96],
]
const svfForRun = SVF_RUNS.map(([array, length, index, samples]) => ({
  array,
  length,
  index,
  samples,
  value: skyViewFactorForRun(array, { length, index }, samples),
}))

const ORACLE: readonly (readonly [TileArray, number])[] = [
  [ARRAY, 24],
  [ARRAY, 10],
  [SHALLOW, 24],
  [STEEP, 24],
  [FLAT, 24],
]
const oracle = ORACLE.map(([array, samples]) => ({
  array,
  samples,
  values: Array.from(
    vfGroundSky2dOracle(
      array.collectorWidthM as Meters,
      array.pitchM as Meters,
      array.tiltDeg as Degrees,
      array.clearanceHeightM as Meters,
      samples,
    ),
  ),
}))

const fixture = {
  observer: {
    latitudeDeg: OBSERVER.location.latitudeDeg,
    longitudeDeg: OBSERVER.location.longitudeDeg,
    elevationM: OBSERVER.elevationM,
    pressureMb: OBSERVER.pressureMb,
    temperatureC: OBSERVER.temperatureC,
  },
  utcMillis: Array.from(weather.utcMillis),
  ghiWM2: Array.from(weather.ghiWM2),
  dhiWM2: Array.from(weather.dhiWM2),
  apparentElevationDeg: Array.from(position.apparentElevationDeg),
  azimuthDeg: Array.from(position.azimuthDeg),
  tiles,
  shifted,
  repeats,
  distinctConfigurations: coarse.distinctConfigurations(),
  svfForRun,
  oracle,
}

// one top-level key a line, and one record a line inside the lists of records
const write = (name: string, value: object, recordLists: ReadonlySet<string>): void => {
  const body = Object.entries(value)
    .map(([key, entry]) =>
      recordLists.has(key) && Array.isArray(entry)
        ? `  ${JSON.stringify(key)}: [\n${entry.map((record) => `    ${JSON.stringify(record)}`).join(',\n')}\n  ]`
        : `  ${JSON.stringify(key)}: ${JSON.stringify(entry)}`,
    )
    .join(',\n')
  writeFileSync(`${FIXTURES}/${name}`, `{\n${body}\n}\n`)
}
mkdirSync(FIXTURES, { recursive: true })
write('coarse-light.json', fixture, new Set(['tiles', 'repeats', 'svfForRun', 'oracle']))
process.stdout.write(
  `coarse-light.json: ${weather.utcMillis.length} hours, ${tiles.length} tiles, ${svfForRun.length} runs, ${coarse.distinctConfigurations()} configurations\n`,
)

/*
  gap.test.ts again, line for line from here to the readings: its `toDli`, `unmirrored`,
  `peakHour` and `snapshotFor`, then the strip bake of its last `describe` block
*/
const PAR_FRACTION = 0.45 as Fraction
const DAYS_PER_YEAR = 365

const toDli = (whPerM2: number): number =>
  molPerM2FromWhPerM2(whPerM2, PAR_FRACTION) / DAYS_PER_YEAR

/** The panels as quads alone, which mirror nothing */
const unmirrored = (panels: readonly PanelPolygon[]): readonly Occluder[] =>
  panels.map(({ corners }) => ({ corners }))

/** The peak-elevation hour, which is the pose `panelSnapshot` is asked for */
const peakHour = (): number => {
  let peak = 0
  for (let i = 1; i < position.count; i += 1) {
    if (at(position.geometricElevationDeg, i) > at(position.geometricElevationDeg, peak)) peak = i
  }
  return peak
}

const snapshotFor = (array: ReturnType<typeof buildArray>) => {
  const peak = peakHour()
  return panelSnapshot(
    [array],
    at(weather.utcMillis, peak) as EpochMillis,
    at(position.geometricElevationDeg, peak) as Degrees,
    at(position.azimuthDeg, peak) as Degrees,
    OBSERVER.location.latitudeDeg,
  )
}

const STRIP_CELL_M = 0.5
const MODULES_PER_ROW = 100
const WINDOW_M = 10
const PITCH_M = ARRAY.pitchM

/** The ground one pitch either side of the middle row, beam and diffuse apart, and the open sky */
const bakeStrips = async (rowCount: number) => {
  const binning = { substepsPerHour: 1, binningDeg: DEFAULT_SUN_BINNING_DEG as Degrees }
  const sky = annualFromMonthly(
    cumulativeSkySet(weather, { hourly: position, substeps: position }, 'tregenza-mf1', binning)
      .monthly,
  )
  const cols = WINDOW_M / STRIP_CELL_M
  const rows = (2 * PITCH_M) / STRIP_CELL_M
  // the fixture's rows run east-west with the modules facing south, so a grid row lies along
  // them and +y is behind the modules
  const grid = {
    extent: {
      minXM: (-WINDOW_M / 2) as Meters,
      minYM: -PITCH_M as Meters,
      maxXM: (WINDOW_M / 2) as Meters,
      maxYM: PITCH_M as Meters,
    },
    cellSizeM: STRIP_CELL_M as Meters,
    cols,
    rows,
  }
  const weights = patchWeightsOfSkies(sky, [], [])
  const requestFor = (panels: readonly Occluder[]) => ({
    grid,
    sky,
    monthlySkies: [],
    windowSkies: [],
    leafOnMonths: null,
    passesPerFrame: 40,
    frameBudgetMs: 8,
    panels,
    beamPanels: null,
    poseGroups: [{ panels, weights, carriesSkyViewFactor: true }],
  })
  const backend = createCpuReferenceBackend()
  const under = await backend.accumulate(
    requestFor(unmirrored(snapshotFor(buildArray(rowCount, MODULES_PER_ROW)).panels)),
    () => {},
  )
  // the same bake with the panels taken away, every cell of which is the open sky
  const open = await backend.accumulate(requestFor([]), () => {})
  backend.dispose()

  const strip = (firstRow: number) => {
    let beam = 0
    let diffuse = 0
    for (let row = firstRow; row < firstRow + rows / 2; row += 1) {
      for (let col = 0; col < cols; col += 1) {
        beam += at(under.beamWhPerM2, row * cols + col)
        diffuse += at(under.diffuseWhPerM2, row * cols + col)
      }
    }
    const cells = (rows / 2) * cols
    return { beamDli: toDli(beam / cells), diffuseDli: toDli(diffuse / cells) }
  }
  return {
    openDli: toDli(at(open.beamWhPerM2, 0) + at(open.diffuseWhPerM2, 0)),
    front: strip(0),
    back: strip(rows / 2),
  }
}

const one = await bakeStrips(1)
const three = await bakeStrips(3)
if (three.openDli !== one.openDli) throw new Error('the two bakes saw different open skies')

// across the rows from the middle row's center line, + behind the modules
const strips = [
  { rowCount: 1, fromM: 0, toM: PITCH_M, baked: one.back },
  { rowCount: 1, fromM: -PITCH_M, toM: 0, baked: one.front },
  { rowCount: 3, fromM: 0, toM: PITCH_M, baked: three.back },
]
// the lone run, two tiles, which put the strip behind the modules at index 1, and endless rows.
// Then the middle tile of three, and endless rows. Last, `OneRow` behind the row and in front
const READINGS: readonly (readonly [number, RunPosition | OneRow | null])[] = [
  [0, { length: 1, index: 0 }],
  [0, { length: 2, index: 1 }],
  [0, null],
  [1, { length: 1, index: 0 }],
  [1, { length: 2, index: 0 }],
  [1, null],
  [2, { length: 3, index: 1 }],
  [2, null],
  [0, { behind: true }],
  [1, { behind: false }],
]
// the spec's JSON reader takes no booleans, so a tile beside one row writes `behind` as 1 or 0
const fixtureRun = (run: RunPosition | OneRow | null) =>
  run !== null && 'behind' in run ? { behind: Number(run.behind) } : run

// the example garden's row, the one the game reads, as plot.json carries it
const plot = JSON.parse(
  readFileSync(`${ROOT}/crates/agv-agro/tests/fixtures/plot.json`, 'utf8'),
) as {
  readonly arrays: readonly {
    readonly geometry: {
      readonly collectorWidthM: number
      readonly pitchM: number
      readonly clearanceHeightM: number
      readonly rowAzimuthDeg: number
    }
    readonly tracker: {
      readonly mode: string
      readonly tiltDeg: number
      readonly surfaceAzimuthDeg: number
    }
    readonly module: { readonly transmittanceFraction: number }
  }[]
}
const [example] = plot.arrays
if (example === undefined || example.tracker.mode !== 'fixed') {
  throw new Error("plot.json has no fixed array for the example garden's row")
}
const EXAMPLE_ROW: TileArray = {
  collectorWidthM: example.geometry.collectorWidthM,
  pitchM: example.geometry.pitchM,
  tiltDeg: example.tracker.tiltDeg,
  clearanceHeightM: example.geometry.clearanceHeightM,
  rowAzimuthDeg: example.geometry.rowAzimuthDeg,
  surfaceAzimuthDeg: example.tracker.surfaceAzimuthDeg,
  transmittance: example.module.transmittanceFraction,
}
const EXAMPLE_READINGS: readonly OneRow[] = [{ behind: true }, { behind: false }]
// a driver of its own, so this half can't change the configuration count coarse-light.json
// records
const rowsDriver = createCoarseLight(weather, OBSERVER)

write(
  'coarse-light-rows.json',
  {
    array: ARRAY,
    bake: {
      cellSizeM: STRIP_CELL_M,
      modulesPerRow: MODULES_PER_ROW,
      windowM: WINDOW_M,
      openSkyDliMolM2Day: one.openDli,
    },
    strips: strips.map(({ rowCount, fromM, toM, baked }) => ({
      rowCount,
      fromM,
      toM,
      beamDliMolM2Day: baked.beamDli,
      diffuseDliMolM2Day: baked.diffuseDli,
    })),
    readings: READINGS.map(([strip, run]) => ({
      strip,
      run: fixtureRun(run),
      light: lightOf(rowsDriver.forTile(ARRAY, run)),
    })),
    exampleArray: EXAMPLE_ROW,
    exampleReadings: EXAMPLE_READINGS.map((run) => ({
      run: fixtureRun(run),
      light: lightOf(rowsDriver.forTile(EXAMPLE_ROW, run)),
    })),
  },
  new Set(['strips', 'readings', 'exampleReadings']),
)
process.stdout.write(
  `coarse-light-rows.json: ${strips.length} strips, ${READINGS.length} readings, ${EXAMPLE_READINGS.length} of the example row\n`,
)
