/**
 * The JavaScript half of the two Rust cores: the physics and the crop science.
 *
 * Two cores in two files, because the page's first paint waits on the physics and nothing else.
 * `public/agv-sim.wasm` is the physics (`crates/agv-web`), the typed calls below, and the scene
 * asks it where the sun is before it draws. `public/agv-agro.wasm` is the crop science
 * (`crates/agv-agro-web`), one JSON call by name, and the page loads it after the first paint.
 *
 * Deliberately takes an already-instantiated `WebAssembly.Instance`, and never loads one itself. The
 * two callers load it differently: a test reads a file, a browser fetches a URL. Putting
 * either of those in here would drag `node:fs` or `fetch` into `src/sim`, which
 * `src/sim/boundary.test.ts` exists to prevent and which would follow the module into the browser
 * bundle. So this file is arithmetic and pointers and nothing else.
 *
 * See `crates/agv-web/src/lib.rs` and `crates/agv-agro-web/src/lib.rs` for the other side of each
 * ABI, and `crates/agv-sim/README.md` for why the crates exist at all
 */

import type { PvChainOptions } from '../types/energy'
import type { PvArray, TrackingMode } from '../types/pv'
import type { ClosureComponent, DecompositionModel } from '../types/weather'
import { panelsAboveAxisM } from './geometry'

/** Nine f64s per sample, in the field order `agv-web` writes them. Neither side may reorder */
export const FIELDS_PER_SAMPLE = 9

/** Eight in, three out, per decomposed sample. Same rule about ordering */
export const DECOMPOSITION_INPUTS = 8
export const DECOMPOSITION_OUTPUTS = 3

/**
 * The wire codes `DecompositionModel::from_code` reads, and the only place they are written down
 * on this side. A model may be appended. None may be renumbered, because the two ends of this
 * mapping are compiled separately and nothing would notice
 */
export const DECOMPOSITION_MODEL_CODES = {
  passthrough: 0,
  dirint: 1,
  engerer2: 2,
  erbs: 3,
} as const satisfies Record<DecompositionModel, number>

/** The wire codes `ClosureComponent::from_code` reads, on the same terms as the model codes */
export const CLOSURE_COMPONENT_CODES = {
  diffuse: 0,
  beam: 1,
} as const satisfies Record<ClosureComponent, number>

/**
 * The series a decomposition reads, in the shape `src/sim/decomposition.ts` already holds it.
 *
 * `ArrayLike<number>` over `Float32Array`, so a caller may pass either the typed arrays a
 * `TmySeries` carries or plain arrays from a test, without a copy in the common case
 */
export interface RustDecompositionSeries {
  readonly utcMillis: ArrayLike<number>
  readonly ghiWM2: ArrayLike<number>
  readonly dniWM2: ArrayLike<number>
  readonly dhiWM2: ArrayLike<number>
  readonly geometricElevationDeg: ArrayLike<number>
  readonly apparentElevationDeg: ArrayLike<number>
  readonly absoluteAirMass: ArrayLike<number>
  readonly extraterrestrialNormalWM2: ArrayLike<number>
}

/**
 * Returned as `Float32Array`s, which is lossless: the Rust narrows the beam and diffuse to single
 * precision itself, and the global is either the input unchanged or zero
 */
export interface RustIrradianceSeries {
  readonly ghiWM2: Float32Array
  readonly dniWM2: Float32Array
  readonly dhiWM2: Float32Array
}

/**
 * Twenty-four f64s describing one array: its row geometry, its tracker and its module, then the
 * crop-favoring mode's two solar hours and the height the module plane stands above the axis.
 * `agv-web`'s `read_array` is the other half of this
 */
export const ARRAY_FIELDS = 24
/** Twelve per hour: the eight of a decomposition sample, then azimuth, air, wind and snow */
export const CHAIN_HOUR_FIELDS = 12
/** Twenty-four, the last ten being the loss fractions in `PVWATTS_DEFAULT_LOSSES` order */
export const CHAIN_OPTION_FIELDS = 24
export const ARRAY_ENERGY_FIELDS = 18
/** Four corners of three coordinates */
export const PANEL_CORNER_FIELDS = 12

/**
 * The tracker mode wire codes. A mode may be appended. None may be renumbered, for the reason
 * `DECOMPOSITION_MODEL_CODES` gives
 */
export const TRACKER_MODE_CODES = {
  fixed: 0,
  'single-axis-horizontal-ns': 1,
  'single-axis-tilted': 2,
  'dual-axis': 3,
  'single-axis-crop-favoring': 4,
} as const satisfies Record<TrackingMode, number>

export interface RustArrayEnergy {
  readonly moduleCount: number
  readonly apertureAreaM2: number
  readonly landAreaM2: number
  readonly groundCoverRatio: number
  readonly nameplateDcKw: number
  readonly nameplateAcKw: number
  readonly dcAcRatio: number
  readonly annualPoaKwhPerM2: number
  readonly bifacialGainFraction: number
  readonly rowShadingLossFraction: number
  readonly systemLossFraction: number
  readonly annualDcKwh: number
  readonly annualAcKwh: number
  readonly clippingLossKwh: number
  readonly clippingLossFraction: number
  readonly specificYieldKwhPerKwp: number
  readonly performanceRatio: number
  readonly alternateAcKwh: number
}

export interface RustChainHour {
  readonly utcMillis: number
  readonly ghiWM2: number
  readonly dniWM2: number
  readonly dhiWM2: number
  readonly geometricElevationDeg: number
  readonly apparentElevationDeg: number
  readonly absoluteAirMass: number
  readonly extraterrestrialNormalWM2: number
  readonly azimuthDeg: number
  readonly dryBulbC: number
  readonly windSpeedMS: number
  /** Zero where there's no snow series: `albedoUnderSnow(a, 0)` is `a`, so the two are one case */
  readonly snowCover: number
}

export interface RustGrid {
  readonly minXM: number
  readonly minYM: number
  readonly cellSizeM: number
  readonly cols: number
  readonly rows: number
}

export interface RustObserver {
  readonly latitudeDeg: number
  readonly longitudeDeg: number
  readonly elevationM: number
  readonly pressureMb: number
  readonly temperatureC: number
}

/** `crates/agv-web`'s exports, the physics */
interface PhysicsExports {
  readonly memory: WebAssembly.Memory
  readonly agv_alloc_f64: (count: number) => number
  readonly agv_free_f64: (pointer: number, count: number) => void
  readonly agv_spa_series: (
    times: number,
    count: number,
    latitudeDeg: number,
    longitudeDeg: number,
    elevationM: number,
    pressureMb: number,
    temperatureC: number,
    out: number,
  ) => void
  readonly agv_decompose_series_with_closure: (
    model: number,
    closure: number,
    count: number,
    utcOffsetHours: number,
    inputs: number,
    out: number,
  ) => void
  readonly agv_annual_chain: (
    array: number,
    hours: number,
    count: number,
    options: number,
    latitudeDeg: number,
    out: number,
  ) => void
  readonly agv_panel_snapshot: (
    array: number,
    solarElevationDeg: number,
    solarAzimuthDeg: number,
    latitudeDeg: number,
    out: number,
  ) => void
  readonly agv_beam_visibility: (
    minXM: number,
    minYM: number,
    cellSizeM: number,
    cols: number,
    rows: number,
    panels: number,
    panelCount: number,
    transmittances: number,
    transmittanceCount: number,
    sunX: number,
    sunY: number,
    sunZ: number,
    moduleTransmittance: number,
    subSamplesPerCell: number,
    out: number,
  ) => void
}

/** `crates/agv-agro-web`'s exports, the crop science */
interface AgroExports {
  readonly memory: WebAssembly.Memory
  readonly agv_alloc_u8: (len: number) => number
  readonly agv_free_u8: (pointer: number, len: number) => void
  /** Returns the answer's pointer and writes its length, a little-endian u32, to `outLenPointer` */
  readonly agv_call: (
    namePointer: number,
    nameLen: number,
    inPointer: number,
    inLen: number,
    outLenPointer: number,
  ) => number
}

/** The physics core, `public/agv-sim.wasm` */
export interface RustCore {
  /**
   * Every field of every sample, flat, in the ABI's own order and its own buffer. Flat because
   * a year at four substeps an hour is 35,040 samples, and an object per sample would allocate
   * 35,040 of them to hand back nine numbers each that the caller copies into typed arrays and
   * drops
   */
  readonly spaSeriesFlat: (utcMillis: ArrayLike<number>, observer: RustObserver) => Float64Array
  readonly decomposeSeries: (
    series: RustDecompositionSeries,
    model: DecompositionModel,
    utcOffsetHours: number,
    closure: ClosureComponent,
  ) => RustIrradianceSeries
  /** `latitudeDeg` is the site's, which the crop-favoring schedule reads its solar time with */
  readonly annualChain: (
    array: PvArray,
    hours: readonly RustChainHour[],
    options: PvChainOptions,
    latitudeDeg: number,
  ) => RustArrayEnergy
  readonly panelSnapshot: (
    array: PvArray,
    solarElevationDeg: number,
    solarAzimuthDeg: number,
    latitudeDeg: number,
  ) => Float64Array
  readonly beamVisibility: (
    grid: RustGrid,
    panelCorners: Float64Array,
    sun: { readonly x: number; readonly y: number; readonly z: number },
    moduleTransmittance: number,
    subSamplesPerCell: number,
    /** One f64 per panel. Omitted or empty means every panel uses `moduleTransmittance` */
    transmittances?: Float64Array,
  ) => Float32Array
}

/** The crop-science core, `public/agv-agro.wasm` */
export interface AgroCore {
  /**
   * One call into the crop science by name, JSON in and the `{"ok": ...}` or `{"err": "..."}`
   * envelope out, as text. `src/sim/rust-agro.ts` is the typed side of it
   */
  readonly callJson: (name: string, input: string) => string
}

/**
 * An array flattened into the field order `agv-web` reads.
 *
 * The tracker's mode-dependent fields overlap on purpose: slot 10 is the fixed tilt or the axis
 * tilt, slot 11 the surface azimuth or the axis azimuth. That mirrors the TypeScript union, where
 * the same two properties are also the ones that differ, and the Rust decodes them straight into
 * enum variants where the overlap disappears. Slots 21 and 22 are the crop-favoring mode's solar
 * hours, after the module's six so every earlier slot keeps its place, and 0 for every other mode.
 * Slot 23 is the height the module plane stands above the axis, already resolved from the stored
 * figure or the module stack (`panelsAboveAxisM`), and 0 for a fixed row and a dual-axis one
 */
const flattenArray = (array: PvArray): Float64Array => {
  const { geometry: g, tracker, module } = array
  const flat = new Float64Array(ARRAY_FIELDS)
  flat[0] = g.collectorWidthM
  flat[1] = g.pitchM
  flat[2] = g.rowLengthM
  flat[3] = g.rowCount
  flat[4] = g.modulesPerRow
  flat[5] = g.clearanceHeightM
  flat[6] = g.rowAzimuthDeg
  flat[7] = g.originM.xM
  flat[8] = g.originM.yM
  flat[9] = TRACKER_MODE_CODES[tracker.mode]
  flat[10] = tracker.mode === 'fixed' ? tracker.tiltDeg : 0
  flat[11] = tracker.mode === 'fixed' ? tracker.surfaceAzimuthDeg : 0
  if (tracker.mode === 'single-axis-horizontal-ns' || tracker.mode === 'single-axis-tilted') {
    flat[10] = tracker.axisTiltDeg
    flat[11] = tracker.axisAzimuthDeg
    flat[12] = tracker.maxRotationDeg
    flat[14] = tracker.backtracking ? 1 : 0
  } else if (tracker.mode === 'dual-axis') {
    flat[12] = tracker.maxRotationDeg
    flat[13] = tracker.minElevationDeg
  } else if (tracker.mode === 'single-axis-crop-favoring') {
    // the axis is level, so its tilt crosses as 0 whatever the tracker stores
    flat[10] = 0
    flat[11] = tracker.axisAzimuthDeg
    flat[12] = tracker.maxRotationDeg
    flat[14] = tracker.backtracking ? 1 : 0
    flat[21] = tracker.trackFromSolarHour
    flat[22] = tracker.trackUntilSolarHour
  }
  flat[15] = module.widthM
  flat[16] = module.heightM
  flat[17] = module.nameplateWp
  flat[18] = module.bifacialityFactor
  flat[19] = module.transmittanceFraction
  flat[20] = module.rearReflectance
  flat[23] = panelsAboveAxisM(array)
  return flat
}

const flattenChainOptions = (options: PvChainOptions): Float64Array => {
  const flat = new Float64Array(CHAIN_OPTION_FIELDS)
  flat[0] = options.cellTemperatureModel === 'sapm' ? 1 : 0
  flat[1] = options.faiman.u0
  flat[2] = options.faiman.u1
  flat[3] = options.sapm.a
  flat[4] = options.sapm.b
  flat[5] = options.sapm.deltaTC
  flat[6] = options.gammaPdcPerC
  flat[7] = options.dcAcRatio
  flat[8] = options.inverter.nominalEfficiency
  flat[9] = options.inverter.referenceEfficiency
  flat[10] = options.bifacial ? 1 : 0
  flat[11] = options.rowShading ? 1 : 0
  flat[12] = options.groundAlbedo
  // positional by declaration order, which is why `losses.rs` carries the same list of components
  options.losses.forEach((entry, index) => {
    if (index < 10) flat[14 + index] = entry.fraction
  })
  return flat
}

const BYTES_PER_F64 = 8

/** The u32 `agv_call` writes the answer's length into */
const LENGTH_SLOT_BYTES = 4
const UTF8_ENCODER = new TextEncoder()
const UTF8_DECODER = new TextDecoder()

/**
 * The allocator protocol both cores follow, written once. Every length is allocated through the
 * core's own `alloc` before `run` starts, so a view `run` takes can't be detached by a later
 * allocation, and every buffer goes back through `free` at the length it was allocated with,
 * whether `run` returns or throws. The physics' pair is `agv_alloc_f64` and `agv_free_f64`, the
 * crop science's `agv_alloc_u8` and `agv_free_u8`, each over its own module's memory
 */
const withScratch = <const L extends readonly number[], T>(
  alloc: (length: number) => number,
  free: (pointer: number, length: number) => void,
  lengths: L,
  run: (...pointers: { -readonly [K in keyof L]: number }) => T,
): T => {
  const pointers: number[] = []
  try {
    for (const length of lengths) pointers.push(alloc(length))
    // one pointer per length, in order, which is the tuple the mapped type names
    return run(...(pointers as { -readonly [K in keyof L]: number }))
  } finally {
    pointers.forEach((pointer, index) => {
      free(pointer, lengths[index] ?? 0)
    })
  }
}

/**
 * A fresh view every time, because it's invalid the moment the allocator grows linear memory.
 *
 * This is the classic wasm footgun: a `Float64Array` captured before an `agv_alloc_f64` that
 * triggers `memory.grow` points into a detached buffer, and reads silently come back as zeros.
 * `withScratch` makes every allocation before handing over the pointers, so a view taken inside it
 * is taken after all of them
 */
const view = (exports: PhysicsExports): Float64Array => new Float64Array(exports.memory.buffer)

/**
 * The count every field of a decomposition series must agree on.
 *
 * A short field would otherwise be read as zeros through `at`, and zero is a legitimate
 * irradiance, so the mistake would arrive as a plausibly dark year. This
 * is the one place it can still be caught cheaply
 */
const decompositionCount = (series: RustDecompositionSeries): number => {
  const count = series.ghiWM2.length
  const fields: readonly (readonly [string, ArrayLike<number>])[] = [
    ['utcMillis', series.utcMillis],
    ['dniWM2', series.dniWM2],
    ['dhiWM2', series.dhiWM2],
    ['geometricElevationDeg', series.geometricElevationDeg],
    ['apparentElevationDeg', series.apparentElevationDeg],
    ['absoluteAirMass', series.absoluteAirMass],
    ['extraterrestrialNormalWM2', series.extraterrestrialNormalWM2],
  ]
  for (const [name, values] of fields) {
    if (values.length !== count) {
      throw new Error(
        `rustCore: ${name} has ${String(values.length)} samples, ghiWM2 has ${String(count)}`,
      )
    }
  }
  return count
}

export const rustCore = (instance: WebAssembly.Instance): RustCore => {
  const exports = instance.exports as unknown as PhysicsExports
  const scratch = <const L extends readonly number[], T>(
    lengths: L,
    run: (...pointers: { -readonly [K in keyof L]: number }) => T,
  ): T => withScratch(exports.agv_alloc_f64, exports.agv_free_f64, lengths, run)

  const spaSeriesFlat = (utcMillis: ArrayLike<number>, observer: RustObserver): Float64Array => {
    const count = utcMillis.length
    if (count === 0) return new Float64Array(0)
    const outCount = count * FIELDS_PER_SAMPLE
    return scratch([count, outCount], (timesPointer, outPointer) => {
      view(exports).set(
        utcMillis as ArrayLike<number> & Iterable<number>,
        timesPointer / BYTES_PER_F64,
      )
      exports.agv_spa_series(
        timesPointer,
        count,
        observer.latitudeDeg,
        observer.longitudeDeg,
        observer.elevationM,
        observer.pressureMb,
        observer.temperatureC,
        outPointer,
      )
      // copied out of linear memory, because `scratch` frees the allocation the view would point
      // into the moment this returns
      return view(exports).slice(outPointer / BYTES_PER_F64, outPointer / BYTES_PER_F64 + outCount)
    })
  }

  /**
   * Writes the input layout `agv_decompose_series_with_closure` reads and copies its output back
   * out
   */
  const withDecompositionSeries = (
    series: RustDecompositionSeries,
    call: (inPointer: number, count: number, outPointer: number) => void,
  ): RustIrradianceSeries => {
    const count = decompositionCount(series)
    const empty = {
      ghiWM2: new Float32Array(0),
      dniWM2: new Float32Array(0),
      dhiWM2: new Float32Array(0),
    }
    if (count === 0) return empty
    const inCount = count * DECOMPOSITION_INPUTS
    const outCount = count * DECOMPOSITION_OUTPUTS
    return scratch([inCount, outCount], (inPointer, outPointer) => {
      const flatIn = new Float64Array(inCount)
      for (let index = 0; index < count; index += 1) {
        const at = index * DECOMPOSITION_INPUTS
        flatIn[at] = series.utcMillis[index] ?? Number.NaN
        flatIn[at + 1] = series.ghiWM2[index] ?? Number.NaN
        flatIn[at + 2] = series.dniWM2[index] ?? Number.NaN
        flatIn[at + 3] = series.dhiWM2[index] ?? Number.NaN
        flatIn[at + 4] = series.geometricElevationDeg[index] ?? Number.NaN
        flatIn[at + 5] = series.apparentElevationDeg[index] ?? Number.NaN
        flatIn[at + 6] = series.absoluteAirMass[index] ?? Number.NaN
        flatIn[at + 7] = series.extraterrestrialNormalWM2[index] ?? Number.NaN
      }
      view(exports).set(flatIn, inPointer / BYTES_PER_F64)
      call(inPointer, count, outPointer)
      const flat = view(exports).subarray(
        outPointer / BYTES_PER_F64,
        outPointer / BYTES_PER_F64 + outCount,
      )
      const ghiWM2 = new Float32Array(count)
      const dniWM2 = new Float32Array(count)
      const dhiWM2 = new Float32Array(count)
      for (let index = 0; index < count; index += 1) {
        const at = index * DECOMPOSITION_OUTPUTS
        ghiWM2[index] = flat[at] ?? Number.NaN
        dniWM2[index] = flat[at + 1] ?? Number.NaN
        dhiWM2[index] = flat[at + 2] ?? Number.NaN
      }
      return { ghiWM2, dniWM2, dhiWM2 }
    })
  }

  const decomposeSeries = (
    series: RustDecompositionSeries,
    model: DecompositionModel,
    utcOffsetHours: number,
    closure: ClosureComponent,
  ): RustIrradianceSeries => {
    /*
      Refused here: the Rust fills the output with NaN for a code it
      doesn't know. That guard is still worth having, for a genuine version skew where this side
      knows a model the compiled crate doesn't. It can't cover this case: a name absent from the
      map reads as `undefined`, and an `undefined` crossing into a wasm i32 parameter arrives as
      zero, which is `passthrough`. So the loudest failure the ABI can produce would have been the
      quietest wrong answer there is, a year of weather returned unsplit and unremarked
    */
    const code = DECOMPOSITION_MODEL_CODES[model] as number | undefined
    if (code === undefined) throw new Error(`rustCore: no wire code for model ${String(model)}`)
    const closureCode = CLOSURE_COMPONENT_CODES[closure] as number | undefined
    if (closureCode === undefined) {
      throw new Error(`rustCore: no wire code for closure ${String(closure)}`)
    }
    return withDecompositionSeries(series, (inPointer, count, outPointer) => {
      exports.agv_decompose_series_with_closure(
        code,
        closureCode,
        count,
        utcOffsetHours,
        inPointer,
        outPointer,
      )
    })
  }

  const annualChain = (
    array: PvArray,
    hours: readonly RustChainHour[],
    options: PvChainOptions,
    latitudeDeg: number,
  ): RustArrayEnergy => {
    const count = hours.length
    const hoursCount = Math.max(1, count * CHAIN_HOUR_FIELDS)
    return scratch(
      [ARRAY_FIELDS, CHAIN_OPTION_FIELDS, hoursCount, ARRAY_ENERGY_FIELDS],
      (arrayPointer, optionsPointer, hoursPointer, outPointer) => {
        const flatHours = new Float64Array(hoursCount)
        hours.forEach((hour, index) => {
          const at = index * CHAIN_HOUR_FIELDS
          flatHours[at] = hour.utcMillis
          flatHours[at + 1] = hour.ghiWM2
          flatHours[at + 2] = hour.dniWM2
          flatHours[at + 3] = hour.dhiWM2
          flatHours[at + 4] = hour.geometricElevationDeg
          flatHours[at + 5] = hour.apparentElevationDeg
          flatHours[at + 6] = hour.absoluteAirMass
          flatHours[at + 7] = hour.extraterrestrialNormalWM2
          flatHours[at + 8] = hour.azimuthDeg
          flatHours[at + 9] = hour.dryBulbC
          flatHours[at + 10] = hour.windSpeedMS
          flatHours[at + 11] = hour.snowCover
        })
        const memory = view(exports)
        memory.set(flattenArray(array), arrayPointer / BYTES_PER_F64)
        memory.set(flattenChainOptions(options), optionsPointer / BYTES_PER_F64)
        memory.set(flatHours, hoursPointer / BYTES_PER_F64)
        exports.agv_annual_chain(
          arrayPointer,
          hoursPointer,
          count,
          optionsPointer,
          latitudeDeg,
          outPointer,
        )
        const flat = view(exports).subarray(
          outPointer / BYTES_PER_F64,
          outPointer / BYTES_PER_F64 + ARRAY_ENERGY_FIELDS,
        )
        const read = (index: number): number => flat[index] ?? Number.NaN
        return {
          moduleCount: read(0),
          apertureAreaM2: read(1),
          landAreaM2: read(2),
          groundCoverRatio: read(3),
          nameplateDcKw: read(4),
          nameplateAcKw: read(5),
          dcAcRatio: read(6),
          annualPoaKwhPerM2: read(7),
          bifacialGainFraction: read(8),
          rowShadingLossFraction: read(9),
          systemLossFraction: read(10),
          annualDcKwh: read(11),
          annualAcKwh: read(12),
          clippingLossKwh: read(13),
          clippingLossFraction: read(14),
          specificYieldKwhPerKwp: read(15),
          performanceRatio: read(16),
          alternateAcKwh: read(17),
        }
      },
    )
  }

  const panelSnapshot = (
    array: PvArray,
    solarElevationDeg: number,
    solarAzimuthDeg: number,
    latitudeDeg: number,
  ): Float64Array => {
    const panels = array.geometry.rowCount * array.geometry.modulesPerRow
    const outCount = Math.max(1, panels * PANEL_CORNER_FIELDS)
    return scratch([ARRAY_FIELDS, outCount], (arrayPointer, outPointer) => {
      view(exports).set(flattenArray(array), arrayPointer / BYTES_PER_F64)
      exports.agv_panel_snapshot(
        arrayPointer,
        solarElevationDeg,
        solarAzimuthDeg,
        latitudeDeg,
        outPointer,
      )
      return view(exports).slice(
        outPointer / BYTES_PER_F64,
        outPointer / BYTES_PER_F64 + panels * PANEL_CORNER_FIELDS,
      )
    })
  }

  const beamVisibility = (
    grid: RustGrid,
    panelCorners: Float64Array,
    sun: { readonly x: number; readonly y: number; readonly z: number },
    moduleTransmittance: number,
    subSamplesPerCell: number,
    transmittances: Float64Array = new Float64Array(0),
  ): Float32Array => {
    const cells = grid.cols * grid.rows
    const panelCount = Math.floor(panelCorners.length / PANEL_CORNER_FIELDS)
    const transmittanceCount = transmittances.length
    return scratch(
      [Math.max(1, panelCorners.length), Math.max(1, transmittanceCount), Math.max(1, cells)],
      (panelsPointer, transmittancesPointer, outPointer) => {
        view(exports).set(panelCorners, panelsPointer / BYTES_PER_F64)
        if (transmittanceCount > 0) {
          view(exports).set(transmittances, transmittancesPointer / BYTES_PER_F64)
        }
        exports.agv_beam_visibility(
          grid.minXM,
          grid.minYM,
          grid.cellSizeM,
          grid.cols,
          grid.rows,
          panelsPointer,
          panelCount,
          transmittancesPointer,
          transmittanceCount,
          sun.x,
          sun.y,
          sun.z,
          moduleTransmittance,
          subSamplesPerCell,
          outPointer,
        )
        const flat = view(exports).subarray(
          outPointer / BYTES_PER_F64,
          outPointer / BYTES_PER_F64 + cells,
        )
        return Float32Array.from(flat)
      },
    )
  }

  return {
    spaSeriesFlat,
    decomposeSeries,
    annualChain,
    panelSnapshot,
    beamVisibility,
  }
}

export const rustAgroCore = (instance: WebAssembly.Instance): AgroCore => {
  const exports = instance.exports as unknown as AgroExports

  /**
   * The JSON boundary's one crossing. Three allocations and the answer's own buffer, all four
   * freed before this returns, so the caller holds a string and nothing in linear memory.
   *
   * `agv_call` allocates the answer, which can grow memory, so every view of it is taken after the
   * call returns, for the reason `view` gives
   */
  const callJson = (name: string, input: string): string => {
    const nameBytes = UTF8_ENCODER.encode(name)
    const inputBytes = UTF8_ENCODER.encode(input)
    return withScratch(
      exports.agv_alloc_u8,
      exports.agv_free_u8,
      [nameBytes.length, inputBytes.length, LENGTH_SLOT_BYTES],
      (namePointer, inputPointer, lengthPointer) => {
        const bytes = new Uint8Array(exports.memory.buffer)
        bytes.set(nameBytes, namePointer)
        bytes.set(inputBytes, inputPointer)
        const outPointer = exports.agv_call(
          namePointer,
          nameBytes.length,
          inputPointer,
          inputBytes.length,
          lengthPointer,
        )
        // null only for a null pointer in, which the allocations above never hand it
        if (outPointer === 0) throw new Error(`rustAgroCore: agv_call answered ${name} with null`)
        const outLength = new DataView(exports.memory.buffer).getUint32(lengthPointer, true)
        try {
          return UTF8_DECODER.decode(new Uint8Array(exports.memory.buffer, outPointer, outLength))
        } finally {
          // the answer's buffer is `agv_call`'s allocation, given back at the length it wrote
          exports.agv_free_u8(outPointer, outLength)
        }
      },
    )
  }

  return { callJson }
}
