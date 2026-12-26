import { existsSync, readFileSync } from 'node:fs'
import { describe, expect, it } from 'bun:test'
import type { Obstruction } from '../types/garden'
import { arrayId, obstructionId } from '../types/ids'
import type { CropFavoringTracking, PvArray, SingleAxisTracking } from '../types/pv'
import type {
  Degrees,
  DegreesLatitude,
  EpochMillis,
  Fraction,
  Meters,
  WattsPeak,
  KilowattsDc,
  KilowattsAc,
} from '../types/units'
import { derivedArrayMetrics, panelSnapshot, trackerRotationDeg } from './geometry'
import { houseQuads, treeQuads } from './obstruction'
import { rustCore, type RustCore } from './rust-core'
import { beamVisibilityRaster } from './shading'
import { sunUnitVector } from './solar'

/**
 * Two of the kernels that still have a TypeScript implementation to disagree with
 *
 * The PV chain is left out on purpose: `runAnnualChain` in `pv/chain.ts` IS `core.annualChain`, so
 * comparing them would compare the Rust to itself and pass for the wrong reason. What survives here
 * is genuine, because `geometry.ts` and `shading.ts` are still implemented twice: they sit on
 * synchronous paths in `state/derive.ts` and in the CPU reference backend, and moving those to the
 * core means crossing the boundary in tighter loops than anything measured so far.
 *
 * `interreflectionGain` in `viewfactor.ts` and `albedoUnderSnow` in `src/types/ground.ts` are
 * implemented twice as well: the TypeScript runs for the light map and the scene, the Rust
 * `interreflection_gain` and `albedo_under_snow` run inside the annual chain, and nothing here
 * compares either pair
 *
 * `shading.ts` is the one that matters most. `src/sim/gpu/webgl2.test.ts` holds the GPU shader to
 * the CPU kernel here, so if these two disagree the shader is being checked against one thing
 * while the product computes another
 */
const WASM = 'target/wasm32-unknown-unknown/release/agv_web.wasm'
const HAVE_WASM = existsSync(WASM)
const WASM_REQUIRED = process.env.REQUIRE_RUST_CORE === '1'

const load = async (): Promise<RustCore> => {
  const module = await WebAssembly.compile(readFileSync(WASM))
  return rustCore(await WebAssembly.instantiate(module, {}))
}

const arrayFor = (
  tracker: PvArray['tracker'],
  rowAzimuthDeg = 90 as Degrees,
  moduleHeightM = 1.72,
): PvArray => {
  const geometry = {
    collectorWidthM: 2.4 as Meters,
    pitchM: 6.5 as Meters,
    rowLengthM: 12 as Meters,
    rowCount: 3,
    modulesPerRow: 6,
    clearanceHeightM: 2.6 as Meters,
    rowAzimuthDeg,
    originM: { xM: 0 as Meters, yM: 0 as Meters },
  }
  const module = {
    widthM: 1.13 as Meters,
    heightM: moduleHeightM as Meters,
    nameplateWp: 430 as WattsPeak,
    bifacialityFactor: 0.7 as Fraction,
    transmittanceFraction: 0 as Fraction,
    rearReflectance: 0.05 as Fraction,
    backsheet: 'glass-glass' as const,
  }
  const base = {
    id: arrayId('parity'),
    label: 'parity',
    geometry,
    tracker,
    module,
    derived: {
      groundCoverRatio: 0 as Fraction,
      projectedGroundCoverRatio: 0 as Fraction,
      maxHeightM: 0 as Meters,
      nameplateDcKw: 0 as KilowattsDc,
      nameplateAcKw: 0 as KilowattsAc,
    },
  }
  return { ...base, derived: derivedArrayMetrics(base) }
}

const TRACKERS: readonly (readonly [string, PvArray['tracker']])[] = [
  ['fixed', { mode: 'fixed', tiltDeg: 30 as Degrees, surfaceAzimuthDeg: 180 as Degrees }],
  [
    'single-axis-horizontal-ns',
    {
      mode: 'single-axis-horizontal-ns',
      axisTiltDeg: 0 as Degrees,
      axisAzimuthDeg: 0 as Degrees,
      maxRotationDeg: 55 as Degrees,
      backtracking: true,
    },
  ],
  [
    'single-axis-tilted',
    {
      mode: 'single-axis-tilted',
      axisTiltDeg: 20 as Degrees,
      axisAzimuthDeg: 180 as Degrees,
      maxRotationDeg: 45 as Degrees,
      backtracking: false,
    },
  ],
  [
    'dual-axis',
    { mode: 'dual-axis', maxRotationDeg: 60 as Degrees, minElevationDeg: 5 as Degrees },
  ],
]

/** Every pose but the crop-favoring one reads no latitude, so the sweep of the others passes 0 */
const NO_SITE_LATITUDE_DEG = 0

/** As (track from, track until): Valle et al. 2017's default, mornings until 10, and all day */
const SCHEDULES = [
  [11, 15],
  [10, 24],
  [12, 12],
] as const

/**
 * Crop-favoring rows on each schedule, with backtracking off and on, along an axis pointing south
 * and one turned 20 degrees off it. The pose is the same under a half turn of the axis, so an
 * axis of 180 read as 0 would compare equal, and the turned axis is the one a lost axis shows on
 */
const CROP_FAVORING: readonly (readonly [CropFavoringTracking, PvArray])[] = [180, 160].flatMap(
  (axisAzimuthDeg) =>
    SCHEDULES.flatMap(([from, until]) =>
      [false, true].map((backtracking) => {
        const tracker: CropFavoringTracking = {
          mode: 'single-axis-crop-favoring',
          axisTiltDeg: 0 as Degrees,
          axisAzimuthDeg: axisAzimuthDeg as Degrees,
          maxRotationDeg: 50 as Degrees,
          backtracking,
          trackFromSolarHour: from,
          trackUntilSolarHour: until,
        }
        // on rows that run along the axis, as the planner keeps them
        return [tracker, arrayFor(tracker, axisAzimuthDeg as Degrees)] as const
      }),
    ),
)

interface Sun {
  /** The solar hour the sun was built from */
  readonly hour: number
  readonly elevation: number
  readonly azimuth: number
  /** The unit vector toward the sun, in east, north and up */
  readonly toward: { readonly x: number; readonly y: number; readonly z: number }
}

/**
 * The suns above the horizon at a latitude through a year, built from an hour angle and a
 * declination. Every hour stands at least 24 minutes off each schedule's edge, so the two
 * languages, which read the solar time each in their own arithmetic, can't land either side of one
 */
const sunsAt = (latitudeDeg: number): readonly Sun[] => {
  const lat = (latitudeDeg * Math.PI) / 180
  return [-23.44, -10, 0, 10, 23.44].flatMap((declinationDeg) =>
    [5.3, 6.7, 8.2, 9.6, 10.5, 11.4, 12.6, 13.7, 14.6, 15.4, 16.8, 18.3, 19.4].flatMap((hour) => {
      const h = ((hour - 12) * 15 * Math.PI) / 180
      const d = (declinationDeg * Math.PI) / 180
      const toward = {
        x: -Math.cos(d) * Math.sin(h),
        y: Math.cos(lat) * Math.sin(d) - Math.sin(lat) * Math.cos(d) * Math.cos(h),
        z: Math.sin(lat) * Math.sin(d) + Math.cos(lat) * Math.cos(d) * Math.cos(h),
      }
      if (toward.z <= 0) return []
      return [
        {
          hour,
          elevation: (Math.atan2(toward.z, Math.hypot(toward.x, toward.y)) * 180) / Math.PI,
          azimuth: ((Math.atan2(toward.x, toward.y) * 180) / Math.PI + 360) % 360,
          toward,
        },
      ]
    }),
  )
}

/**
 * The crop-favoring sweep's sites: the Rutgers trial's township, a high northern one, Canberra
 * and a tropical southern one
 */
const CROP_FAVORING_LATITUDES = [39.495, 60, -35.281, -12] as const

/** Every panel corner of an array under one sun, in the order the Rust writes them */
const tsCorners = (array: PvArray, elevation: number, azimuth: number, latitude: number) =>
  panelSnapshot(
    [array],
    0 as EpochMillis,
    elevation as Degrees,
    azimuth as Degrees,
    latitude as DegreesLatitude,
  ).panels.flatMap((panel) =>
    panel.corners.vertices.flatMap((vertex) => [vertex.xM, vertex.yM, vertex.zM]),
  )

/** The largest gap between two runs of corners, NaN where either is missing a coordinate */
const largestGap = (a: ArrayLike<number>, b: ArrayLike<number>): number => {
  if (a.length !== b.length) return Number.NaN
  let gap = 0
  for (let index = 0; index < a.length; index += 1) {
    gap = Math.max(gap, Math.abs((a[index] ?? Number.NaN) - (b[index] ?? Number.NaN)))
  }
  return gap
}

describe('the kernels that are still implemented twice', () => {
  it.skipIf(!WASM_REQUIRED)('is built, where CI said it would be', () => {
    expect(HAVE_WASM, `${WASM} is missing; run \`bun run rust:wasm\``).toBe(true)
  })

  /**
   * Panel corners, for every tracker mode but the crop-favoring one, at four sun positions. That
   * one has a sweep of its own below.
   *
   * The pose feeds both the picture and the shadows, so a disagreement here would put the panels
   * the grower sees somewhere other than the panels the light field was computed from
   */
  it.skipIf(!HAVE_WASM)('puts every panel in the same place', async () => {
    const core = await load()
    let compared = 0
    for (const [label, tracker] of TRACKERS) {
      const array = arrayFor(tracker)
      for (const [elevation, azimuth] of [
        [8, 95],
        [34, 140],
        [61, 180],
        [17, 265],
      ] as const) {
        const ts = tsCorners(array, elevation, azimuth, NO_SITE_LATITUDE_DEG)
        const rs = core.panelSnapshot(array, elevation, azimuth, NO_SITE_LATITUDE_DEG)
        compared += ts.length
        // measured at zero: the pose is a dozen trigonometric calls and accumulates nothing
        expect(largestGap(ts, rs), label).toBeLessThan(1e-12)
      }
    }
    expect(compared).toBeGreaterThan(1_000)
  })

  /**
   * The crop-favoring mode's corners, at four latitudes north and south, on every schedule, under
   * suns in its tracking hours, in its edge-on hours and in edge-on hours where its stop cuts the
   * edge-on pose short.
   *
   * Every pose here crosses the mode's six slots of the flat layout, so a field `flattenArray`
   * writes where `read_array` doesn't read it shows here as a gap
   */
  it.skipIf(!HAVE_WASM)('puts every crop-favoring panel in the same place', async () => {
    const core = await load()
    const kinds = { tracking: 0, edgeOn: 0, atTheStop: 0 }
    for (const latitude of CROP_FAVORING_LATITUDES) {
      for (const sun of sunsAt(latitude)) {
        for (const [tracker, array] of CROP_FAVORING) {
          const ts = tsCorners(array, sun.elevation, sun.azimuth, latitude)
          const rs = core.panelSnapshot(array, sun.elevation, sun.azimuth, latitude)
          expect(
            largestGap(ts, rs),
            `latitude ${String(latitude)}, hour ${String(sun.hour)}, ${JSON.stringify(tracker)}`,
          ).toBeLessThan(1e-12)
          // the sun's reach across the rows, and how far it stands from straight up seen along
          // the axis, the turn that faces it squarely
          const side = ((tracker.axisAzimuthDeg + 90) * Math.PI) / 180
          const across = sun.toward.x * Math.sin(side) + sun.toward.y * Math.cos(side)
          const offVertical = (Math.atan2(Math.abs(across), sun.toward.z) * 180) / Math.PI
          if (tracker.trackFromSolarHour <= sun.hour && sun.hour < tracker.trackUntilSolarHour) {
            kinds.tracking += 1
          } else if (90 - offVertical <= tracker.maxRotationDeg) {
            kinds.edgeOn += 1
          } else {
            kinds.atTheStop += 1
          }
        }
      }
    }
    for (const [kind, count] of Object.entries(kinds)) expect(count, kind).toBeGreaterThan(100)
  })

  /**
   * Single-axis rows on a sloped axis, at the sloped axes the planner's editor and its tests use and
   * more: tilted 20, 10, 30 and -15 degrees (a negative tilt climbs toward its own azimuth), the
   * axis pointing four ways, on rows that run along it as the planner keeps them, at two latitudes
   * a hemisphere apart. The pose is pvlib's `calc_surface_orientation` and the corners are built
   * from the axis, so both languages run the same dozen trigonometric calls on an axis frame
   */
  it.skipIf(!HAVE_WASM)('puts every sloped-axis panel in the same place', async () => {
    const core = await load()
    const kinds = { positive: 0, negative: 0, atTheStop: 0 }
    for (const latitude of [39.495, -35.281]) {
      for (const sun of sunsAt(latitude)) {
        for (const axisTiltDeg of [20, 10, 30, -15]) {
          for (const axisAzimuthDeg of [180, 0, 90, 225]) {
            const tracker: SingleAxisTracking = {
              mode: 'single-axis-tilted',
              axisTiltDeg: axisTiltDeg as Degrees,
              axisAzimuthDeg: axisAzimuthDeg as Degrees,
              maxRotationDeg: 55 as Degrees,
              backtracking: axisTiltDeg > 15,
            }
            const array = arrayFor(tracker, axisAzimuthDeg as Degrees)
            const ts = tsCorners(array, sun.elevation, sun.azimuth, latitude)
            const rs = core.panelSnapshot(array, sun.elevation, sun.azimuth, latitude)
            expect(
              largestGap(ts, rs),
              `latitude ${String(latitude)}, hour ${String(sun.hour)}, axis ${String(axisTiltDeg)} at ${String(axisAzimuthDeg)}`,
            ).toBeLessThan(1e-12)
            const rotation = trackerRotationDeg(
              array,
              sun.elevation as Degrees,
              sun.azimuth as Degrees,
              latitude as DegreesLatitude,
            )
            if (Math.abs(rotation) >= 55 - 1e-9) kinds.atTheStop += 1
            else if (rotation > 0) kinds.positive += 1
            else kinds.negative += 1
          }
        }
      }
    }
    // the sweep turns the rows both ways and to the stop, or a pose that held one sign would pass
    for (const [kind, count] of Object.entries(kinds)) expect(count, kind).toBeGreaterThan(100)
  })

  /**
   * The module plane's height above a single-axis tracker's axis, which the page resolves and
   * sends in slot 23: on a level axis, a sloped one and a crop-favoring one, stored at 0.35 m and at
   * 0 and left to the default for one module high and for two, under suns through a year at two
   * latitudes. A slot `read_array` doesn't read leaves the Rust on the axis, and every quad it
   * poses then stands the height away from the TypeScript's, which the sweep sees as a gap
   */
  it.skipIf(!HAVE_WASM)(
    'puts every panel in the same place with its plane above the axis',
    async () => {
      const core = await load()
      const level: SingleAxisTracking = {
        mode: 'single-axis-horizontal-ns',
        axisTiltDeg: 0 as Degrees,
        axisAzimuthDeg: 180 as Degrees,
        maxRotationDeg: 55 as Degrees,
        backtracking: true,
      }
      const sloped: SingleAxisTracking = {
        mode: 'single-axis-tilted',
        axisTiltDeg: 20 as Degrees,
        axisAzimuthDeg: 225 as Degrees,
        maxRotationDeg: 55 as Degrees,
        backtracking: false,
      }
      const cropFavoring: CropFavoringTracking = {
        mode: 'single-axis-crop-favoring',
        axisTiltDeg: 0 as Degrees,
        axisAzimuthDeg: 160 as Degrees,
        maxRotationDeg: 50 as Degrees,
        backtracking: true,
        trackFromSolarHour: 11,
        trackUntilSolarHour: 15,
      }
      /** The height each variant stands at, and the array: stored, or left to its module stack */
      const variants = (tracker: SingleAxisTracking | CropFavoringTracking) => {
        const rows = tracker.axisAzimuthDeg
        return [
          ['stored 0.35 m', 0.35, arrayFor({ ...tracker, panelsAboveAxisM: 0.35 as Meters }, rows)],
          ['stored 0', 0, arrayFor({ ...tracker, panelsAboveAxisM: 0 as Meters }, rows)],
          // 2.4 m of collector over 1.72 m modules is one high, and over 1.2 m modules is two high
          ['one high, by default', 0.1, arrayFor(tracker, rows)],
          ['two high, by default', 0.2, arrayFor(tracker, rows, 1.2)],
        ] as const
      }
      let compared = 0
      let moved = 0
      for (const tracker of [level, sloped, cropFavoring]) {
        for (const [what, planeM, array] of variants(tracker)) {
          for (const latitude of [39.495, -35.281]) {
            for (const sun of sunsAt(latitude)) {
              const ts = tsCorners(array, sun.elevation, sun.azimuth, latitude)
              const rs = core.panelSnapshot(array, sun.elevation, sun.azimuth, latitude)
              expect(
                largestGap(ts, rs),
                `${tracker.mode}, ${what}, latitude ${String(latitude)}, hour ${String(sun.hour)}`,
              ).toBeLessThan(1e-12)
              compared += 1
              // the height has to move the quads, or a lost slot would compare equal
              if (planeM > 0) {
                const onAxis = arrayFor(
                  { ...tracker, panelsAboveAxisM: 0 as Meters },
                  tracker.axisAzimuthDeg,
                  array.module.heightM,
                )
                const away = largestGap(ts, tsCorners(onAxis, sun.elevation, sun.azimuth, latitude))
                expect(away, what).toBeGreaterThan(planeM / 2)
                moved += 1
              }
            }
          }
        }
      }
      expect(compared).toBeGreaterThan(1_000)
      expect(moved).toBeGreaterThan(800)
    },
  )

  /**
   * Dual-axis rows on four row directions, under suns that stand above the lowest elevation, where
   * the panel faces the sun at a tilt of its zenith angle or its stop, and under suns below it,
   * where it lies level and square to its rows
   */
  it.skipIf(!HAVE_WASM)('puts every dual-axis panel in the same place', async () => {
    const core = await load()
    const kinds = { tracking: 0, atTheStop: 0, level: 0 }
    const dualAxis: PvArray['tracker'] = {
      mode: 'dual-axis',
      maxRotationDeg: 60 as Degrees,
      minElevationDeg: 5 as Degrees,
    }
    const resting = [
      [3, 80],
      [4.9, 280],
      [-20, 10],
      [0, 90],
    ] as const
    for (const rowAzimuthDeg of [0, 90, 135, 200]) {
      const array = arrayFor(dualAxis, rowAzimuthDeg as Degrees)
      for (const latitude of [39.495, -35.281]) {
        const suns = [
          ...sunsAt(latitude).map((sun) => [sun.elevation, sun.azimuth] as const),
          ...resting,
        ]
        for (const [elevation, azimuth] of suns) {
          const ts = tsCorners(array, elevation, azimuth, latitude)
          const rs = core.panelSnapshot(array, elevation, azimuth, latitude)
          expect(
            largestGap(ts, rs),
            `rows ${String(rowAzimuthDeg)}, latitude ${String(latitude)}, sun ${String(elevation)} at ${String(azimuth)}`,
          ).toBeLessThan(1e-12)
          if (elevation < 5) kinds.level += 1
          else if (90 - elevation >= 60) kinds.atTheStop += 1
          else kinds.tracking += 1
        }
      }
    }
    for (const [kind, count] of Object.entries(kinds)) expect(count, kind).toBeGreaterThan(30)
  })

  /**
   * Where `flattenArray` writes a field to a slot `read_array` doesn't read it from, the Rust reads
   * that field as 0, the value every slot starts at. So each field the crop-favoring mode sends has
   * to move some pose in the sweep above once it's 0, or a wrong slot for it would still compare
   * equal. The TypeScript alone answers this, so it needs no wasm
   */
  it('sweeps suns where every field the crop-favoring mode sends moves a pose', () => {
    const zeroed: readonly (readonly [string, Partial<CropFavoringTracking>])[] = [
      ['the axis', { axisAzimuthDeg: 0 as Degrees }],
      ['the stop', { maxRotationDeg: 0 as Degrees }],
      ['the backtracking flag', { backtracking: false }],
      ['the hour tracking starts', { trackFromSolarHour: 0 }],
      ['the hour tracking ends', { trackUntilSolarHour: 0 }],
    ]
    for (const [field, patch] of zeroed) {
      const moved = CROP_FAVORING_LATITUDES.some((latitude) =>
        sunsAt(latitude).some((sun) =>
          CROP_FAVORING.some(([tracker, array]) => {
            const lost = { ...array, tracker: { ...tracker, ...patch } }
            const sent = tsCorners(array, sun.elevation, sun.azimuth, latitude)
            const read = tsCorners(lost, sun.elevation, sun.azimuth, latitude)
            return largestGap(sent, read) > 1e-6
          }),
        ),
      )
      expect(moved, field).toBe(true)
    }
  })

  /**
   * The visibility kernel on its own, because it's what `src/sim/gpu/webgl2.test.ts` holds the
   * GPU shader to. If this and the TypeScript disagree, then the shader is being checked against
   * one thing and the product is computing another
   */
  it.skipIf(!HAVE_WASM)('rasterizes the same shadows', async () => {
    const core = await load()
    const array = arrayFor(TRACKERS[0]?.[1] as PvArray['tracker'])
    const grid = { minXM: -12, minYM: -12, cellSizeM: 0.5, cols: 48, rows: 48 }
    const gridSpec = {
      extent: {
        minXM: grid.minXM as Meters,
        minYM: grid.minYM as Meters,
        maxXM: (grid.minXM + grid.cols * grid.cellSizeM) as Meters,
        maxYM: (grid.minYM + grid.rows * grid.cellSizeM) as Meters,
      },
      cellSizeM: grid.cellSizeM as Meters,
      cols: grid.cols,
      rows: grid.rows,
    }

    // tucked in the grid's far corner, clear of the panel array at the origin
    const house: Obstruction = {
      id: obstructionId('house-1'),
      kind: 'house',
      label: 'Parity house',
      footprint: {
        exterior: [
          { xM: -10 as Meters, yM: -10 as Meters },
          { xM: -2 as Meters, yM: -10 as Meters },
          { xM: -2 as Meters, yM: -2 as Meters },
          { xM: -10 as Meters, yM: -2 as Meters },
        ],
        holes: [],
      },
      heightM: 6 as Meters,
    }
    const houseOccluders = houseQuads(house)
    const houseFloats = new Float64Array(houseOccluders.length * 12)
    houseOccluders.forEach((quad, q) => {
      quad.corners.vertices.forEach((v, c) => {
        houseFloats[q * 12 + c * 3] = v.xM
        houseFloats[q * 12 + c * 3 + 1] = v.yM
        houseFloats[q * 12 + c * 3 + 2] = v.zM
      })
    })

    // a crown east of the house and south of the panel array, clear of both, its 0.3 distinct
    // from the house's opacity and the panels' 0.05
    const crown: Obstruction = {
      id: obstructionId('tree-1'),
      kind: 'tree',
      label: 'Parity crown',
      footprint: {
        exterior: [
          { xM: 4 as Meters, yM: -10 as Meters },
          { xM: 9 as Meters, yM: -10 as Meters },
          { xM: 9 as Meters, yM: -5 as Meters },
          { xM: 4 as Meters, yM: -5 as Meters },
        ],
        holes: [],
      },
      crownBaseM: 2 as Meters,
      heightM: 5 as Meters,
      evergreen: true,
      transmittance: 0.3 as Fraction,
      leaflessTransmittance: 0.3 as Fraction,
    }
    const crownOccluders = treeQuads(crown)
    const crownFloats = new Float64Array(crownOccluders.length * 12)
    crownOccluders.forEach((quad, q) => {
      quad.corners.vertices.forEach((v, c) => {
        crownFloats[q * 12 + c * 3] = v.xM
        crownFloats[q * 12 + c * 3 + 1] = v.yM
        crownFloats[q * 12 + c * 3 + 2] = v.zM
      })
    })

    let compared = 0
    let anyShaded = false
    let houseChangedACell = false
    let crownOnlyCellFound = false
    for (const [elevation, azimuth] of [
      [12, 110],
      [35, 150],
      [62, 180],
      [20, 250],
    ] as const) {
      const corners = core.panelSnapshot(array, elevation, azimuth, NO_SITE_LATITUDE_DEG)
      const panels = Array.from({ length: corners.length / 12 }, (_unused, index) => ({
        id: `p${String(index)}`,
        corners: {
          vertices: Array.from({ length: 4 }, (_v, c) => ({
            xM: (corners[index * 12 + c * 3] ?? 0) as Meters,
            yM: (corners[index * 12 + c * 3 + 1] ?? 0) as Meters,
            zM: (corners[index * 12 + c * 3 + 2] ?? 0) as Meters,
          })),
        },
      }))
      const sun = sunUnitVector(elevation as Degrees, azimuth as Degrees)
      const allCorners = new Float64Array(corners.length + houseFloats.length + crownFloats.length)
      allCorners.set(corners)
      allCorners.set(houseFloats, corners.length)
      allCorners.set(crownFloats, corners.length + houseFloats.length)
      const occluders = [...panels, ...houseOccluders, ...crownOccluders]
      // the panels and the house are explicitly 0.05, matching the scalar the TypeScript side
      // falls back to for them. The crown's tail is its own 0.3. Read off each quad's own
      // `transmittance` on the TypeScript side and off this parallel, per-quad array on the
      // Rust side, so the same figures reach both kernels by two different routes
      const transmittances = new Float64Array(occluders.length).fill(0.05)
      transmittances.fill(0.3, panels.length + houseOccluders.length)
      const ts = beamVisibilityRaster(gridSpec, occluders, sun, 0.05 as Fraction, 3)
      const rs = core.beamVisibility(grid, allCorners, sun, 0.05, 3, transmittances)
      expect(rs.length).toBe(ts.length)
      for (let cell = 0; cell < ts.length; cell += 1) {
        const a = ts[cell] ?? 0
        expect(rs[cell], `cell ${String(cell)} at elevation ${String(elevation)}`).toBe(a)
        compared += 1
        if (a < 0.999) anyShaded = true
      }

      // a cell only the crown shades reads its 0.3: the house and the panels both read 0.05, so
      // 0.3 (loose enough for the raster's float32) can only come from the crown alone
      const crownOnly = ts.findIndex((v) => Math.abs(v - 0.3) < 1e-5)
      if (crownOnly >= 0) {
        crownOnlyCellFound = true
        expect(rs[crownOnly], `crown-only cell at elevation ${String(elevation)}`).toBeCloseTo(
          0.3,
          5,
        )
      }

      // the same quads as a plane 3.2 m up reads them, every corner that much lower: the panels,
      // the house's walls and the crown's sides stand partly under it, and the crown's bottom
      // wholly under it
      const sunk = occluders.map((quad) => ({
        ...quad,
        corners: {
          vertices: quad.corners.vertices.map((v) => ({ ...v, zM: (v.zM - 3.2) as Meters })),
        },
      }))
      const sunkCorners = allCorners.map((value, i) => (i % 3 === 2 ? value - 3.2 : value))
      const tsSunk = beamVisibilityRaster(gridSpec, sunk, sun, 0.05 as Fraction, 3)
      const rsSunk = core.beamVisibility(grid, sunkCorners, sun, 0.05, 3, transmittances)
      for (let cell = 0; cell < tsSunk.length; cell += 1) {
        expect(rsSunk[cell], `lowered cell ${String(cell)} at ${String(elevation)}`).toBe(
          tsSunk[cell] ?? 0,
        )
      }
      expect(tsSunk.some((value) => value < 0.999)).toBe(true)

      if (elevation === 35) {
        // the house has to change something, or leaving it out would pass too. The crown stays
        // in both sides of this comparison so it isolates the house alone
        const withoutHouse = beamVisibilityRaster(
          gridSpec,
          [...panels, ...crownOccluders],
          sun,
          0.05 as Fraction,
          3,
        )
        houseChangedACell = withoutHouse.some((value, cell) => value !== (ts[cell] ?? value))
      }
    }
    expect(compared).toBe(4 * 48 * 48)
    // a raster of all ones would compare equal and mean nothing
    expect(anyShaded, 'no cell was shaded, so the comparison proved nothing').toBe(true)
    expect(houseChangedACell, 'the house never changed a single cell').toBe(true)
    expect(crownOnlyCellFound, 'no cell was shaded by the crown alone').toBe(true)
  })
})
